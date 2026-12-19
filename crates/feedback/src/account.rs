//! ProDealer accounts (the server: `sync-server/src/accounts.js`). Everyone has one, kept up by the app in the
//! background: it checks in when it starts and every hour with who you are (your store ID and employee number, as
//! in Settings), this computer's name, the app's version and update channel. Nothing to set up and nothing to sign
//! in to.
//!
//! Each computer (each profile on it) has a random secret of its own ([`new_secret`]), kept in the computer's
//! keyring by the app; the server only keeps its SHA-256. With it, the app can approve a sign-in on the website
//! ([`Client::approve`]: the code the website shows), and the Feedback password can make this account the owner
//! ([`Client::claim_owner`]).
//!
//! Flagged hours go with a check-in only when the person turns sharing on ([`Hours::share`]), for their store's
//! admins: this pay period's and the last's totals, nothing else.

use serde::{Deserialize, Serialize};
use serde_json::json;
use workbench_net::Method;

use crate::{Client, Error, Result};

/// What the app tells the server when it checks in
#[derive(Debug, Clone, Serialize)]
pub struct Checkin {
    pub device: String,
    /// Xtime store ID, P&A code, employee number, name (Settings)
    pub store: String,
    pub dealer: String,
    pub emp: String,
    pub name: String,
    /// The computer's name ("SERVICE-PC3")
    pub computer: String,
    pub version: String,
    /// "latest", "beta", "beta/<id>"
    pub channel: String,
    pub platform: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hours: Option<Hours>,
}

/// Flagged hours for the store's admins: shared (and these periods), or not (what was shared is deleted)
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Hours {
    pub share: bool,
    pub periods: Vec<Period>,
}

/// A pay period's flagged hours (start and end in ms; the end isn't in it)
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Period {
    pub start: i64,
    pub end: i64,
    pub flagged: f64,
    pub ros: u32,
}

/// What the server says back
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Answer {
    /// "owner", "admin" or "tech"
    pub role: String,
    /// Whether this computer may sign people in to the website (a store admin's or the owner's new computer waits
    /// until it's trusted there)
    pub trusted: bool,
    #[serde(default)]
    pub name: String,
}

impl Answer {
    pub fn role_label(&self) -> &'static str {
        match self.role.as_str() {
            "owner" => "Owner",
            "admin" => "Store admin",
            _ => "Technician",
        }
    }
}

/// A new secret for this computer: 64 hex characters
pub fn new_secret() -> String {
    format!("{}{}", crate::random_hex32(), crate::random_hex32())
}

/// Whether text is a secret as [`new_secret`] makes them
pub fn valid_secret(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A website code as typed ("k7qm 4xpa", "K7QM-4XPA") made tidy ("K7QM-4XPA"), or none when it can't be one
pub fn tidy_code(s: &str) -> Option<String> {
    let c: String = s
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (c.len() == 8).then(|| format!("{}-{}", &c[..4], &c[4..]))
}

impl Client {
    /// Checks in (makes the account the first time)
    pub async fn checkin(&self, c: &Checkin) -> Result<Answer> {
        let res = self
            .call(
                Method::POST,
                "/v1/account/checkin",
                Some(serde_json::to_value(c).unwrap_or_default()),
                None,
            )
            .await?;
        serde_json::from_str(&res.body).map_err(|e| Error::Server(format!("unreadable answer ({e})")))
    }

    /// Approves a sign-in on the website (its code)
    pub async fn approve(&self, device: &str, code: &str) -> Result<()> {
        self.call(
            Method::POST,
            "/v1/account/approve",
            Some(json!({ "device": device, "code": code })),
            None,
        )
        .await
        .map(|_| ())
    }

    /// The Feedback password makes this computer's account the owner
    pub async fn claim_owner(&self, admin_key: &str, device: &str) -> Result<()> {
        self.call(
            Method::POST,
            "/v1/account/claim-owner",
            Some(json!({ "device": device })),
            Some(admin_key),
        )
        .await
        .map(|_| ())
    }
}

/// What a failed approve says, in plain words
pub fn approve_error(e: &Error) -> String {
    match e {
        Error::Server(s) if s.contains("waiting") => {
            "This computer has to be trusted first: on the website, My account › Your computers (signed in from one \
             of your other computers)."
                .into()
        }
        Error::Server(s) if s.contains("code") => "That code isn't waiting any more. Get a new one on the website.".into(),
        Error::BadPassword => "This computer has no account yet. Check your store ID and employee number in Settings.".into(),
        e => e.to_string(),
    }
}

/// The page, for the website's own account pages
pub const ACCOUNT_PAGE: &str = "https://prodealer.works/account/";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_and_checks_secrets_and_codes() {
        let s = new_secret();
        assert!(valid_secret(&s), "{s}");
        assert_ne!(s, new_secret());
        assert_eq!(tidy_code(" k7qm 4xpa ").as_deref(), Some("K7QM-4XPA"));
        assert_eq!(tidy_code("K7QM-4XPA").as_deref(), Some("K7QM-4XPA"));
        assert_eq!(tidy_code("K7QM"), None);
    }

    #[test]
    fn says_what_it_sends() {
        let c = Checkin {
            device: "a".repeat(64),
            store: "1234".into(),
            dealer: "F1234".into(),
            emp: "111".into(),
            name: "Joe".into(),
            computer: "BAY3".into(),
            version: "0.6.0".into(),
            channel: "latest".into(),
            platform: "windows x86_64".into(),
            hours: None,
        };
        let v = serde_json::to_value(&c).unwrap();
        assert!(v.get("hours").is_none());
        assert_eq!(v["store"], "1234");
        let a: Answer = serde_json::from_str(r#"{"role":"admin","trusted":false,"name":"Joe"}"#).unwrap();
        assert_eq!((a.role_label(), a.trusted), ("Store admin", false));
    }
}