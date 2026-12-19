//! workbench:// links, from the website (prodealer.works/account/):
//!
//!   workbench://approve?code=K7QM-4XPA        approve signing in there (Settings › Linked accounts opens on it)
//!   workbench://open?ro=820367&vehicle=…&place={…}   open a bug report's RO on the page it happened on
//!
//! Windows is told to start the launcher with them (the current user's own registry: no admin rights), each time
//! the app starts, so it's always the launcher that's installed now. The launcher leaves a link in the app's inbox
//! (crates/launcher `leave_link`); the app looks there every second.

use workbench_net::Url;

/// What a link asks for
#[derive(Debug, Clone, PartialEq)]
pub enum Link {
    Approve(String),
    Open {
        ro: String,
        vehicle: String,
        place: Option<serde_json::Value>,
    },
}

/// A link read (none: not one of ours)
pub fn parse(link: &str) -> Option<Link> {
    let url = Url::parse(link.trim()).ok()?;
    if url.scheme() != "workbench" {
        return None;
    }
    let q = |k: &str| {
        url.query_pairs()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.trim().to_string())
            .unwrap_or_default()
    };
    // (workbench://open?… has "open" as its host; workbench:open?… as its path)
    let what = url
        .host_str()
        .map(str::to_string)
        .unwrap_or_else(|| url.path().trim_matches('/').to_string());
    match what.as_str() {
        "approve" => feedback::account::tidy_code(&q("code")).map(Link::Approve),
        "open" => {
            let ro: String = q("ro")
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                .take(20)
                .collect();
            let place = Some(q("place"))
                .filter(|p| !p.is_empty())
                .and_then(|p| serde_json::from_str(&p).ok());
            (!ro.is_empty() || place.is_some()).then_some(Link::Open {
                ro,
                vehicle: q("vehicle").chars().take(80).collect(),
                place,
            })
        }
        _ => None,
    }
}

/// Tells Windows to open workbench:// links with the launcher (when the app was started by it)
pub fn register() {
    #[cfg(windows)]
    {
        let Some(home) = std::env::var_os(launcher::ENV_HOME) else { return };
        let exe = std::path::PathBuf::from(home).join(launcher::LAUNCHER_EXE);
        if !exe.exists() {
            return;
        }
        let command = format!("\"{}\" \"%1\"", exe.display());
        let base = r"Software\Classes\workbench";
        set(base, "", "URL:Workbench");
        set(base, "URL Protocol", "");
        set(&format!(r"{base}\DefaultIcon"), "", &format!("\"{}\",0", exe.display()));
        set(&format!(r"{base}\shell\open\command"), "", &command);
    }
}

#[cfg(windows)]
fn set(key: &str, name: &str, value: &str) {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (k, n, v) = (wide(key), wide(name), wide(value));
    // (makes the key when it isn't there)
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            k.as_ptr(),
            if name.is_empty() { std::ptr::null() } else { n.as_ptr() },
            REG_SZ,
            v.as_ptr().cast(),
            (v.len() * 2) as u32,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_links() {
        assert_eq!(parse("workbench://approve?code=k7qm-4xpa"), Some(Link::Approve("K7QM-4XPA".into())));
        assert_eq!(parse("workbench://approve?code=nope"), None);
        let l = parse("workbench://open?ro=820367&vehicle=2023+Ford+Bronco+Sport&place=%7B%22tab%22%3A%22service%22%7D").unwrap();
        assert_eq!(
            l,
            Link::Open {
                ro: "820367".into(),
                vehicle: "2023 Ford Bronco Sport".into(),
                place: Some(serde_json::json!({ "tab": "service" })),
            }
        );
        assert_eq!(parse("https://open?ro=1"), None);
        assert_eq!(parse("workbench://open"), None);
    }
}