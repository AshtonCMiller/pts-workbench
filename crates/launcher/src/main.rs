//! The launcher: the program people start. Shows a small loading window straight away, looks for an update and
//! downloads it (with a progress bar: [`update_first`]), picks the app version to run (see lib.rs), runs it, and closes
//! the loading window once the app's window is up. Starts the app again for "Restart to update". Anything given to the
//! launcher is passed on to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // no console window on Windows

mod splash;

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use launcher::update::{self, Place, Progress};
use launcher::{
    Choice, ENV_HOME, ENV_INSTALLED, ENV_VERSION, INSTALLED_VERSION, LAUNCHER_LEVEL, READY_LINE, RESTART_CODE, choose, has_started,
    set_aside, updates_dir,
};
use splash::Splash;
use workbench_net::Http;

/// The loading window closes by itself after this, whatever the app's doing
const SPLASH_AT_MOST: Duration = Duration::from_secs(30);

/// Looking for an update before the app opens takes at most this long (a slow or missing connection: the app opens,
/// and looks itself once it's up)
const CHECK_AT_MOST: Duration = Duration::from_millis(2500);
/// Not looked again when the launcher or the app looked this recently (seconds): the app downloads what it finds while
/// it's open, so there's nothing to wait for
const CHECKED_RECENTLY: u64 = 5 * 60;
/// An update is downloaded before the app opens when it looks like taking at most this long in all (seconds). Longer
/// (a slow connection): the app opens, and finishes it in the background; what's downloaded so far is kept.
const DOWNLOAD_AT_MOST: f64 = 45.0;
/// Nothing downloaded at all after this long (seconds): left to the app
const NOTHING_COMING_AFTER: f64 = 20.0;
/// The same as the app's (some networks treat other programs differently)
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";
/// Set (to anything) to skip looking for updates before the app opens
const ENV_NO_UPDATE: &str = "PTS_WORKBENCH_NO_UPDATE";

fn main() -> ExitCode {
    // the loading window shares the app's taskbar button (and a pinned one)
    launcher::use_app_id();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // a workbench:// link (from the website): into the app's inbox; when it's open already, that's all
    if let Some(link) = launcher::link_in(&args).map(str::to_string) {
        launcher::leave_link(&link);
        if launcher::app_running() {
            return ExitCode::SUCCESS;
        }
        args.retain(|a| !a.trim().starts_with(launcher::LINK_SCHEME));
    }
    let here = match std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        Some(d) => d,
        None => return ExitCode::FAILURE,
    };
    let updates = updates_dir();
    let mut first = true;

    loop {
        let splash = Splash::show("PTS Workbench", "Loading the workbench…");
        // (only when it's started: "Restart to update" already has its update)
        if std::mem::take(&mut first) {
            update_first(&splash, &here, &updates);
        }
        let choice = choose(&here, &updates);
        let child = Command::new(choice.exe())
            .args(&args)
            .env(ENV_VERSION, choice.version())
            .env(ENV_INSTALLED, INSTALLED_VERSION)
            .env(ENV_HOME, &here)
            .stdout(Stdio::piped())
            .spawn();
        let status = match child {
            Ok(mut child) => {
                // the app says when its window is up: the loading window goes then (or after a while regardless)
                if let Some(out) = child.stdout.take() {
                    let s = splash.clone();
                    std::thread::spawn(move || {
                        for line in BufReader::new(out).lines().map_while(Result::ok) {
                            if line.trim() == READY_LINE {
                                s.close();
                            }
                        }
                    });
                }
                let s = splash.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(SPLASH_AT_MOST);
                    s.close();
                });
                child.wait()
            }
            Err(e) => Err(e),
        };
        splash.close();
        match (&choice, status) {
            // "Restart to update": pick again (the new version, if one was downloaded)
            (_, Ok(s)) if s.code() == Some(RESTART_CODE) => continue,
            // a downloaded version that didn't start, or failed before its window was up: set it aside, use the installed one
            (Choice::Downloaded { version, .. }, Err(e)) => set_aside(&updates, version, &e.to_string()),
            (Choice::Downloaded { version, .. }, Ok(s)) if !s.success() && !has_started(&updates, version) => {
                set_aside(&updates, version, &format!("exited with {s} before its window was up"));
            }
            // otherwise the app is done: so is the launcher
            (_, Ok(s)) => return ExitCode::from(s.code().unwrap_or(0).clamp(0, 255) as u8),
            (Choice::Installed { .. }, Err(_)) => return ExitCode::FAILURE,
        }
    }
}

/// Looks for an update before the app opens and downloads it, showing how that's going on the loading window: the
/// app then opens up to date. Quick when there's nothing new (one small request, and none when it looked a moment ago);
/// anything that doesn't work out, or a download that'd take a while, leaves it to the app (it looks too, once it's
/// open, and carries on with a download from where this one stopped).
fn update_first(splash: &Splash, here: &Path, updates: &Path) {
    if !cfg!(windows) || std::env::var_os(ENV_NO_UPDATE).is_some() || update::checked_within(CHECKED_RECENTLY) {
        return;
    }
    // (what it'd start now: only looked at, so it doesn't count as a try at starting it)
    let running = launcher::chosen_version(here, updates);
    let channel = update::saved_channel(&running);
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
        return;
    };
    let began = Instant::now();
    let done = rt.block_on(async {
        let http = Http::new(USER_AGENT).ok()?;
        let found = match tokio::time::timeout(CHECK_AT_MOST, update::check(&http, &channel, &running)).await {
            Ok(Ok(Some(f))) => f,
            Ok(Ok(None)) => {
                log(&format!("v{running}: up to date ({} ms)", began.elapsed().as_millis()));
                return None;
            }
            Ok(Err(e)) => {
                log(&format!("v{running}: couldn't look ({e})"));
                return None;
            }
            Err(_) => {
                log(&format!(
                    "v{running}: looking took over {} ms, left to the app",
                    CHECK_AT_MOST.as_millis()
                ));
                return None;
            }
        };
        // one that needs a new launcher comes with the installer: the app gets that (and asks for a restart)
        if found.manifest.launcher > LAUNCHER_LEVEL {
            log(&format!(
                "v{} needs a new launcher: left to the app (installer)",
                found.manifest.version
            ));
            return None;
        }
        // a beta replaced by a regular version: back on the Stable channel (as the app does)
        if found.leave_beta {
            update::save_channel(update::STABLE);
        }
        let title = format!("Updating to v{}", found.manifest.version);
        splash.progress(&title, "Getting the update ready…", "", Some(0.0));
        let started = Instant::now();
        let mut shown = Instant::now() - Duration::from_secs(1);
        // the speed is only measured once bytes are coming in (getting ready, reading the files already here and
        // copying the ones that didn't change take a moment first, and aren't downloading)
        let mut flowing: Option<(Instant, u64)> = None;
        let mut gave_up: Option<String> = None;
        let mut tell = |p: &Progress| -> bool {
            if p.done < p.total {
                match flowing {
                    None if p.done > 0 => flowing = Some((Instant::now(), p.done)),
                    // nothing's come in at all for a good while
                    None if started.elapsed().as_secs_f64() > NOTHING_COMING_AFTER => {
                        gave_up = Some("nothing downloaded".into());
                        return false;
                    }
                    Some((t0, d0)) => {
                        let secs = t0.elapsed().as_secs_f64();
                        let rate = p.done.saturating_sub(d0) as f64 / secs.max(0.001);
                        let left = (p.total - p.done) as f64 / rate.max(1.0);
                        // taking a while: the app opens instead, and finishes it in the background
                        if secs > 3.0 && left > DOWNLOAD_AT_MOST {
                            gave_up = Some(format!("slow (about {left:.0} s left)"));
                            return false;
                        }
                    }
                    None => {}
                }
            }
            // (the window's told up to 30 times a second: plenty for the bar to glide)
            if shown.elapsed() >= Duration::from_millis(33) || p.done >= p.total {
                shown = Instant::now();
                let (line, detail) = if p.total == 0 {
                    ("Putting it in place…".to_string(), String::new())
                } else {
                    let amount = update::amount(p.done, p.total);
                    let left = flowing.and_then(|(t0, d0)| {
                        update::time_left(p.done.saturating_sub(d0), p.total.saturating_sub(d0), t0.elapsed().as_secs_f64())
                    });
                    let detail = match left {
                        Some(left) => format!("{amount}  ·  {left}"),
                        None => amount,
                    };
                    ("Downloading what's changed…".to_string(), detail)
                };
                let fraction = if p.total == 0 { 1.0 } else { p.done as f32 / p.total as f32 };
                splash.progress(&title, &line, &detail, Some(fraction));
            }
            true
        };
        let place = Place {
            here: vec![here.to_path_buf()],
            installed: INSTALLED_VERSION.to_string(),
            // (an app that's already open may be running one of the other downloads)
            tidy_keeping: None,
        };
        let got = update::download(&http, &found, &place, &mut tell).await;
        let v = &found.manifest.version;
        let took = started.elapsed().as_secs_f64();
        match got {
            Ok(ready) => {
                log(&format!("v{running} → v{v}: downloaded in {took:.1} s"));
                Some((title, ready.version))
            }
            Err(e) if e == update::STOPPED => {
                log(&format!(
                    "v{running} → v{v}: left to the app after {took:.1} s, {}",
                    gave_up.unwrap_or_default()
                ));
                None
            }
            Err(e) => {
                log(&format!("v{running} → v{v}: failed after {took:.1} s ({e})"));
                None
            }
        }
    });
    match done {
        Some((title, version)) => splash.progress(&title, &format!("Starting v{version}…"), "", Some(1.0)),
        None => splash.progress("PTS Workbench", "Loading the workbench…", "", None),
    }
}

/// Notes what the launcher's own update did (`versions\launcher.log`: no customer data, only versions and times), so
/// an update the app had to finish can be explained
fn log(line: &str) {
    use std::io::Write;
    let file = updates_dir().join("launcher.log");
    // (kept small: started afresh past 64 KB)
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > 64 * 1024) {
        let _ = std::fs::remove_file(&file);
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
        let _ = writeln!(f, "{secs} {line}");
    }
}