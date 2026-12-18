//! The diagnostic software on this computer, for the welcome screen: IDS, FDRS and VCI Software, as Windows lists them
//! in Settings › Apps (each program's own uninstall entry: its name and version). Read, never changed; no admin
//! needed. Elsewhere than Windows: none.

/// What's installed (none: not on this computer)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Installed {
    pub ids: Option<String>,
    pub fdrs: Option<String>,
    pub vci: Option<String>,
}

/// Which of the three a program is, by its name in Settings › Apps ("FDRS", "VCI Software 1.0.1.21", "IDS")
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Ids,
    Fdrs,
    Vci,
}

fn which(name: &str) -> Option<Which> {
    let n = name.trim().to_ascii_lowercase();
    let word = |w: &str| n == w || n.starts_with(&format!("{w} ")) || n.starts_with(&format!("{w}-"));
    if word("fdrs") || n.contains("diagnosis and repair system") || n.contains("diagnosis & repair system") {
        Some(Which::Fdrs)
    } else if n.starts_with("vci software") {
        Some(Which::Vci)
    } else if ids_name(&n) {
        Some(Which::Ids)
    } else {
        None
    }
}

/// IDS's own entry: "IDS", "IDS 133.01", "Ford IDS…", "Integrated Diagnostic Software" (not "IDS Help Viewer")
fn ids_name(n: &str) -> bool {
    let after = n.strip_prefix("ids").map(|r| r.trim_start_matches([' ', '-']));
    after.is_some_and(|r| r.is_empty() || r.starts_with(|c: char| c.is_ascii_digit() || c == 'v' || c == 'r'))
        || n.starts_with("ford ids")
        || n.contains("integrated diagnostic software")
}

/// Keeps a program found (the newest, when one's listed twice)
fn add(out: &mut Installed, name: &str, version: &str) {
    let Some(w) = which(name) else { return };
    let version = version.trim();
    if version.is_empty() {
        return;
    }
    let slot = match w {
        Which::Ids => &mut out.ids,
        Which::Fdrs => &mut out.fdrs,
        Which::Vci => &mut out.vci,
    };
    if slot
        .as_deref()
        .is_none_or(|v| ford::rotunda::compare(version, v) == std::cmp::Ordering::Greater)
    {
        *slot = Some(version.to_string());
    }
}

/// What's on this computer now
pub fn installed() -> Installed {
    let mut out = Installed::default();
    for (name, version) in uninstall_entries() {
        add(&mut out, &name, &version);
    }
    out
}

/// Every program's name and version in Windows' uninstall lists (for all users, 64- and 32-bit, and this user's)
#[cfg(windows)]
fn uninstall_entries() -> Vec<(String, String)> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW,
        RegGetValueW, RegOpenKeyExW,
    };

    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let root = wide(r"Software\Microsoft\Windows\CurrentVersion\Uninstall");
    let mut out = Vec::new();
    for (hive, view) in [
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        (HKEY_CURRENT_USER, 0),
    ] {
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: `root` ends in 0 and `key` receives the opened key, closed below
        if unsafe { RegOpenKeyExW(hive, root.as_ptr(), 0, KEY_READ | view, &mut key) } != ERROR_SUCCESS {
            continue;
        }
        let string = |sub: &[u16], value: &str| -> Option<String> {
            let value = wide(value);
            let mut buf = vec![0u16; 512];
            let mut size = (buf.len() * 2) as u32;
            // SAFETY: `sub` and `value` end in 0, and `buf` is `size` bytes long
            let status = unsafe {
                RegGetValueW(
                    key,
                    sub.as_ptr(),
                    value.as_ptr(),
                    RRF_RT_REG_SZ,
                    std::ptr::null_mut(),
                    buf.as_mut_ptr().cast(),
                    &mut size,
                )
            };
            if status != ERROR_SUCCESS {
                return None;
            }
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(String::from_utf16_lossy(&buf[..len]))
        };
        for i in 0.. {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            // SAFETY: `name` holds `len` characters; the other outputs aren't wanted
            let status = unsafe {
                RegEnumKeyExW(
                    key,
                    i,
                    name.as_mut_ptr(),
                    &mut len,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if status != ERROR_SUCCESS {
                break;
            }
            let sub: Vec<u16> = name[..len as usize].iter().copied().chain(std::iter::once(0)).collect();
            if let Some(display) = string(&sub, "DisplayName") {
                // (a program that doesn't record its version: the version at the end of its name)
                let version = string(&sub, "DisplayVersion")
                    .filter(|v| !v.trim().is_empty())
                    .or_else(|| {
                        display
                            .rsplit(' ')
                            .next()
                            .filter(|v| v.starts_with(|c: char| c.is_ascii_digit()))
                            .map(str::to_string)
                    })
                    .unwrap_or_default();
                out.push((display, version));
            }
        }
        // SAFETY: opened above
        unsafe { RegCloseKey(key) };
    }
    out
}

#[cfg(not(windows))]
fn uninstall_entries() -> Vec<(String, String)> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_programs_by_name() {
        let mut i = Installed::default();
        add(&mut i, "FDRS", "50.5.4");
        add(&mut i, "VCI Software 1.0.1.21", "1.0.1.21");
        add(&mut i, "IDS", "133.01.002");
        add(&mut i, "IDS Help Viewer", "2.1");
        add(&mut i, "Kids Paint", "3.0");
        add(&mut i, "FDRS", "47.5.4");
        assert_eq!(i.fdrs.as_deref(), Some("50.5.4"));
        assert_eq!(i.vci.as_deref(), Some("1.0.1.21"));
        assert_eq!(i.ids.as_deref(), Some("133.01.002"));
        assert_eq!(which("Ford Diagnosis and Repair System"), Some(Which::Fdrs));
        assert_eq!(which("IDSync"), None);
    }
}