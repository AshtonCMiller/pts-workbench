//! The welcome screen: over the whole window each time the app opens (unless turned off with its checkbox). It greets
//! you by name, shows today at a glance (your ROs, your flagged hours, ROs waiting on parts), and compares the IDS,
//! FDRS and VCI Software on this computer (crate::software) with the newest on PTS's download page
//! (ford::rotunda), with a button to the download page when there's an update. It stays until you go on: Continue,
//! Enter or Esc lifts it away (ui_kit::anim::curtain).

use std::time::Instant;

use ford::rotunda::{Latest, Release, newer};

use crate::software::Installed;

/// Looking up the newest versions
#[derive(Debug, Clone, PartialEq)]
pub enum Check {
    Checking,
    Done(Latest),
    /// PTS wants a sign-in
    SignedOut,
    Failed(String),
}

/// One program's line
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// Still finding out
    Checking,
    UpToDate,
    Update(Release),
    NotInstalled,
    /// Installed, but the newest couldn't be looked up
    CantCheck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    Ids,
    Fdrs,
    Vci,
}

impl Program {
    pub const ALL: [Program; 3] = [Program::Ids, Program::Fdrs, Program::Vci];

    pub fn name(self) -> &'static str {
        match self {
            Program::Ids => "IDS",
            Program::Fdrs => "FDRS",
            Program::Vci => "VCI Software",
        }
    }

    /// What it is, under its name
    pub fn about(self) -> &'static str {
        match self {
            Program::Ids => "Integrated Diagnostic Software",
            Program::Fdrs => "Ford Diagnosis & Repair System",
            Program::Vci => "For the VCM 3 and VCMM",
        }
    }

    /// Its short mark on the card
    pub fn mark(self) -> &'static str {
        match self {
            Program::Ids => "IDS",
            Program::Fdrs => "FDRS",
            Program::Vci => "VCI",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Welcome {
    /// When it came up (its contents rise in)
    pub since: Instant,
    /// What's on this computer (none until read)
    pub installed: Option<Installed>,
    pub latest: Check,
    /// Lifting away (since); gone once it's done
    pub lifting: Option<Instant>,
}

impl Welcome {
    pub fn new() -> Self {
        Welcome {
            since: Instant::now(),
            installed: None,
            latest: Check::Checking,
            lifting: None,
        }
    }

    pub fn installed_version(&self, p: Program) -> Option<&str> {
        let i = self.installed.as_ref()?;
        match p {
            Program::Ids => i.ids.as_deref(),
            Program::Fdrs => i.fdrs.as_deref(),
            Program::Vci => i.vci.as_deref(),
        }
    }

    /// The newest of a program on Ford's page (once looked up)
    pub fn latest(&self, p: Program) -> Option<&Release> {
        let Check::Done(l) = &self.latest else { return None };
        match p {
            Program::Ids => l.ids.as_ref(),
            Program::Fdrs => l.fdrs.as_ref(),
            Program::Vci => l.vci.as_ref(),
        }
    }

    pub fn status(&self, p: Program) -> Status {
        let Some(installed) = &self.installed else {
            return Status::Checking;
        };
        let have = match p {
            Program::Ids => installed.ids.as_deref(),
            Program::Fdrs => installed.fdrs.as_deref(),
            Program::Vci => installed.vci.as_deref(),
        };
        let Some(have) = have else {
            return Status::NotInstalled;
        };
        match &self.latest {
            Check::Checking => Status::Checking,
            Check::SignedOut | Check::Failed(_) => Status::CantCheck,
            Check::Done(_) => match self.latest(p) {
                Some(r) if newer(&r.version, have) => Status::Update(r.clone()),
                Some(_) => Status::UpToDate,
                // (not on the page: nothing to compare with)
                None => Status::CantCheck,
            },
        }
    }

    /// Which programs it shows: IDS and FDRS always; VCI Software when it's installed or on Ford's page
    pub fn programs(&self) -> Vec<Program> {
        Program::ALL
            .into_iter()
            .filter(|&p| p != Program::Vci || self.installed_version(p).is_some() || self.latest(p).is_some())
            .collect()
    }
}

/// "Good morning" / "Good afternoon" / "Good evening" for an hour of the day
pub fn greeting(hour: u32) -> &'static str {
    match hour {
        4..=11 => "Good morning",
        12..=16 => "Good afternoon",
        _ => "Good evening",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(v: &str) -> Option<Release> {
        Some(Release {
            version: v.into(),
            url: format!("https://x/{v}.exe"),
        })
    }

    #[test]
    fn statuses() {
        let mut w = Welcome::new();
        assert_eq!(w.status(Program::Fdrs), Status::Checking);
        w.installed = Some(Installed {
            ids: None,
            fdrs: Some("50.5.4".into()),
            vci: Some("1.0.1.9".into()),
        });
        assert_eq!(w.status(Program::Ids), Status::NotInstalled);
        assert_eq!(w.status(Program::Fdrs), Status::Checking);
        w.latest = Check::Done(Latest {
            ids: rel("133.04"),
            fdrs: rel("50.5.4"),
            vci: rel("1.0.1.21"),
        });
        assert_eq!(w.status(Program::Fdrs), Status::UpToDate);
        assert!(matches!(w.status(Program::Vci), Status::Update(r) if r.version == "1.0.1.21"));
        w.latest = Check::SignedOut;
        assert_eq!(w.status(Program::Fdrs), Status::CantCheck);
        assert_eq!(w.status(Program::Ids), Status::NotInstalled);
    }

    #[test]
    fn greetings() {
        assert_eq!(greeting(7), "Good morning");
        assert_eq!(greeting(13), "Good afternoon");
        assert_eq!(greeting(21), "Good evening");
        assert_eq!(greeting(2), "Good evening");
    }
}