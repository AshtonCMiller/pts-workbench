//! Recording what a page asks its servers, for review: the CDK page's requests while you clock in or out, saved as a
//! HAR file (the format browsers' developer tools save) to hand over. Only while you've turned it on, and only the
//! page's own data requests (fetch / XHR, and its pages) to its own servers (`keep_hosts`): not its scripts,
//! pictures or third-party trackers.
//!
//! Nothing that signs in is kept: cookies, Authorization headers, and every header, query value or JSON field whose
//! name says it's a secret (PIN, password, passcode, token, secret, code…) are replaced with "[removed]", and so is
//! anything that looks like a sign-in token (a JWT) wherever it is. Bodies are cut at 256 KB.
//!
//! The web view's side (WebView2's DevTools Protocol: Network.requestWillBeSent, responseReceived, loadingFinished,
//! then getResponseBody) is win.rs's; this keeps what it hears and writes the file after each finished request.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::{Value, json};

const MAX_BODY: usize = 256 * 1024;
const REMOVED: &str = "[removed]";

/// A name that says its value is a secret
pub fn secret_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "pin", "password", "passwd", "passcode", "secret", "token", "authorization", "cookie", "session", "csrf", "xsrf",
        "otp", "code_verifier", "client_assertion", "apikey", "api-key", "api_key", "ssn", "credential", "signature",
    ]
    .iter()
    .any(|s| n.contains(s))
        // ("code" on its own: an OAuth sign-in code)
        || n == "code"
}

/// Whether text looks like a sign-in token (a JWT: three base64 parts, the first a JSON header)
fn looks_like_jwt(s: &str) -> bool {
    let s = s.trim().trim_start_matches("Bearer ").trim_start_matches("bearer ");
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 3
        && parts[0].starts_with("eyJ")
        && parts.iter().all(|p| p.len() >= 10 && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
}

/// JWTs anywhere in some text, replaced
fn scrub_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        // (a full stop after it isn't part of it)
        let core = word.trim_end_matches('.');
        if looks_like_jwt(core) {
            out.push_str(REMOVED);
            out.push_str(&word[core.len()..]);
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// A JSON value with its secrets replaced (by name, and JWTs anywhere)
pub fn scrub_json(v: &mut Value) {
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if secret_name(k) && !x.is_null() && !x.is_object() && !x.is_array() {
                    *x = json!(REMOVED);
                } else {
                    scrub_json(x);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(scrub_json),
        Value::String(s) => {
            if looks_like_jwt(s) {
                *s = REMOVED.into();
            }
        }
        _ => {}
    }
}

/// A body (JSON, a form, or text) with its secrets replaced, cut to size
pub fn scrub_body(body: &str) -> String {
    let body = if body.len() > MAX_BODY {
        let mut end = MAX_BODY;
        while !body.is_char_boundary(end) {
            end -= 1;
        }
        &body[..end]
    } else {
        body
    };
    if let Ok(mut v) = serde_json::from_str::<Value>(body) {
        scrub_json(&mut v);
        return v.to_string();
    }
    // a form: name=value&…
    if body.contains('=') && !body.contains(' ') && !body.contains('<') {
        return body
            .split('&')
            .map(|pair| match pair.split_once('=') {
                Some((k, _)) if secret_name(&percent_decode(k)) => format!("{k}={REMOVED}"),
                _ => scrub_text(pair),
            })
            .collect::<Vec<_>>()
            .join("&");
    }
    scrub_text(body)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(x) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(x);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// An address with secret query values replaced
pub fn scrub_url(url: &str) -> String {
    let (base, rest) = match url.split_once('?') {
        Some(x) => x,
        None => return scrub_text(url),
    };
    let (query, frag) = match rest.split_once('#') {
        Some((q, f)) => (q, format!("#{f}")),
        None => (rest, String::new()),
    };
    let query = query
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some((k, _)) if secret_name(&percent_decode(k)) => format!("{k}={REMOVED}"),
            _ => scrub_text(pair),
        })
        .collect::<Vec<_>>()
        .join("&");
    format!("{}?{query}{frag}", scrub_text(base))
}

/// Headers as HAR has them (name / value), secrets replaced
pub fn scrub_headers(h: &Value) -> Value {
    let mut out: Vec<Value> = h
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(k, v)| {
                    let v = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
                    let v = if secret_name(k) { REMOVED.to_string() } else { scrub_text(&v) };
                    json!({ "name": k, "value": v })
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Value::Array(out)
}

fn host_of(url: &str) -> String {
    url.split("://")
        .nth(1)
        .and_then(|r| r.split(['/', '?', '#', ':']).next())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// A recording: the requests heard so far, and the file they're written to
#[derive(Debug)]
pub struct Recorder {
    pub file: PathBuf,
    keep_hosts: Vec<String>,
    /// Started, not finished: by DevTools' request ID
    open: HashMap<String, Value>,
    done: Vec<Value>,
}

impl Recorder {
    /// Records requests to these hosts (and their subdomains: "connectcdk.com")
    pub fn new(file: PathBuf, keep_hosts: &[&str]) -> Self {
        Recorder {
            file,
            keep_hosts: keep_hosts.iter().map(|h| h.to_ascii_lowercase()).collect(),
            open: HashMap::new(),
            done: Vec::new(),
        }
    }

    fn kept(&self, url: &str) -> bool {
        let h = host_of(url);
        self.keep_hosts.iter().any(|k| h == *k || h.ends_with(&format!(".{k}")))
    }

    /// A DevTools event (its method and parameters); answers the request whose body to ask for, once it's finished
    pub fn event(&mut self, method: &str, p: &Value) -> Option<String> {
        let id = p["requestId"].as_str().unwrap_or("").to_string();
        match method {
            "Network.requestWillBeSent" => {
                let kind = p["type"].as_str().unwrap_or("");
                let url = p["request"]["url"].as_str().unwrap_or("");
                if !matches!(kind, "XHR" | "Fetch" | "Document") || !self.kept(url) {
                    return None;
                }
                // (a redirect reuses the ID: the one before it is kept as it was)
                if let Some(prev) = self.open.remove(&id) {
                    self.done.push(prev);
                }
                let r = &p["request"];
                let mut request = json!({
                    "method": r["method"].as_str().unwrap_or("GET"),
                    "url": scrub_url(url),
                    "headers": scrub_headers(&r["headers"]),
                });
                if let Some(body) = r["postData"].as_str() {
                    let mime = r["headers"]
                        .as_object()
                        .and_then(|h| h.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-type")))
                        .and_then(|(_, v)| v.as_str())
                        .unwrap_or("");
                    request["postData"] = json!({ "mimeType": mime, "text": scrub_body(body) });
                }
                let started = p["wallTime"].as_f64().unwrap_or(0.0);
                self.open.insert(
                    id,
                    json!({
                        "startedDateTime": iso(started),
                        "_resourceType": kind,
                        "request": request,
                        "response": { "status": 0, "headers": [], "content": {} },
                    }),
                );
                None
            }
            "Network.responseReceived" => {
                let e = self.open.get_mut(&id)?;
                let r = &p["response"];
                e["response"] = json!({
                    "status": r["status"].as_i64().unwrap_or(0),
                    "statusText": r["statusText"].as_str().unwrap_or(""),
                    "headers": scrub_headers(&r["headers"]),
                    "content": { "mimeType": r["mimeType"].as_str().unwrap_or("") },
                });
                None
            }
            "Network.loadingFinished" => self.open.contains_key(&id).then_some(id),
            "Network.loadingFailed" => {
                let mut e = self.open.remove(&id)?;
                e["response"]["_error"] = json!(p["errorText"].as_str().unwrap_or("failed"));
                self.done.push(e);
                self.write();
                None
            }
            _ => None,
        }
    }

    /// A finished request's body (none: it had none, or it couldn't be read)
    pub fn body(&mut self, id: &str, body: Option<String>) {
        let Some(mut e) = self.open.remove(id) else { return };
        if let Some(b) = body {
            e["response"]["content"]["text"] = json!(scrub_body(&b));
        }
        self.done.push(e);
        self.write();
    }

    pub fn count(&self) -> usize {
        self.done.len()
    }

    /// The file as it stands (what's still open written as it is)
    pub fn write(&self) {
        let mut entries: Vec<Value> = self.done.clone();
        entries.extend(self.open.values().cloned());
        entries.sort_by(|a, b| a["startedDateTime"].as_str().cmp(&b["startedDateTime"].as_str()));
        let har = json!({ "log": {
            "version": "1.2",
            "creator": { "name": "PTS Workbench", "comment": "secrets (PIN, passwords, tokens, cookies) removed" },
            "entries": entries,
        }});
        if let Some(d) = self.file.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&self.file, serde_json::to_string_pretty(&har).unwrap_or_default());
    }
}

/// Seconds since 1970 as ISO 8601 (UTC)
fn iso(secs: f64) -> String {
    let t = secs as i64;
    let ms = ((secs - t as f64) * 1000.0) as i64;
    let days = t.div_euclid(86_400);
    let s = t.rem_euclid(86_400);
    // civil from days (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{ms:03}Z", s / 3600, s % 3600 / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    const JWT: &str = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";

    #[test]
    fn takes_secrets_out() {
        let mut v = json!({ "employeeId": "1234", "pin": "5678", "nested": { "newPin": "1111", "accessToken": JWT },
            "list": [JWT, "fine"], "companyNumber": "1" });
        scrub_json(&mut v);
        assert_eq!(v["employeeId"], "1234");
        assert_eq!(v["pin"], REMOVED);
        assert_eq!(v["nested"]["newPin"], REMOVED);
        assert_eq!(v["nested"]["accessToken"], REMOVED);
        assert_eq!(v["list"][0], REMOVED);
        assert_eq!(v["list"][1], "fine");
        assert_eq!(scrub_body("employee=1&pin=5678"), "employee=1&pin=[removed]");
        assert_eq!(scrub_url("https://x/a?date=2026-12-21&code=abc"), "https://x/a?date=2026-12-21&code=[removed]");
        let h = scrub_headers(&json!({ "authorization": format!("Bearer {JWT}"), "x-employee-id": "1234",
            "x-new": JWT, "new-pin": "9999", "Cookie": "a=b" }));
        let get = |n: &str| h.as_array().unwrap().iter().find(|x| x["name"] == n).unwrap()["value"].clone();
        assert_eq!(get("authorization"), REMOVED);
        assert_eq!(get("x-employee-id"), "1234");
        assert_eq!(get("x-new"), REMOVED);
        assert_eq!(get("new-pin"), REMOVED);
        assert_eq!(get("Cookie"), REMOVED);
        assert!(!scrub_text(&format!("token is Bearer {JWT}.")).contains("eyJ"));
    }

    #[test]
    fn records_only_the_sites_data_requests() {
        let dir = std::env::temp_dir().join(format!("webpane-capture-{}", std::process::id()));
        let mut r = Recorder::new(dir.join("x.har"), &["connectcdk.com"]);
        let send = |id: &str, kind: &str, url: &str| {
            json!({ "requestId": id, "type": kind, "wallTime": 1797000000.5,
                "request": { "method": "POST", "url": url, "headers": { "content-type": "application/json" },
                  "postData": "{\"pin\":\"1234\",\"punchType\":\"IN\"}" } })
        };
        assert_eq!(r.event("Network.requestWillBeSent", &send("1", "Fetch", "https://dms-etc-bff-jwt.na.connectcdk.com/v1/time-clock/1")), None);
        r.event("Network.requestWillBeSent", &send("2", "Script", "https://app.connectcdk.com/a.js"));
        r.event("Network.requestWillBeSent", &send("3", "XHR", "https://cdn.walkme.com/x"));
        r.event("Network.responseReceived", &json!({ "requestId": "1", "response": { "status": 200, "headers": {}, "mimeType": "application/json" } }));
        assert_eq!(r.event("Network.loadingFinished", &json!({ "requestId": "1" })).as_deref(), Some("1"));
        assert_eq!(r.event("Network.loadingFinished", &json!({ "requestId": "2" })), None);
        r.body("1", Some("{\"status\":\"IN\",\"token\":\"x\"}".into()));
        assert_eq!(r.count(), 1);
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("x.har")).unwrap()).unwrap();
        let e = &saved["log"]["entries"][0];
        assert_eq!(e["request"]["postData"]["text"], "{\"pin\":\"[removed]\",\"punchType\":\"IN\"}");
        assert_eq!(e["response"]["content"]["text"], "{\"status\":\"IN\",\"token\":\"[removed]\"}");
        assert_eq!(e["startedDateTime"], "2026-12-11T14:40:00.500Z");
        let _ = std::fs::remove_dir_all(dir);
    }
}