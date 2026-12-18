//! Updating, shared by the launcher (it looks before the app opens: main.rs) and the app (it looks shortly after it
//! starts and every 30 minutes: crates/app/src/updates.rs).
//!
//! Each release built by `.github/workflows/release.yml` has `workbench.json`: its version, the launcher level it
//! needs, and each of its files with its size and SHA-256 (the app, the sign-in window, the PDF engine, the
//! launcher), plus the installer. The workflow puts them on the server (sync-server/src/releases.js):
//! `/updates/<tag>/<file>`, with `/updates/latest/workbench.json` the newest regular version's and
//! `/updates/beta/workbench.json` the newest beta's.
//!
//! **Delta patches**: a file that changed also lists patches from the versions people are most likely on (what the
//! channels pointed at when the release was built). A patch is the new file compressed with zstd using the old file as
//! its reference, so it holds little more than what changed: usually a fraction of the file. With the old file here
//! (the running version, the installed one or another download), only the patch is downloaded and the new file is
//! made from the two, then checked against its SHA-256 like any download. Without it, or if anything about the patch
//! doesn't work out, the whole file is downloaded instead.
//!
//! The update channel ([`STABLE`], [`ANY_BETA`] or a public beta channel, picked in Settings › About Workbench) is kept
//! in `updates.json` in the app's folder (the computer's, not a profile's). A computer that had "Beta updates" on
//! before there were channels gets the newest beta of any. Leaving a beta goes back to the newest regular version, even
//! though it's "older". A beta running when a regular version newer than it comes out goes to that regular version
//! (not a newer beta) and back to Stable: the beta's done its job.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use workbench_net::{Http, Method, Url};

use crate::{Current, LAUNCHER_LEVEL, compare_versions, updates_dir, write_current};

/// Each release's list of its files
pub const MANIFEST: &str = "workbench.json";
/// One file's download, at most (a big file on a slow connection takes a while)
const FILE_AT_MOST: Duration = Duration::from_secs(20 * 60);
/// What a download that was stopped (by the progress callback) fails with
pub const STOPPED: &str = "stopped";

/// A release's `workbench.json`
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub version: String,
    /// The launcher it needs ([`LAUNCHER_LEVEL`]): newer than this one's, and only the installer will do
    pub launcher: u32,
    /// The program files, each to sit in the version's folder
    pub files: Vec<FileInfo>,
    /// The installer (for a new launcher)
    pub setup: Option<FileInfo>,
    /// Its "What's new" (the app's whats-new.md)
    pub notes: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileInfo {
    pub name: String,
    pub size: u64,
    /// Lowercase hex
    pub sha256: String,
    /// Ways to make it from an older version's file instead of downloading it whole
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub patches: Vec<Patch>,
}

/// A delta patch: the file made from an older one (see the top of this file)
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Patch {
    /// The SHA-256 of the older file it's made from (lowercase hex), and its size (0: not known), so only files that
    /// size need reading to find it
    pub from: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub from_size: u64,
    /// The patch's own file in the release, its size and SHA-256
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// `updates.json` (`beta`: from before there were channels)
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Prefs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    beta: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    channel: Option<String>,
}

/// The Stable channel: regular versions only
pub const STABLE: &str = "";
/// The newest beta, whichever channel it's from (what "Beta updates" was)
pub const ANY_BETA: &str = "beta";

/// A public beta channel (one branch's betas), as `/updates/channels` lists them
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Channel {
    /// Its name in addresses ("rust-rewrite")
    pub id: String,
    /// As it's shown ("Rust rewrite")
    pub name: String,
    /// Its newest version, and when it came out (ms)
    pub version: String,
    pub at: i64,
}

/// A channel's name as it can be used in an address: lowercase letters, digits and dashes (none: not one)
pub fn channel_id(s: &str) -> Option<&str> {
    let ok = !s.is_empty() && s.len() <= 40 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    ok.then_some(s)
}

fn prefs_file() -> PathBuf {
    crate::app_dir().join("updates.json")
}

/// The channel saved in `updates.json`, for the version running
pub fn saved_channel(running: &str) -> String {
    let saved: Prefs = std::fs::read_to_string(prefs_file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    channel_from(&saved, running)
}

/// Keeps the channel picked in `updates.json`. Gives the channel as it was kept.
pub fn save_channel(channel: &str) -> String {
    let channel = if channel == ANY_BETA {
        ANY_BETA
    } else {
        channel_id(channel).unwrap_or(STABLE)
    };
    let file = prefs_file();
    let mut v: serde_json::Value = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(|v: &serde_json::Value| v.is_object())
        .unwrap_or_else(|| serde_json::json!({}));
    // (`beta` is from before there were channels: the channel decides now)
    if let Some(o) = v.as_object_mut() {
        o.remove("beta");
    }
    v["channel"] = serde_json::Value::String(channel.to_string());
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&file, serde_json::to_string_pretty(&v).unwrap_or_default());
    channel.to_string()
}

/// The channel saved (from before there were channels: "Beta updates" on is the newest beta of any; none saved: a beta
/// running keeps getting betas, it was installed on purpose)
fn channel_from(saved: &Prefs, running: &str) -> String {
    match (&saved.channel, saved.beta) {
        (Some(c), _) if c == ANY_BETA => ANY_BETA.into(),
        (Some(c), _) => channel_id(c).unwrap_or(STABLE).into(),
        (None, Some(true)) => ANY_BETA.into(),
        (None, Some(false)) => STABLE.into(),
        (None, None) if running.contains('-') => ANY_BETA.into(),
        (None, None) => STABLE.into(),
    }
}

/// Where the releases are
pub fn base() -> String {
    format!("{}/updates", workbench_sync::URL.trim_end_matches('/'))
}

/// A version's release tag ("0.5.0-beta.3" → "v0.5.0-beta.3", as the workflow names them)
pub fn tag_of(version: &str) -> String {
    format!("v{version}")
}

fn url(s: &str) -> Result<Url, String> {
    Url::parse(s).map_err(|_| format!("bad address {s}"))
}

/// A newer version found: its release's tag, what's in it, whether it's "older" (leaving beta), and whether it's the
/// regular version a beta's been replaced by (Beta updates are turned off)
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub tag: String,
    pub manifest: Manifest,
    pub downgrade: bool,
    pub leave_beta: bool,
}

/// A version downloaded: ready for "Restart to update" (its installer, when it needs one)
#[derive(Debug, Clone, PartialEq)]
pub struct Ready {
    pub version: String,
    pub installer: Option<PathBuf>,
    /// Its "What's new"
    pub notes: String,
}

/// The public beta channels (`/updates/channels`), newest first
pub async fn channels(http: &Http) -> Result<Vec<Channel>, String> {
    let address = format!("{}/channels", base());
    let res = http
        .send(Http::request(Method::GET, url(&address)?).header("Accept", "application/json, */*"))
        .await
        .map_err(|e| format!("couldn't reach the update server ({e})"))?;
    if !res.ok() {
        return Err(format!("the update server answered {}", res.status.as_u16()));
    }
    #[derive(Deserialize)]
    struct List {
        #[serde(default)]
        channels: Vec<Channel>,
    }
    let list: List = serde_json::from_str(&res.body).map_err(|e| format!("the list couldn't be read ({e})"))?;
    let mut out: Vec<Channel> = list.channels.into_iter().filter(|c| channel_id(&c.id).is_some()).collect();
    out.sort_by(|a, b| b.at.cmp(&a.at));
    Ok(out)
}

/// The beta channel's pick: the newer of the newest regular version and the newest beta, as long as it's newer than
/// what's running
pub fn beta_pick(latest: Option<Manifest>, beta: Option<Manifest>, running: &str) -> Option<Manifest> {
    [latest, beta]
        .into_iter()
        .flatten()
        .filter(|m| compare_versions(&m.version, running) == Ordering::Greater)
        .max_by(|a, b| compare_versions(&a.version, &b.version))
}

/// Whether the newest regular version should be taken: newer, or leaving a beta (as long as it's another version)
pub fn take_regular(latest: &str, running: &str) -> Option<bool> {
    let newer = compare_versions(latest, running) == Ordering::Greater;
    let leaving_beta = running.contains('-') && latest != running;
    (newer || leaving_beta).then_some(!newer)
}

/// Whether a beta that's running is done with: a regular version newer than it is out ("0.5.1" for "0.5.0-beta.50",
/// and "0.5.0" too: the release is newer than its betas)
pub fn beta_replaced(latest_regular: &str, running: &str) -> bool {
    running.contains('-') && compare_versions(latest_regular, running) == Ordering::Greater
}

/// A release's manifest (none when there isn't one yet)
async fn manifest_at(http: &Http, address: &str) -> Result<Option<Manifest>, String> {
    let res = http
        .send(Http::request(Method::GET, url(address)?).header("Accept", "application/json, */*"))
        .await
        .map_err(|e| format!("couldn't reach the update server ({e})"))?;
    if res.status.as_u16() == 404 {
        return Ok(None);
    }
    if !res.ok() {
        return Err(format!("the update server answered {}", res.status.as_u16()));
    }
    serde_json::from_str(&res.body)
        .map(Some)
        .map_err(|e| format!("its file list couldn't be read ({e})"))
}

/// When it last looked (by the launcher or the app: `versions\checked`, seconds since 1970)
fn checked_file() -> PathBuf {
    updates_dir().join("checked")
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Whether it looked (and was up to date, or downloaded what it found) within the last `secs` seconds
pub fn checked_within(secs: u64) -> bool {
    let at: u64 = std::fs::read_to_string(checked_file())
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0);
    now_secs().saturating_sub(at) < secs
}

/// Notes that it just looked and nothing's left to do (up to date, or the new version's downloaded)
pub fn mark_checked() {
    let file = checked_file();
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(file, now_secs().to_string());
}

/// Looks for a newer version than `running` on a channel (see the top of this file)
pub async fn check(http: &Http, channel: &str, running: &str) -> Result<Option<Found>, String> {
    let found = look(http, channel, running).await?;
    if found.is_none() {
        mark_checked();
    }
    Ok(found)
}

async fn look(http: &Http, channel: &str, running: &str) -> Result<Option<Found>, String> {
    let base = base();
    if channel == STABLE {
        let Some(m) = manifest_at(http, &format!("{base}/latest/{MANIFEST}")).await? else {
            return Ok(None);
        };
        return Ok(take_regular(&m.version, running).map(|downgrade| Found {
            tag: tag_of(&m.version),
            manifest: m,
            downgrade,
            leave_beta: false,
        }));
    }
    // both at once (the launcher's waiting on this before the app opens)
    let beta_address = match channel_id(channel).filter(|c| *c != ANY_BETA) {
        // this channel's (a channel that's gone: none, so regular versions)
        Some(c) => format!("{base}/beta/{c}/{MANIFEST}"),
        // the newest beta of any
        None => format!("{base}/beta/{MANIFEST}"),
    };
    let latest_address = format!("{base}/latest/{MANIFEST}");
    let (latest, newest_beta) = tokio::join!(manifest_at(http, &latest_address), manifest_at(http, &beta_address));
    let (latest, newest_beta) = (latest?, newest_beta?);
    // a beta running, and a regular version newer than it out: that one (not a newer beta), and back to Stable
    if let Some(m) = latest.as_ref().filter(|m| beta_replaced(&m.version, running)) {
        return Ok(Some(Found {
            tag: tag_of(&m.version),
            manifest: m.clone(),
            downgrade: false,
            leave_beta: true,
        }));
    }
    Ok(beta_pick(latest, newest_beta, running).map(|m| Found {
        tag: tag_of(&m.version),
        manifest: m,
        downgrade: false,
        leave_beta: false,
    }))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// Only a plain file or folder name (nothing that leaves the folder it's meant for)
fn plain_name(s: &str) -> Option<String> {
    let n = Path::new(s).file_name()?.to_str()?.to_string();
    (!n.is_empty() && n != "." && n != ".." && n == s).then_some(n)
}

/// Files' SHA-256s, each worked out once (they're read while planning and again while copying or patching)
#[derive(Default)]
struct Hashes(HashMap<PathBuf, Option<String>>);

impl Hashes {
    fn of(&mut self, path: &Path) -> Option<String> {
        self.0
            .entry(path.to_path_buf())
            .or_insert_with(|| std::fs::read(path).ok().map(|b| sha256_hex(&b)))
            .clone()
    }

    /// Its SHA-256, only read when it's the size given (0: any size): most files can be ruled out without reading them
    fn of_sized(&mut self, path: &Path, size: u64) -> Option<String> {
        if size != 0 && std::fs::metadata(path).map_or(true, |m| m.len() != size) {
            return None;
        }
        self.of(path)
    }

    fn forget(&mut self, path: &Path) {
        self.0.remove(path);
    }
}

/// Makes a patch: `new` compressed with `old` as its reference (`level` 1–22; 19 is small and still quick to apply).
/// Used when a release is built (src/bin/pts-patch.rs).
pub fn make_patch(old: &[u8], new: &[u8], level: i32) -> std::io::Result<Vec<u8>> {
    use std::io::Write;
    let mut e = zstd::stream::write::Encoder::with_ref_prefix(Vec::with_capacity(new.len() / 4), level, old)?;
    // a window over both files, so any part of the old one can be used anywhere in the new one
    e.window_log(window_log(old.len() + new.len()))?;
    e.long_distance_matching(true)?;
    e.include_checksum(true)?;
    e.set_pledged_src_size(Some(new.len() as u64))?;
    e.write_all(new)?;
    e.finish()
}

/// The window a patch needs: the smallest power of two covering `len` (at least 1 MB; zstd allows up to 2 GB)
fn window_log(len: usize) -> u32 {
    (usize::BITS - len.max(1).saturating_sub(1).leading_zeros()).clamp(20, 31)
}

/// Makes a file from a patch and the older file it was made from: `None` when it doesn't come out the size it should
pub fn apply_patch(old: &[u8], patch: &[u8], size: u64) -> Option<Vec<u8>> {
    let mut d = zstd::stream::read::Decoder::with_ref_prefix(std::io::BufReader::new(patch), old).ok()?;
    d.window_log_max(31).ok()?;
    let mut out = Vec::with_capacity(size.min(1 << 31) as usize);
    // (read no further than the size: a broken patch can't fill the memory)
    d.take(size + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 == size).then_some(out)
}

/// How a download's going: bytes downloaded of the bytes it needs, and the file it's on
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub file: String,
}

/// How each file comes to be in the new version's folder
#[derive(Debug, Clone, PartialEq)]
enum Step {
    /// Already there (a download that was stopped part-way: the files it finished stay)
    Have,
    /// The same file is here already (the running version's, the installed one's): copied
    Copy(PathBuf),
    /// Made from a patch and the older file here
    Patch { patch: Patch, old: PathBuf },
    /// Downloaded whole
    Fetch,
}

/// Where the files a new version might share (or be patched from) are: the folders given (the running app's, the
/// installed one), then every other downloaded version
fn sources(here: &[PathBuf], updates: &Path, target: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = here.to_vec();
    if let Ok(entries) = std::fs::read_dir(updates) {
        let mut more: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && p != target && !out.contains(p))
            .collect();
        more.sort();
        // the version the launcher starts now first: the one most likely to have the files (or to patch from)
        if let Some(cur) = crate::read_current(updates).and_then(|c| Path::new(&c.folder).file_name().map(|f| updates.join(f))) {
            more.sort_by_key(|p| *p != cur);
        }
        out.extend(more);
    }
    out
}

/// What to do for each file, so the bytes to download are known before any are
fn plan(m: &Manifest, target: &Path, sources: &[PathBuf], hashes: &mut Hashes) -> Result<Vec<(String, Step)>, String> {
    let mut out = Vec::new();
    for f in &m.files {
        let name = plain_name(&f.name).ok_or_else(|| format!("a file name that isn't usable ({})", f.name))?;
        let want = f.sha256.to_ascii_lowercase();
        let step = if hashes.of_sized(&target.join(&name), f.size).as_deref() == Some(want.as_str()) {
            Step::Have
        } else if let Some(src) = sources
            .iter()
            .map(|d| d.join(&name))
            .find(|p| hashes.of_sized(p, f.size).as_deref() == Some(want.as_str()))
        {
            Step::Copy(src)
        } else {
            let usable = |p: &Patch| plain_name(&p.name).is_some() && p.size < f.size;
            f.patches
                .iter()
                .filter(|p| usable(p))
                .find_map(|p| {
                    let from = p.from.to_ascii_lowercase();
                    let old = sources
                        .iter()
                        .map(|d| d.join(&name))
                        .find(|o| hashes.of_sized(o, p.from_size).as_deref() == Some(from.as_str()))?;
                    Some(Step::Patch { patch: p.clone(), old })
                })
                .unwrap_or(Step::Fetch)
        };
        out.push((name, step));
    }
    Ok(out)
}

/// The bytes a plan downloads
fn bytes_to_get(m: &Manifest, steps: &[(String, Step)]) -> u64 {
    m.files
        .iter()
        .zip(steps)
        .map(|(f, (_, s))| match s {
            Step::Patch { patch, .. } => patch.size,
            Step::Fetch => f.size,
            _ => 0,
        })
        .sum()
}

/// Keeps the progress callback told while downloading
struct Reporter<'a> {
    progress: Progress,
    tell: &'a mut (dyn FnMut(&Progress) -> bool + Send),
    stopped: bool,
}

impl Reporter<'_> {
    fn on(&mut self, file: &str) -> bool {
        self.progress.file = file.to_string();
        self.send()
    }

    fn add(&mut self, n: u64) -> bool {
        self.progress.done = (self.progress.done + n).min(self.progress.total);
        self.send()
    }

    fn send(&mut self) -> bool {
        if !self.stopped && !(self.tell)(&self.progress) {
            self.stopped = true;
        }
        !self.stopped
    }
}

/// Downloads one of a release's files, checked against its size and SHA-256
async fn fetch(http: &Http, tag: &str, name: &str, size: u64, sha256: &str, r: &mut Reporter<'_>) -> Result<Vec<u8>, String> {
    let address = format!("{}/{tag}/{name}", base());
    let (status, bytes) = http
        .download(url(&address)?, FILE_AT_MOST, |piece| r.add(piece.len() as u64))
        .await
        .map_err(|e| format!("couldn't download {name} ({e})"))?;
    if r.stopped {
        return Err(STOPPED.into());
    }
    if !status.is_success() {
        return Err(format!("{name} wasn't there (the update server answered {})", status.as_u16()));
    }
    if bytes.len() as u64 != size {
        return Err(format!("{name} didn't download whole"));
    }
    if sha256_hex(&bytes) != sha256.to_ascii_lowercase() {
        return Err(format!("{name} doesn't match its checksum"));
    }
    Ok(bytes)
}

/// Saves a file whole or not at all
fn save(dest: &Path, bytes: &[u8], name: &str) -> Result<(), String> {
    let part = dest.with_extension("part");
    std::fs::write(&part, bytes).map_err(|e| format!("couldn't save {name} ({e})"))?;
    let _ = std::fs::remove_file(dest);
    std::fs::rename(&part, dest).map_err(|e| format!("couldn't save {name} ({e})"))
}

/// Where a download comes from and goes, besides the release
pub struct Place {
    /// Folders whose files a new version might share or be patched from: the running app's, the installed one
    pub here: Vec<PathBuf>,
    /// The installed version (kept in `current.json`)
    pub installed: String,
    /// Other downloaded versions are deleted afterwards, except this one (the one running), when there is one. The
    /// launcher passes none: an app already open may be running from one of them.
    pub tidy_keeping: Option<Option<PathBuf>>,
}

/// Downloads a version found into `versions\<version>\` and points `current.json` at it (the launcher starts it next);
/// or, when it needs a newer launcher, downloads its installer. `tell` hears how it's going, and stops it by answering
/// `false` (it then fails with [`STOPPED`]; the files done so far are kept, so the next try carries on from there).
pub async fn download(
    http: &Http,
    found: &Found,
    place: &Place,
    tell: &mut (dyn FnMut(&Progress) -> bool + Send),
) -> Result<Ready, String> {
    let m = &found.manifest;
    let dir = updates_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("couldn't make the updates folder ({e})"))?;
    let version = m.version.clone();
    let folder = plain_name(&version.replace(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'), "_"))
        .ok_or("the release's version isn't usable")?;
    let mut hashes = Hashes::default();

    // a new launcher: only the installer brings one
    if m.launcher > LAUNCHER_LEVEL {
        let setup = m
            .setup
            .as_ref()
            .ok_or("it needs a full install, but its release has no installer")?;
        let name = plain_name(&setup.name).ok_or("its installer's name isn't usable")?;
        let dest = dir.join(&name);
        if hashes.of(&dest).as_deref() != Some(setup.sha256.to_ascii_lowercase().as_str()) {
            let mut r = Reporter {
                progress: Progress {
                    done: 0,
                    total: setup.size,
                    file: name.clone(),
                },
                tell,
                stopped: false,
            };
            r.send();
            let bytes = fetch(http, &found.tag, &name, setup.size, &setup.sha256, &mut r).await?;
            save(&dest, &bytes, &name)?;
        }
        return Ok(Ready {
            version,
            installer: Some(dest),
            notes: m.notes.clone(),
        });
    }

    let target = dir.join(&folder);
    std::fs::create_dir_all(&target).map_err(|e| format!("couldn't make the version's folder ({e})"))?;
    let sources = sources(&place.here, &dir, &target);
    let steps = plan(m, &target, &sources, &mut hashes)?;
    let mut r = Reporter {
        progress: Progress {
            done: 0,
            total: bytes_to_get(m, &steps),
            file: String::new(),
        },
        tell,
        stopped: false,
    };
    if !r.send() {
        return Err(STOPPED.into());
    }

    for (f, (name, step)) in m.files.iter().zip(steps) {
        let want = f.sha256.to_ascii_lowercase();
        let dest = target.join(&name);
        match step {
            Step::Have => {}
            Step::Copy(src) => {
                let copied = std::fs::copy(&src, &dest).is_ok() && {
                    hashes.forget(&dest);
                    hashes.of(&dest).as_deref() == Some(want.as_str())
                };
                if !copied {
                    // (changed since: downloaded instead)
                    r.progress.total += f.size;
                    if !r.on(&name) {
                        return Err(STOPPED.into());
                    }
                    let bytes = fetch(http, &found.tag, &name, f.size, &want, &mut r).await?;
                    save(&dest, &bytes, &name)?;
                }
            }
            Step::Patch { patch, old } => {
                if !r.on(&name) {
                    return Err(STOPPED.into());
                }
                let before = r.progress.done;
                let made = match fetch(http, &found.tag, &patch.name, patch.size, &patch.sha256, &mut r).await {
                    Ok(p) => std::fs::read(&old)
                        .ok()
                        .and_then(|o| apply_patch(&o, &p, f.size))
                        .filter(|b| sha256_hex(b) == want),
                    Err(e) if e == STOPPED => return Err(e),
                    Err(_) => None,
                };
                match made {
                    Some(bytes) => save(&dest, &bytes, &name)?,
                    // the patch didn't work out: the whole file, then (counted from where the patch started)
                    None => {
                        r.progress.done = before;
                        r.progress.total += f.size.saturating_sub(patch.size);
                        let bytes = fetch(http, &found.tag, &name, f.size, &want, &mut r).await?;
                        save(&dest, &bytes, &name)?;
                    }
                }
            }
            Step::Fetch => {
                if !r.on(&name) {
                    return Err(STOPPED.into());
                }
                let bytes = fetch(http, &found.tag, &name, f.size, &want, &mut r).await?;
                save(&dest, &bytes, &name)?;
            }
        }
    }
    if !target.join(crate::APP_EXE).is_file() {
        return Err("the release doesn't have the app in it".into());
    }
    write_current(
        &dir,
        &Current {
            version: version.clone(),
            folder: folder.clone(),
            launcher: m.launcher,
            tries: 0,
            bad: false,
            error: None,
            downgrade: found.downgrade,
            installed: Some(place.installed.clone()),
        },
    );
    mark_checked();
    // tidy up: the new version and the one running stay; older downloads go (not while they're running)
    if let Some(running) = &place.tidy_keeping {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                let keep = p == target
                    || Some(&p) == running.as_ref()
                    || ["current.json", "checked", "launcher.log"].iter().any(|n| e.file_name() == *n);
                if !keep {
                    let _ = if p.is_dir() {
                        std::fs::remove_dir_all(&p)
                    } else {
                        std::fs::remove_file(&p)
                    };
                }
            }
        }
    }
    Ok(Ready {
        version,
        installer: None,
        notes: m.notes.clone(),
    })
}

/// "About 20 seconds left" for a download that's done `done` of `total` bytes in `secs` seconds (none until there's
/// enough to go on)
pub fn time_left(done: u64, total: u64, secs: f64) -> Option<String> {
    if done == 0 || secs < 0.4 || total <= done {
        return (total > 0 && total <= done).then(|| "Almost done".to_string());
    }
    let left = (total - done) as f64 / (done as f64 / secs);
    Some(if left < 5.0 {
        "A few seconds left".into()
    } else if left < 55.0 {
        format!("About {} seconds left", ((left / 5.0).round() * 5.0) as u64)
    } else if left < 90.0 {
        "About a minute left".into()
    } else {
        format!("About {} minutes left", (left / 60.0).round() as u64)
    })
}

/// "12.3 of 41.0 MB"
pub fn amount(done: u64, total: u64) -> String {
    let mb = |b: u64| b as f64 / 1_048_576.0;
    if total < 1_048_576 {
        format!("{} of {} KB", done.div_ceil(1024), total.div_ceil(1024))
    } else {
        format!("{:.1} of {:.1} MB", mb(done), mb(total))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_make_the_new_file() {
        // an "old program", and a new one with a few parts changed and moved
        let old: Vec<u8> = (0..3_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        let mut new = old.clone();
        new[100_000..100_400].fill(7);
        new.splice(1_500_000..1_500_000, std::iter::repeat_n(9u8, 50_000));
        new.truncate(2_900_000);
        let patch = make_patch(&old, &new, 19).unwrap();
        assert!(patch.len() < new.len() / 20, "patch is {} bytes", patch.len());
        assert_eq!(apply_patch(&old, &patch, new.len() as u64).as_deref(), Some(new.as_slice()));
        // the wrong older file, or the wrong size: no file
        let mut other = old.clone();
        other[10] ^= 1;
        assert_ne!(apply_patch(&other, &patch, new.len() as u64).as_deref(), Some(new.as_slice()));
        assert_eq!(apply_patch(&old, &patch, new.len() as u64 - 1), None);
        assert_eq!(apply_patch(&old, b"not a patch", 10), None);
    }

    #[test]
    fn windows() {
        assert_eq!(window_log(10), 20);
        assert_eq!(window_log(1 << 20), 20);
        assert_eq!(window_log((1 << 20) + 1), 21);
        assert_eq!(window_log(120_000_000), 27);
        assert_eq!(window_log(usize::MAX), 31);
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pts-update-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn plans_copies_patches_and_downloads() {
        let root = temp("plan");
        let (installed, other, target) = (root.join("installed"), root.join("0.5.0"), root.join("0.6.0"));
        for d in [&installed, &other, &target] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(installed.join("same.dll"), b"same").unwrap();
        std::fs::write(installed.join("app.exe"), b"app 0.4").unwrap();
        std::fs::write(other.join("app.exe"), b"app 0.5").unwrap();
        std::fs::write(target.join("done.exe"), b"done").unwrap();
        let file = |name: &str, body: &[u8], patches: Vec<Patch>| FileInfo {
            name: name.into(),
            size: body.len() as u64,
            sha256: sha256_hex(body),
            patches,
        };
        let patch = |from: &[u8], name: &str| Patch {
            from: sha256_hex(from),
            from_size: from.len() as u64,
            name: name.into(),
            size: 2,
            sha256: String::new(),
        };
        let m = Manifest {
            files: vec![
                file("done.exe", b"done", vec![]),
                file("same.dll", b"same", vec![]),
                // a patch from a version that isn't here, then one from one that is
                file("app.exe", b"app 0.6", vec![patch(b"app 0.3", "a3"), patch(b"app 0.5", "a5")]),
                file("new.exe", b"new", vec![patch(b"nothing", "n")]),
            ],
            ..Default::default()
        };
        let sources = sources(std::slice::from_ref(&installed), &root, &target);
        assert_eq!(sources, vec![installed.clone(), other.clone()]);
        let steps = plan(&m, &target, &sources, &mut Hashes::default()).unwrap();
        assert_eq!(steps[0].1, Step::Have);
        assert_eq!(steps[1].1, Step::Copy(installed.join("same.dll")));
        assert_eq!(
            steps[2].1,
            Step::Patch {
                patch: m.files[2].patches[1].clone(),
                old: other.join("app.exe")
            }
        );
        assert_eq!(steps[3].1, Step::Fetch);
        assert_eq!(bytes_to_get(&m, &steps), 2 + 3);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn times_left() {
        assert_eq!(time_left(0, 100, 1.0), None);
        assert_eq!(time_left(50, 100, 0.2), None);
        assert_eq!(time_left(50, 100, 1.0).as_deref(), Some("A few seconds left"));
        assert_eq!(time_left(10, 100, 2.0).as_deref(), Some("About 20 seconds left"));
        assert_eq!(time_left(10, 100, 7.0).as_deref(), Some("About a minute left"));
        assert_eq!(time_left(10, 100, 20.0).as_deref(), Some("About 3 minutes left"));
        assert_eq!(time_left(100, 100, 3.0).as_deref(), Some("Almost done"));
        assert_eq!(amount(5 * 1_048_576 / 2, 41 * 1_048_576), "2.5 of 41.0 MB");
        assert_eq!(amount(512, 4096), "1 of 4 KB");
    }

    #[test]
    fn channels_saved() {
        let p = |beta: Option<bool>, channel: Option<&str>| Prefs {
            beta,
            channel: channel.map(str::to_string),
        };
        // from before channels: Beta updates on is the newest beta of any
        assert_eq!(channel_from(&p(Some(true), None), "0.5.0"), ANY_BETA);
        assert_eq!(channel_from(&p(Some(false), None), "0.5.0-beta.3"), STABLE);
        // nothing saved: a beta keeps getting betas
        assert_eq!(channel_from(&p(None, None), "0.5.0-beta.3"), ANY_BETA);
        assert_eq!(channel_from(&p(None, None), "0.5.0"), STABLE);
        // a channel picked
        assert_eq!(channel_from(&p(Some(true), Some("rust-rewrite")), "0.5.0"), "rust-rewrite");
        assert_eq!(channel_from(&p(Some(false), Some("")), "0.5.0-beta.3"), STABLE);
        // nothing that could leave the address
        assert_eq!(channel_from(&p(Some(true), Some("../latest")), "0.5.0"), STABLE);
        assert_eq!(channel_id("rust-rewrite"), Some("rust-rewrite"));
        assert_eq!(channel_id("Rust_Rewrite"), None);
        assert_eq!(channel_id(""), None);
    }

    #[test]
    fn manifests_without_patches_still_read() {
        let m: Manifest =
            serde_json::from_str(r#"{"version":"0.5.0","launcher":1,"files":[{"name":"a.exe","size":3,"sha256":"ab"}]}"#).unwrap();
        assert!(m.files[0].patches.is_empty());
        assert!(!serde_json::to_string(&m).unwrap().contains("patches"));
    }

    #[test]
    fn beta_channel() {
        let m = |v: &str| Manifest {
            version: v.into(),
            ..Default::default()
        };
        let v = |x: Option<Manifest>| x.map(|m| m.version);
        // the newer of the two, if it's newer than what's running
        assert_eq!(
            v(beta_pick(Some(m("0.5.0")), Some(m("0.5.1-beta.3")), "0.5.0")).as_deref(),
            Some("0.5.1-beta.3")
        );
        assert_eq!(
            v(beta_pick(Some(m("0.5.1")), Some(m("0.5.1-beta.3")), "0.5.0")).as_deref(),
            Some("0.5.1")
        );
        assert_eq!(v(beta_pick(Some(m("0.5.0")), None, "0.4.9")).as_deref(), Some("0.5.0"));
        assert_eq!(v(beta_pick(Some(m("0.5.0")), Some(m("0.5.1-beta.3")), "0.5.1-beta.3")), None);
        assert_eq!(v(beta_pick(None, None, "0.5.0")), None);
        assert_eq!(tag_of("0.5.1-beta.3"), "v0.5.1-beta.3");
    }

    #[test]
    fn regular_versions() {
        assert_eq!(take_regular("0.5.1", "0.5.0"), Some(false));
        assert_eq!(take_regular("0.5.0", "0.5.0"), None);
        assert_eq!(take_regular("0.4.9", "0.5.0"), None);
        // leaving beta: back to the newest regular version, though it's older
        assert_eq!(take_regular("0.5.0", "0.5.1-beta.4"), Some(true));
        assert_eq!(take_regular("0.5.1", "0.5.1-beta.4"), Some(false));
        // a beta replaced by a newer regular version (even with a newer beta out): that one, Beta updates off
        assert!(beta_replaced("0.5.1", "0.5.0-beta.50"));
        assert!(beta_replaced("0.5.0", "0.5.0-beta.50"));
        assert!(!beta_replaced("0.4.9", "0.5.0-beta.50"));
        assert!(!beta_replaced("0.5.1", "0.5.0"));
    }

    #[test]
    fn reads_a_manifest() {
        let m: Manifest = serde_json::from_str(
            r#"{"version":"0.5.0-beta.3","launcher":1,"files":[{"name":"pts-workbench-app.exe","size":3,"sha256":"ab"}],
                "setup":{"name":"PTS-Workbench-Setup-0.5.0-beta.3.exe","size":9,"sha256":"cd"},"extra":true}"#,
        )
        .unwrap();
        assert_eq!(m.files[0].name, "pts-workbench-app.exe");
        assert_eq!(m.setup.unwrap().size, 9);
    }
}