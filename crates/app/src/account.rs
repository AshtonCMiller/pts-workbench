//! Your ProDealer account (crates/feedback `account`), kept up in the background: the app checks in when it starts
//! and every hour, with no setup and nothing to sign in to. This computer's secret (one per profile) is made the
//! first time and kept in the keyring, never in a file.
//!
//! Each check-in also carries your flagged hours for this pay period and the last (their totals and how many ROs),
//! for your store's admins.
//!
//! Settings › Linked accounts shows your account and approves a sign-in on prodealer.works (the code the website shows,
//! or opened straight on it from the website's workbench:// link).

use chrono::Local;
use feedback::account::{Answer, Checkin, Hours, Period, new_secret, valid_secret};

use crate::settings::Settings;

/// The keyring entry for this profile's secret
fn entry() -> Option<keyring::Entry> {
    let scope = crate::profiles::scope();
    let user = if scope.is_empty() {
        "account-device".to_string()
    } else {
        format!("account-device:{scope}")
    };
    keyring::Entry::new("PTS Workbench", &user).ok()
}

/// This computer's (this profile's) secret, made the first time; none when the keyring can't be used
pub fn secret() -> Option<String> {
    let e = entry()?;
    if let Ok(s) = e.get_password() {
        if valid_secret(&s) {
            return Some(s);
        }
    }
    let s = new_secret();
    e.set_password(&s).ok()?;
    // (read back: some keyrings say yes and keep nothing)
    e.get_password().ok().filter(|k| *k == s)
}

/// The computer's name ("SERVICE-PC3")
pub fn computer_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// Where the account is
#[derive(Debug, Clone, Default)]
pub struct Account {
    /// The server's last answer
    pub answer: Option<Answer>,
    /// Why the last check-in didn't work (kept quiet: shown only in Settings)
    pub error: Option<String>,
    pub checking: bool,
    /// Settings › Linked accounts: the website's code as typed, approving it, and what happened
    pub code: String,
    pub approving: bool,
    pub note: Option<String>,
}

/// What a check-in sends (none until Settings say who you are, or with no keyring)
pub fn checkin(settings: &Settings, hours: &hours::Hours, channel: &str, now_ms: i64) -> Option<Checkin> {
    let (store, emp) = (settings.store_id.trim(), settings.employee_number.trim());
    if store.is_empty() || emp.is_empty() {
        return None;
    }
    let periods = [0, -1]
        .into_iter()
        .map(|offset| {
            let r = hours.report(&Local, now_ms, offset, xtime::ro::SPIFF_OVER);
            let mut ros: Vec<&str> = r.flags.iter().map(|f| f.ro.as_str()).collect();
            ros.sort_unstable();
            ros.dedup();
            Period {
                start: r.period.start,
                end: r.period.end,
                flagged: r.total,
                ros: ros.len() as u32,
            }
        })
        .collect();
    Some(Checkin {
        device: secret()?,
        store: store.to_string(),
        dealer: settings.dealer_code.trim().to_string(),
        emp: emp.to_string(),
        name: settings.name.trim().to_string(),
        computer: computer_name(),
        version: std::env::var(launcher::ENV_VERSION).unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into()),
        channel: if channel.is_empty() { "latest".into() } else { channel.to_string() },
        platform: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        hours: Some(Hours { share: true, periods }),
    })
}