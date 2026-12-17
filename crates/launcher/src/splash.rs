//! The loading window: a small window that shows the moment the launcher starts ("PTS Workbench · Loading the
//! workbench…") and closes when the app's own window is up. So starting the app always shows something right away.
//!
//! While the launcher downloads an update it shows how that's going instead ([`Splash::progress`]): what it's doing,
//! how much is left and roughly how long, and a progress bar that glides to each new value.
//!
//! Windows only, drawn with the plain Windows API (no UI library, so the launcher stays small and starts instantly).
//! Elsewhere it does nothing.

use std::sync::{Arc, Mutex};

/// The loading window; `close()` from any thread (safe to call more than once, or before it's even shown)
#[derive(Clone, Default)]
pub struct Splash {
    inner: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    /// The window, once made (as a number: window handles can't cross threads as pointers)
    #[cfg_attr(not(windows), allow(dead_code))]
    hwnd: isize,
    closed: bool,
}

impl Splash {
    /// Shows it, on a thread of its own (its window needs that thread's message loop)
    pub fn show(title: &str, line: &str) -> Self {
        let splash = Splash::default();
        #[cfg(windows)]
        {
            win::set(title, line, "", None);
            let s = splash.clone();
            std::thread::spawn(move || win::run(&s));
        }
        #[cfg(not(windows))]
        let _ = (title, line);
        splash
    }

    /// Shows a download's progress: what it's doing, a line under it ("12.3 of 41.0 MB · About 20 seconds left"),
    /// and the bar (`None`: back to the plain loading window)
    pub fn progress(&self, title: &str, line: &str, detail: &str, done: Option<f32>) {
        #[cfg(windows)]
        {
            win::set(title, line, detail, done);
            let st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if st.hwnd != 0 {
                win::redraw(st.hwnd);
            }
        }
        #[cfg(not(windows))]
        let _ = (title, line, detail, done);
    }

    pub fn close(&self) {
        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        st.closed = true;
        #[cfg(windows)]
        if st.hwnd != 0 {
            win::close(st.hwnd);
            st.hwnd = 0;
        }
    }
}

#[cfg(windows)]
mod win {
    use std::ptr::{null, null_mut};
    use std::sync::atomic::AtomicU32;
    use std::sync::atomic::Ordering::Relaxed;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    use super::Splash;

    /// The app's colors (light): panel, text, grey text, accent
    const PANEL: u32 = rgb(0xff, 0xff, 0xff);
    const TEXT: u32 = rgb(0x16, 0x19, 0x1d);
    const MUTED: u32 = rgb(0x5d, 0x66, 0x70);
    const ACCENT: u32 = rgb(0x1a, 0x5f, 0xb4);

    /// Windows colors are 0x00BBGGRR
    const fn rgb(r: u8, g: u8, b: u8) -> u32 {
        r as u32 | (g as u32) << 8 | (b as u32) << 16
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    // what the window shows (one loading window per launcher at a time): the title, the line under it, the progress
    // line under that
    static TEXTS: std::sync::Mutex<(Vec<u16>, Vec<u16>, Vec<u16>)> = std::sync::Mutex::new((Vec::new(), Vec::new(), Vec::new()));
    static SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(96);
    /// The progress bar: where it's headed and where it's drawn, in 1/10000ths ([`NO_BAR`]: none)
    static GOAL: AtomicU32 = AtomicU32::new(NO_BAR);
    static DRAWN: AtomicU32 = AtomicU32::new(0);
    const NO_BAR: u32 = u32::MAX;
    /// The bar's animation: 60 times a second
    const TICK: usize = 1;

    pub fn set(title: &str, line: &str, detail: &str, done: Option<f32>) {
        *TEXTS.lock().unwrap_or_else(|e| e.into_inner()) = (wide(title), wide(line), wide(detail));
        let goal = done.map_or(NO_BAR, |d| (d.clamp(0.0, 1.0) * 10000.0) as u32);
        if GOAL.swap(goal, Relaxed) == NO_BAR {
            // a new bar starts from empty
            DRAWN.store(0, Relaxed);
        }
    }

    pub fn redraw(hwnd: isize) {
        unsafe {
            InvalidateRect(hwnd as HWND, null(), 0);
        }
    }

    fn px(n: i32) -> i32 {
        n * SCALE.load(std::sync::atomic::Ordering::Relaxed) as i32 / 96
    }

    pub fn close(hwnd: isize) {
        unsafe {
            PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
        }
    }

    pub fn run(splash: &Splash) {
        unsafe {
            // sharp text on high-DPI screens
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            SCALE.store(GetDpiForSystem().max(96), std::sync::atomic::Ordering::Relaxed);

            let instance = GetModuleHandleW(null());
            let class = wide("PtsWorkbenchLoading");
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(proc),
                hInstance: instance,
                hCursor: LoadCursorW(null_mut(), IDC_APPSTARTING), // the "starting" pointer
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);

            // small, in the middle of the screen, on top, no title bar, not in the taskbar
            let (w, h) = (px(360), px(120));
            let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let title_w = wide("PTS Workbench");
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class.as_ptr(),
                title_w.as_ptr(),
                WS_POPUP,
                (sw - w) / 2,
                (sh - h) / 2,
                w,
                h,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return;
            }
            // rounded corners on Windows 11 (ignored on 10)
            let round: i32 = 2; // DWMWCP_ROUND
            DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as _, &round as *const i32 as *const _, 4);

            {
                let mut st = splash.inner.lock().unwrap_or_else(|e| e.into_inner());
                if st.closed {
                    // the app was quicker
                    DestroyWindow(hwnd);
                    return;
                }
                st.hwnd = hwnd as isize;
            }
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            UpdateWindow(hwnd);
            SetTimer(hwnd, TICK, 16, None);

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                WM_TIMER if wparam == TICK => {
                    // the bar glides to where it's headed (quick at first, settling gently)
                    let goal = GOAL.load(Relaxed);
                    let drawn = DRAWN.load(Relaxed);
                    if goal != NO_BAR && drawn != goal {
                        let step = (goal as f32 - drawn as f32) * 0.16;
                        let next = if step.abs() < 4.0 { goal } else { (drawn as f32 + step) as u32 };
                        DRAWN.store(next, Relaxed);
                        InvalidateRect(hwnd, null(), 0);
                    }
                    0
                }
                // (all drawn in WM_PAINT, at once: no flicker)
                WM_ERASEBKGND => 1,
                WM_PAINT => {
                    let mut ps: PAINTSTRUCT = std::mem::zeroed();
                    let screen = BeginPaint(hwnd, &mut ps);
                    let mut rc: RECT = std::mem::zeroed();
                    GetClientRect(hwnd, &mut rc);
                    // drawn off-screen, then shown in one go
                    let dc = CreateCompatibleDC(screen);
                    let bitmap = CreateCompatibleBitmap(screen, rc.right - rc.left, rc.bottom - rc.top);
                    let old_bitmap = SelectObject(dc, bitmap as _);
                    paint(dc, &rc);
                    BitBlt(screen, 0, 0, rc.right - rc.left, rc.bottom - rc.top, dc, 0, 0, SRCCOPY);
                    SelectObject(dc, old_bitmap);
                    DeleteObject(bitmap as _);
                    DeleteDC(dc);
                    EndPaint(hwnd, &ps);
                    0
                }
                WM_DESTROY => {
                    KillTimer(hwnd, TICK);
                    PostQuitMessage(0);
                    0
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
    }

    /// The color between two (`t` 0–1)
    fn mix(a: u32, b: u32, t: f32) -> u32 {
        let ch = |c: u32, s: u32| ((c >> s) & 0xff) as f32;
        let m = |s: u32| (ch(a, s) + (ch(b, s) - ch(a, s)) * t).round() as u32;
        m(0) | m(8) << 8 | m(16) << 16
    }

    fn fill(dc: HDC, r: &RECT, color: u32) {
        unsafe {
            let brush = CreateSolidBrush(color);
            FillRect(dc, r, brush);
            DeleteObject(brush as _);
        }
    }

    /// A pill (a rectangle with fully rounded ends)
    fn pill(dc: HDC, r: &RECT, color: u32) {
        unsafe {
            let brush = CreateSolidBrush(color);
            let pen = CreatePen(PS_NULL, 0, 0);
            let (old_brush, old_pen) = (SelectObject(dc, brush as _), SelectObject(dc, pen as _));
            let h = r.bottom - r.top;
            RoundRect(dc, r.left, r.top, r.right + 1, r.bottom + 1, h, h);
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
            DeleteObject(brush as _);
            DeleteObject(pen as _);
        }
    }

    fn paint(dc: HDC, rc: &RECT) {
        unsafe {
            // the card, with a thin accent line along the top
            fill(dc, rc, PANEL);
            fill(
                dc,
                &RECT {
                    left: rc.left,
                    top: rc.top,
                    right: rc.right,
                    bottom: rc.top + px(4),
                },
                ACCENT,
            );

            SetBkMode(dc, TRANSPARENT as _);
            let face = wide("Segoe UI");
            let font = |size: i32, weight: u32| {
                CreateFontW(
                    -px(size),
                    0,
                    0,
                    0,
                    weight as _,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as _,
                    OUT_DEFAULT_PRECIS as _,
                    CLIP_DEFAULT_PRECIS as _,
                    CLEARTYPE_QUALITY as _,
                    (DEFAULT_PITCH as u32 | FF_SWISS as u32) as _,
                    face.as_ptr(),
                )
            };
            let texts = TEXTS.lock().unwrap_or_else(|e| e.into_inner());
            let bar = GOAL.load(Relaxed) != NO_BAR;
            let big = font(20, FW_SEMIBOLD as u32);
            let small = font(13, FW_NORMAL as u32);
            let old = SelectObject(dc, big as _);
            let text = |s: &[u16], top: i32, bottom: i32, f: HFONT, color: u32, place: u32| {
                SelectObject(dc, f as _);
                SetTextColor(dc, color);
                let mut r = RECT {
                    left: rc.left + px(16),
                    top,
                    right: rc.right - px(16),
                    bottom,
                };
                DrawTextW(dc, s.as_ptr(), -1, &mut r, DT_CENTER | place | DT_SINGLELINE | DT_END_ELLIPSIS);
            };

            if !bar {
                // the title and the line under it, in the middle
                let mid = (rc.top + rc.bottom) / 2;
                text(&texts.0, rc.top + px(4), mid + px(2), big, TEXT, DT_BOTTOM);
                text(&texts.1, mid + px(8), rc.bottom, small, MUTED, DT_TOP);
            } else {
                // the title, what it's doing, the bar, and how much is left
                text(&texts.0, rc.top + px(14), rc.top + px(42), big, TEXT, DT_BOTTOM);
                text(&texts.1, rc.top + px(44), rc.top + px(62), small, MUTED, DT_TOP);
                let track = RECT {
                    left: rc.left + px(28),
                    top: rc.top + px(72),
                    right: rc.right - px(28),
                    bottom: rc.top + px(78),
                };
                pill(dc, &track, mix(ACCENT, PANEL, 0.86));
                let done = DRAWN.load(Relaxed).min(10000) as i32;
                let w = (track.right - track.left) * done / 10000;
                if w > 0 {
                    // (at least round at both ends)
                    let w = w.max(track.bottom - track.top);
                    pill(
                        dc,
                        &RECT {
                            right: track.left + w,
                            ..track
                        },
                        ACCENT,
                    );
                }
                text(&texts.2, rc.top + px(86), rc.bottom - px(6), small, MUTED, DT_TOP);
            }
            SelectObject(dc, old);
            DeleteObject(big as _);
            DeleteObject(small as _);
        }
    }
}