//! The newest IDS, FDRS and VCI Software, from PTS's Rotunda download page
//! (`/Rotunda/MCSIDSDownloadSoftware`, the "Subscription Software Download Links"): the versions are read from the
//! names of the files it links to (`IDS-133.01_Full.exe`, `IDS-133.04.exe`, `FDRS_50.5.4.exe`,
//! `VCI_Software_1.0.1.21.exe`). Needs the PTS sign-in, like any PTS page. [`newer`] compares a version with what's
//! installed.

use std::cmp::Ordering;

use workbench_net::Url;

use crate::{Error, Ford, Result, paths};

/// The download page
pub const PAGE: &str = "https://www.fordtechservice.dealerconnection.com/Rotunda/MCSIDSDownloadSoftware";

/// A program's newest version on the page, and the file it links to
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
}

/// The newest of each (none: not on the page)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Latest {
    pub ids: Option<Release>,
    pub fdrs: Option<Release>,
    pub vci: Option<Release>,
}

/// A version's numbers ("133.04" → [133, 4]; anything after the numbers is left off)
fn numbers(v: &str) -> Vec<u64> {
    v.trim()
        .trim_start_matches(['v', 'V', 'R', 'r'])
        .split(['.', '_', '-', ' '])
        .map_while(|p| p.parse().ok())
        .collect()
}

/// Two versions, number by number (a missing number counts as 0)
pub fn compare(a: &str, b: &str) -> Ordering {
    let (a, b) = (numbers(a), numbers(b));
    (0..a.len().max(b.len()))
        .map(|i| a.get(i).unwrap_or(&0).cmp(b.get(i).unwrap_or(&0)))
        .find(|o| o.is_ne())
        .unwrap_or(Ordering::Equal)
}

/// Whether `latest` is newer than what's installed. Only as many numbers as `latest` has count: an installed
/// "133.04.002" is the page's "133.04".
pub fn newer(latest: &str, installed: &str) -> bool {
    let (l, i) = (numbers(latest), numbers(installed));
    if l.is_empty() || i.is_empty() {
        return false;
    }
    let i: Vec<u64> = (0..l.len()).map(|n| *i.get(n).unwrap_or(&0)).collect();
    l > i
}

/// The version in a file's name, after `prefix` and up to `.exe` (or `_Full.exe`): only numbers and dots
fn version_in(name: &str, prefix: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    let rest = lower.strip_prefix(&prefix.to_ascii_lowercase())?;
    let rest = rest.strip_suffix(".exe")?;
    let rest = rest.strip_suffix("_full").unwrap_or(rest);
    let ok = !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit() || c == '.') && rest.contains(|c: char| c.is_ascii_digit());
    ok.then(|| rest.trim_matches('.').to_string())
}

/// Reads the page: every link's file name, the newest of each program kept
pub fn parse(html: &str) -> Latest {
    let mut out = Latest::default();
    let keep = |slot: &mut Option<Release>, version: String, url: &str| {
        if slot.as_ref().is_none_or(|r| compare(&version, &r.version) == Ordering::Greater) {
            *slot = Some(Release {
                version,
                url: url.to_string(),
            });
        }
    };
    for url in links(html) {
        let path = url.split(['?', '#']).next().unwrap_or("");
        let name = path.rsplit('/').next().unwrap_or("");
        if let Some(v) = version_in(name, "IDS-") {
            keep(&mut out.ids, v, &url);
        } else if let Some(v) = version_in(name, "FDRS_") {
            keep(&mut out.fdrs, v, &url);
        } else if let Some(v) = version_in(name, "VCI_Software_") {
            keep(&mut out.vci, v, &url);
        }
    }
    out
}

/// Every `href="…"` in the page
fn links(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut at = 0;
    while let Some(i) = lower[at..].find("href=") {
        let start = at + i + 5;
        let quote = html[start..].chars().next();
        let (from, end) = match quote {
            Some(q @ ('"' | '\'')) => {
                let from = start + 1;
                (from, html[from..].find(q).map(|e| from + e))
            }
            _ => (start, html[start..].find([' ', '>']).map(|e| start + e)),
        };
        let Some(end) = end else { break };
        out.push(html[from..end].replace("&amp;", "&"));
        at = end;
    }
    out
}

impl Ford {
    /// The newest IDS, FDRS and VCI Software on PTS's download page. [`Error::NeedsLogin`] when PTS wants a sign-in.
    pub async fn latest_software(&self) -> Result<Latest> {
        let url = Url::parse(PAGE).map_err(|_| Error::Format("Not an address".into()))?;
        let page = self.text(url).await?;
        let latest = parse(&page);
        if latest == Latest::default() {
            self.log("   no IDS / FDRS / VCI Software links on the download page");
            return Err(Error::Format(format!(
                "Couldn't find the versions on Ford's download page ({})",
                paths::PTS_HOST
            )));
        }
        Ok(latest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_download_page() {
        let l = parse(include_str!("rotunda_page.html"));
        // the full install is 133.01; the update on top of it, 133.04
        let ids = l.ids.unwrap();
        assert_eq!(ids.version, "133.04");
        assert!(ids.url.ends_with("/IDS-133.04.exe"));
        assert_eq!(l.fdrs.unwrap().version, "50.5.4");
        assert_eq!(l.vci.unwrap().version, "1.0.1.21");
    }

    #[test]
    fn compares_versions() {
        assert!(newer("133.04", "133.01.002"));
        assert!(!newer("133.04", "133.04.002"));
        assert!(!newer("50.5.4", "50.5.4"));
        assert!(newer("50.5.4", "47.5.4"));
        assert!(newer("1.0.1.21", "1.0.1.9"));
        assert!(!newer("1.0.1.21", "1.0.2.0"));
        assert!(!newer("", "1.0"));
        assert_eq!(compare("133.04", "133.1"), Ordering::Greater);
        assert_eq!(compare("R133.01", "133.01"), Ordering::Equal);
    }

    #[test]
    fn only_program_files_count() {
        let page = r#"<a href="https://x/IDS/FDRS/2021_F150/2021_F150_50L_PCM_RESET_PACKAGE.zip">reset</a>
            <a href='https://x/FDRS_R50.5.2_Release_Notes.pdf'>notes</a>
            <a href="https://x/IDS-Help.exe">help</a>"#;
        assert_eq!(parse(page), Latest::default());
    }
}