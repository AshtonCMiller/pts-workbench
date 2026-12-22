//! The pages on Windows: WebView2 web views (wry), children of the app's window, kept on the window's own thread
//! (a web view can only be used there: they're kept in that thread's own list, never handed around).

use std::cell::RefCell;
use std::collections::HashMap;

use iced::Rectangle;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::raw_window_handle::HasWindowHandle;
use wry::{PageLoadEvent, WebContext, WebView, WebViewBuilder};

use crate::Page;
use crate::logins;

thread_local! {
    /// The pages open, by the app's name for them
    static PAGES: RefCell<HashMap<String, WebView>> = RefCell::new(HashMap::new());
    /// Their profile (lives as long as they do)
    static CONTEXT: RefCell<Option<WebContext>> = const { RefCell::new(None) };
    /// What's been typed on a sign-in page in them (saved once the sign-in works)
    static TYPED: RefCell<logins::Typed> = RefCell::new(logins::Typed::default());
    /// Whose saved logins (the app's profile)
    static SCOPE: RefCell<String> = const { RefCell::new(String::new()) };
    /// The pages whose requests are being recorded (crate::capture)
    static RECORDINGS: RefCell<HashMap<String, Recording>> = RefCell::new(HashMap::new());
    /// Recordings stopped because their page closed: how many requests (told when the app stops them)
    static STOPPED: RefCell<HashMap<String, usize>> = RefCell::new(HashMap::new());
}

/// A page being recorded: what's heard, and the DevTools events listened to (let go of when it stops)
struct Recording {
    rec: std::rc::Rc<RefCell<crate::capture::Recorder>>,
    core: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2,
    hooks: Vec<(
        webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2DevToolsProtocolEventReceiver,
        ::windows::Win32::System::WinRT::EventRegistrationToken,
    )>,
}

impl Recording {
    fn stop(self) -> usize {
        use ::windows::core::HSTRING;
        use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
        // SAFETY: COM calls on the window's own thread, on a web view that's open (or was: then they just fail)
        unsafe {
            for (receiver, token) in self.hooks {
                let _ = receiver.remove_DevToolsProtocolEventReceived(token);
            }
            let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
            let _ = self.core.CallDevToolsProtocolMethod(&HSTRING::from("Network.disable"), &HSTRING::from("{}"), &done);
        }
        let rec = self.rec.borrow();
        rec.write();
        rec.count()
    }
}

/// Starts recording a page's requests into `to` (crate::capture), or (`to` none) stops: how many were recorded
pub fn record(id: &str, to: Option<std::path::PathBuf>, hosts: &[String]) -> Result<usize, String> {
    use ::windows::core::{HSTRING, PWSTR};
    use webview2_com::{CallDevToolsProtocolMethodCompletedHandler, DevToolsProtocolEventReceivedEventHandler};
    use wry::WebViewExtWindows;

    // (whatever was recording this page stops first)
    let was = RECORDINGS.with(|r| r.borrow_mut().remove(id));
    let closed = STOPPED.with(|s| s.borrow_mut().remove(id));
    let count = was.map(Recording::stop).or(closed).unwrap_or(0);
    let Some(file) = to else { return Ok(count) };

    let core = PAGES.with(|pages| {
        let pages = pages.try_borrow().map_err(|_| "The page is busy".to_string())?;
        let v = pages.get(id).ok_or("The page isn't open")?;
        // SAFETY: COM call on the window's own thread, on a web view that's open
        unsafe { v.controller().CoreWebView2().map_err(|e| e.to_string()) }
    })?;
    let keep: Vec<&str> = hosts.iter().map(String::as_str).collect();
    let rec = std::rc::Rc::new(RefCell::new(crate::capture::Recorder::new(file, &keep)));
    let mut hooks = Vec::new();
    for event in ["Network.requestWillBeSent", "Network.responseReceived", "Network.loadingFinished", "Network.loadingFailed"] {
        let (rec2, core2) = (rec.clone(), core.clone());
        let handler = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut raw = PWSTR::null();
            // SAFETY: WebView2 hands over the text (freed by take_pwstr)
            unsafe { args.ParameterObjectAsJson(&mut raw)? };
            let text = webview2_com::take_pwstr(raw);
            let Ok(params) = serde_json::from_str::<serde_json::Value>(&text) else { return Ok(()) };
            let finished = rec2.borrow_mut().event(event, &params);
            // finished: its body asked for
            if let Some(request) = finished {
                let rec3 = rec2.clone();
                let asked = serde_json::json!({ "requestId": request }).to_string();
                let got = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, json| {
                    let body = result.ok().and_then(|_| serde_json::from_str::<serde_json::Value>(&json).ok()).map(|v| {
                        let b = v["body"].as_str().unwrap_or("").to_string();
                        if v["base64Encoded"].as_bool() == Some(true) { format!("[binary, {} characters of base64]", b.len()) } else { b }
                    });
                    rec3.borrow_mut().body(&request, body);
                    // (saved as it goes: nothing's lost if the app's closed mid-way)
                    rec3.borrow().write();
                    Ok(())
                }));
                // SAFETY: on the window's own thread (where WebView2 calls back)
                unsafe {
                    let _ = core2.CallDevToolsProtocolMethod(&HSTRING::from("Network.getResponseBody"), &HSTRING::from(asked), &got);
                }
            }
            Ok(())
        }));
        // SAFETY: COM calls on the window's own thread, on a web view that's open
        unsafe {
            let receiver = core.GetDevToolsProtocolEventReceiver(&HSTRING::from(event)).map_err(|e| e.to_string())?;
            let mut token = ::windows::Win32::System::WinRT::EventRegistrationToken::default();
            receiver.add_DevToolsProtocolEventReceived(&handler, &mut token).map_err(|e| e.to_string())?;
            hooks.push((receiver, token));
        }
    }
    // SAFETY: as above
    unsafe {
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
        core.CallDevToolsProtocolMethod(&HSTRING::from("Network.enable"), &HSTRING::from("{}"), &done)
            .map_err(|e| e.to_string())?;
    }
    rec.borrow().write();
    RECORDINGS.with(|r| r.borrow_mut().insert(id.to_string(), Recording { rec, core, hooks }));
    Ok(0)
}

fn rect(r: Rectangle) -> wry::Rect {
    wry::Rect {
        position: LogicalPosition::new(f64::from(r.x), f64::from(r.y)).into(),
        size: LogicalSize::new(f64::from(r.width.max(1.0)), f64::from(r.height.max(1.0))).into(),
    }
}

pub fn show(parent: &impl HasWindowHandle, page: &Page, at: Rectangle) -> Result<(), String> {
    SCOPE.with(|s| *s.borrow_mut() = page.scope.clone());
    PAGES.with(|pages| {
        let mut pages = pages.borrow_mut();
        for (id, v) in pages.iter() {
            if *id != page.id {
                hide(v);
            }
        }
        if let Some(v) = pages.get(&page.id) {
            v.set_bounds(rect(at)).map_err(|e| e.to_string())?;
            return v.set_visible(true).map_err(|e| e.to_string());
        }
        let view = CONTEXT.with(|c| {
            let mut c = c.borrow_mut();
            let context = c.get_or_insert_with(|| WebContext::new(Some(page.data_dir.clone())));
            let (load_id, fields_id) = (page.id.clone(), page.id.clone());
            WebViewBuilder::with_web_context(context)
                .with_bounds(rect(at))
                .with_initialization_script(logins::CAPTURE)
                .with_ipc_handler(move |req| fields(&fields_id, req.body()))
                .with_on_page_load_handler(move |event, url| {
                    if let PageLoadEvent::Finished = event {
                        loaded(&load_id, &url);
                    }
                })
                .build_as_child(parent)
                .map_err(|e| format!("Couldn't open the page here ({e})"))
        })?;
        // signed in before it opens: the app's sign-in cookies
        set_cookies(&view, &page.cookies);
        view.load_url(&page.url).map_err(|e| e.to_string())?;
        pages.insert(page.id.clone(), view);
        Ok(())
    })
}

/// Hides a page, giving the keyboard back to the app first (a hidden web view keeps it otherwise: nothing could be
/// typed in the app's own fields)
fn hide(v: &WebView) {
    let _ = v.focus_parent();
    let _ = v.set_visible(false);
}

pub fn hide_all() {
    PAGES.with(|pages| {
        if let Ok(pages) = pages.try_borrow() {
            for v in pages.values() {
                hide(v);
            }
        }
    });
}

/// A picture of a page (a PNG, WebView2's CapturePreview), then the page hidden; the picture sent when it's taken
/// (none: it couldn't be)
pub fn picture_and_hide(id: &str, done: iced::futures::channel::oneshot::Sender<Option<Vec<u8>>>) {
    use ::windows::Win32::Foundation::HGLOBAL;
    use ::windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
    use ::windows::Win32::System::Com::{IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
    use webview2_com::CapturePreviewCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
    use wry::WebViewExtWindows;

    let started = PAGES.with(|pages| {
        let Ok(pages) = pages.try_borrow() else { return None };
        let v = pages.get(id)?;
        // SAFETY: COM calls on the window's own thread, on a web view that's open
        unsafe {
            let core = v.controller().CoreWebView2().ok()?;
            let stream: IStream = CreateStreamOnHGlobal(HGLOBAL::default(), ::windows::Win32::Foundation::BOOL::from(true)).ok()?;
            let kept = stream.clone();
            let page = id.to_string();
            let done = std::cell::RefCell::new(Some(done));
            let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
                // the picture read out of the stream, then the page hidden
                let png = result.ok().and_then(|_| {
                    kept.Seek(0, STREAM_SEEK_SET, None).ok()?;
                    let mut stat = STATSTG::default();
                    kept.Stat(&mut stat, STATFLAG_NONAME).ok()?;
                    let mut buf = vec![0u8; stat.cbSize as usize];
                    let mut read = 0u32;
                    kept.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut read)).ok().ok()?;
                    buf.truncate(read as usize);
                    Some(buf)
                });
                hide_one(&page);
                if let Some(d) = done.borrow_mut().take() {
                    let _ = d.send(png);
                }
                Ok(())
            }));
            core.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &handler)
                .ok()?;
            Some(())
        }
    });
    // (couldn't start: hidden straight away, no picture)
    if started.is_none() {
        hide_one(id);
    }
}

fn hide_one(id: &str) {
    PAGES.with(|pages| {
        if let Ok(pages) = pages.try_borrow() {
            if let Some(v) = pages.get(id) {
                hide(v);
            }
        }
    });
}

/// The keyboard back to the app (clicked outside the page showing: its fields are typed in again)
pub fn focus_app() {
    PAGES.with(|pages| {
        if let Ok(pages) = pages.try_borrow() {
            for v in pages.values() {
                let _ = v.focus_parent();
            }
        }
    });
}

pub fn close(ids: &[String]) {
    PAGES.with(|pages| {
        if let Ok(mut pages) = pages.try_borrow_mut() {
            for id in ids {
                if let Some(r) = RECORDINGS.with(|r| r.borrow_mut().remove(id)) {
                    let n = r.stop();
                    STOPPED.with(|s| s.borrow_mut().insert(id.clone(), n));
                }
                // (dropped: its web view closes; the keyboard the app's first)
                if let Some(v) = pages.get(id) {
                    let _ = v.focus_parent();
                }
                pages.remove(id);
            }
        }
    });
}

/// Every page closed, and their profile let go of (another profile's pages open with its own)
pub fn close_all() {
    for (id, r) in RECORDINGS.with(|r| std::mem::take(&mut *r.borrow_mut())) {
        let n = r.stop();
        STOPPED.with(|s| s.borrow_mut().insert(id, n));
    }
    PAGES.with(|pages| {
        if let Ok(mut pages) = pages.try_borrow_mut() {
            for v in pages.values() {
                let _ = v.focus_parent();
            }
            pages.clear();
        }
    });
    CONTEXT.with(|c| {
        if let Ok(mut c) = c.try_borrow_mut() {
            *c = None;
        }
    });
    TYPED.with(|t| {
        if let Ok(mut t) = t.try_borrow_mut() {
            *t = logins::Typed::default();
        }
    });
}

pub fn reload(id: &str) {
    PAGES.with(|pages| {
        if let Ok(pages) = pages.try_borrow() {
            if let Some(v) = pages.get(id) {
                let _ = v.evaluate_script("location.reload()");
            }
        }
    });
}

fn scope() -> String {
    SCOPE.with(|s| s.borrow().clone())
}

fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    host.rsplit('@')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// A page's sign-in fields, as it sent them (the site: where the page really is)
fn fields(id: &str, body: &str) {
    #[derive(serde::Deserialize)]
    struct Sent {
        fields: logins::Login,
    }
    let Ok(sent) = serde_json::from_str::<Sent>(body) else { return };
    let here = PAGES.with(|p| p.try_borrow().ok().and_then(|p| p.get(id).and_then(|v| v.url().ok())));
    let Some(here) = here.map(|u| host_of(&u)) else { return };
    TYPED.with(|t| {
        if let Ok(mut t) = t.try_borrow_mut() {
            t.fields(&here, &sent.fields.user, &sent.fields.pass);
        }
    });
}

/// A page loaded: off the sign-in page a password was typed on (it worked), the login's saved; a sign-in page with a
/// saved login, filled in
fn loaded(id: &str, url: &str) {
    let host = host_of(url);
    TYPED.with(|t| {
        if let Ok(mut t) = t.try_borrow_mut() {
            if t.typed_on().is_some_and(|h| h != host) {
                if let Some((h, login)) = t.take() {
                    logins::save(&scope(), &h, &login);
                }
            }
        }
    });
    if let Some(saved) = logins::get(&scope(), &host) {
        let script = logins::fill_script(&saved);
        PAGES.with(|p| {
            if let Ok(p) = p.try_borrow() {
                if let Some(v) = p.get(id) {
                    let _ = v.evaluate_script(&script);
                }
            }
        });
    }
}

/// Hands the web view the app's sign-in cookies (WebView2's cookie manager: wry has no way to yet)
fn set_cookies(view: &WebView, cookies: &[workbench_net::SiteCookie]) {
    use ::windows::Win32::Foundation::BOOL;
    use ::windows::core::{HSTRING, Interface};
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_2;
    use wry::WebViewExtWindows;
    if cookies.is_empty() {
        return;
    }
    // SAFETY: COM calls on the window's own thread, on a web view that's open
    unsafe {
        let Ok(core) = view.controller().CoreWebView2() else { return };
        let Ok(core) = core.cast::<ICoreWebView2_2>() else { return };
        let Ok(manager) = core.CookieManager() else { return };
        for c in cookies {
            let path = if c.path.is_empty() { "/" } else { c.path.as_str() };
            let Ok(cookie) = manager.CreateCookie(
                &HSTRING::from(c.name.as_str()),
                &HSTRING::from(c.value.as_str()),
                &HSTRING::from(c.domain.as_str()),
                &HSTRING::from(path),
            ) else {
                continue;
            };
            let _ = cookie.SetIsSecure(BOOL::from(c.secure));
            let _ = cookie.SetIsHttpOnly(BOOL::from(c.http_only));
            if let Some(t) = c.expires {
                let _ = cookie.SetExpires(t as f64);
            }
            let _ = manager.AddOrUpdateCookie(&cookie);
        }
    }
}