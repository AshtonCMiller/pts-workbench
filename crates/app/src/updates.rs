//! The app updating itself while it's open (the Electron app's `app/updates.js`), from the sync server.
//!
//! Looking and downloading are the launcher's ([`launcher::update`]: the release files, delta patches, the update
//! channels), which it also does before the app opens, with a progress bar. Here: shortly after the app starts and
//! every 30 minutes, a newer version is looked for and downloaded in the background into the launcher's
//! `versions\<version>\` folder, and `versions\current.json` pointed at it; the launcher starts it on "Restart to
//! update" (or the next start). One that needs a newer launcher downloads the installer instead, which "Restart to
//! update" runs (silently: it puts everything in place and starts the app).
//!
//! The update channel ([`Updates::channel`]) is picked in Settings › About Workbench.
//!
//! Only on Windows, and only when started by the launcher (not while developing).

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use launcher::update::{self, Place};
pub use launcher::update::{ANY_BETA, Channel, Found, Ready, STABLE};
use launcher::{ENV_HOME, ENV_INSTALLED, ENV_VERSION, compare_versions};
use workbench_net::Http;

/// How often to look (seconds)
const CHECK_EVERY: i64 = 30 * 60;

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// Updates can't happen here (why)
    Off(String),
    Idle,
    Checking,
    /// Up to date: the newest version seen
    Current(Option<String>),
    Downloading(String),
    Ready(Ready),
    Failed(String),
}

/// What the app keeps about updates
#[derive(Debug, Clone)]
pub struct Updates {
    pub state: State,
    /// Which updates: [`STABLE`], [`ANY_BETA`] or a public beta channel's id
    pub channel: String,
    /// The version running
    pub running: String,
    /// When it last looked (seconds since 1970)
    pub checked_at: Option<i64>,
}

impl Default for Updates {
    fn default() -> Self {
        Self::new()
    }
}

impl Updates {
    pub fn new() -> Self {
        let launched = std::env::var(ENV_VERSION).ok().filter(|v| !v.is_empty());
        let running = launched.clone().unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
        let state = if !cfg!(windows) {
            State::Off("Updates come with the Windows app".into())
        } else if launched.is_none() {
            State::Off("Started without the launcher (while developing), so updates are off".into())
        } else {
            State::Idle
        };
        // no choice saved: a beta keeps getting betas (it was installed on purpose), a regular version regular ones
        let channel = update::saved_channel(&running);
        Self {
            state,
            channel,
            running,
            checked_at: None,
        }
    }

    pub fn on(&self) -> bool {
        !matches!(self.state, State::Off(_))
    }

    /// Time to look again (not while looking or downloading). Still looking with one waiting for a restart: a newer one
    /// may come out meanwhile (a beta waiting, and a regular version comes out: that one, and Beta updates off).
    pub fn due(&self, now: i64) -> bool {
        matches!(self.state, State::Idle | State::Current(_) | State::Failed(_) | State::Ready(_))
            && self.checked_at.is_none_or(|t| now - t >= CHECK_EVERY)
    }

    pub fn busy(&self) -> bool {
        matches!(self.state, State::Checking | State::Downloading(_))
    }

    /// Getting betas (any channel but Stable)
    pub fn beta(&self) -> bool {
        self.channel != STABLE
    }

    /// The update channel picked, kept in `updates.json`
    pub fn set_channel(&mut self, channel: &str) {
        self.channel = update::save_channel(channel);
        // (a version waiting for a restart may be the wrong kind now: look again)
        if matches!(self.state, State::Ready(_)) {
            self.state = State::Idle;
        }
        self.checked_at = None;
    }

    /// What the state says, in words (Settings)
    pub fn describe(&self) -> String {
        match &self.state {
            State::Off(why) => why.clone(),
            State::Idle => "Checks for updates shortly after the app starts".into(),
            State::Checking => "Checking for updates…".into(),
            State::Current(Some(latest)) if compare_versions(latest, &self.running) == Ordering::Greater => {
                format!("v{latest} is out, but couldn't be used here")
            }
            State::Current(_) => "Up to date".into(),
            State::Downloading(v) => format!("Downloading v{v}…"),
            State::Ready(r) => format!("v{} is ready: restart to update", r.version),
            State::Failed(e) => format!("Couldn't update: {e}"),
        }
    }
}

/// The public beta channels (`/updates/channels`), newest first
pub async fn channels(http: Http) -> Result<Vec<Channel>, String> {
    update::channels(&http).await
}

/// Looks for a newer version on a channel
pub async fn check(http: Http, channel: String, running: String) -> Result<Option<Found>, String> {
    update::check(&http, &channel, &running).await
}

/// Downloads a version found (only what's changed: delta patches, and files the same as ones here are copied) and
/// points `current.json` at it; or, when it needs a newer launcher, downloads its installer
pub async fn download(http: Http, found: Found) -> Result<Ready, String> {
    // files the same as ones already here (the running app's, the installed ones), or older ones to patch
    let running_folder = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let here: Vec<PathBuf> = [running_folder.clone(), std::env::var_os(ENV_HOME).map(PathBuf::from)]
        .into_iter()
        .flatten()
        .collect();
    let place = Place {
        here,
        installed: std::env::var(ENV_INSTALLED).unwrap_or_else(|_| launcher::INSTALLED_VERSION.to_string()),
        // the new version and the one running stay; older downloads go
        tidy_keeping: Some(running_folder),
    };
    update::download(&http, &found, &place, &mut |_| true).await
}

/// The code the app exits with once its window is closed: set for "Restart to update"
static EXIT_CODE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// After the app's window closed: the code to exit with
pub fn exit_code() -> i32 {
    EXIT_CODE.load(std::sync::atomic::Ordering::SeqCst)
}

/// "Restart to update": an installer is started (it puts everything in place and starts the app again); otherwise
/// the app closes for the launcher to start the new version. Tells the app to close (or why it can't).
pub fn restart(ready: &Ready) -> Result<(), String> {
    match &ready.installer {
        Some(setup) => {
            std::process::Command::new(setup)
                .arg("/S")
                .spawn()
                .map_err(|e| format!("couldn't start the installer ({e})"))?;
            EXIT_CODE.store(0, std::sync::atomic::Ordering::SeqCst);
        }
        None => EXIT_CODE.store(launcher::RESTART_CODE, std::sync::atomic::Ordering::SeqCst),
    }
    Ok(())
}