//! Linux-only Native diagnostics publication. No tracing subscriber,
//! environment reads, settings writes, UI, or folder opener.
//! Publication requires affirmative opt-in read from the pinned default profile.
use super::{
    fd_path, owned_profile_dir, private_regular, read_regular, verified_path, ConsentEntry,
    LockFailure, ProfileAnchor, SavedConsent, DIR_FLAGS, MODE_FILE,
};
use datazen_ui_api::types::LogLevel;
use rustix::{
    fs::{fchmod, linkat, mkdirat, openat, AtFlags, Mode, OFlags, CWD},
    io::Errno,
};
use std::{fs::File, io::Write, os::unix::fs::MetadataExt, path::Path};

const LEAF: &str = "diagnostics-v1";
const SLOTS: usize = 16;
const MAX_BYTES: usize = 4096;
const MAX_SETTINGS_BYTES: usize = 64 * 1024;
const SETTINGS: &str = "settings.json";
const MODE_DIR: Mode = Mode::RUSR.union(Mode::WUSR).union(Mode::XUSR);

/// Fixed lifecycle facts only. No arbitrary messages, extra members or paths.
pub enum StartupEvent {
    OpeningProfile,
    TrayInitialized,
    GuiStarting,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Publication {
    NotEnabled,
    Filtered,
    UnverifiedProfile,
    ConsentBusy,
    Published,
    PublishedDurabilityUnknown,
    StorageFull,
    Unavailable,
}

fn wire(event: &StartupEvent) -> (&'static [u8], LogLevel) {
    match event {
        StartupEvent::OpeningProfile => (
            b"{\"v\":1,\"event\":\"opening_profile\"}\n",
            LogLevel::Debug,
        ),
        StartupEvent::TrayInitialized => (
            b"{\"v\":1,\"event\":\"tray_initialized\"}\n",
            LogLevel::Trace,
        ),
        StartupEvent::GuiStarting => (b"{\"v\":1,\"event\":\"gui_starting\"}\n", LogLevel::Info),
    }
}

fn severity(level: LogLevel) -> u8 {
    match level {
        LogLevel::Trace => 0,
        LogLevel::Debug => 1,
        LogLevel::Info => 2,
        LogLevel::Warn => 3,
        LogLevel::Error => 4,
    }
}

fn private_dir(file: &File) -> bool {
    file.metadata().ok().is_some_and(|m| {
        m.is_dir() && m.uid() == rustix::process::geteuid().as_raw() && m.mode() & 0o7777 == 0o700
    })
}

// Ordinary settings can tune the allowlist filter, but cannot opt in.
// Read a bounded physical regular snapshot; no-follow and NOATIME.
fn configured_level(root: &File) -> LogLevel {
    let value = (|| -> Option<serde_json::Value> {
        let fd = super::open_entry(root, SETTINGS).ok()??;
        let (_, bytes) = read_regular(&fd, MAX_SETTINGS_BYTES, |m| {
            m.is_file()
                && m.uid() == rustix::process::geteuid().as_raw()
                && m.nlink() == 1
                && m.mode() & 0o7022 == 0
        })?;
        serde_json::from_slice(&bytes).ok()
    })();
    value
        .as_ref()
        .and_then(|v| v.get("logLevel"))
        .and_then(|v| v.as_str())
        .and_then(LogLevel::from_wire)
        .unwrap_or(LogLevel::Info)
}

fn slot(dir: &File, name: &str) -> Result<bool, ()> {
    match openat(
        dir,
        name,
        OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Err(Errno::NOENT) => Ok(false),
        Ok(fd) => {
            let file = File::from(fd);
            if !private_regular(&file) || file.metadata().map_err(|_| ())?.len() > MAX_BYTES as u64
            {
                return Err(());
            }
            Ok(true)
        }
        Err(_) => Err(()),
    }
}

fn owned_location(root: &File, root_path: &Path, dir: &File, dir_path: &Path) -> bool {
    owned_profile_dir(root)
        && private_dir(dir)
        && verified_path(root, root_path)
        && verified_path(dir, dir_path)
}

#[cfg(test)]
fn write_at(
    root: &File,
    root_path: &Path,
    consent: &SavedConsent,
    bytes: &[u8],
) -> Result<Publication, ()> {
    write_at_checked(root, root_path, consent, bytes, || true)
}

fn write_at_checked(
    root: &File,
    root_path: &Path,
    consent: &SavedConsent,
    bytes: &[u8],
    still_accepted: impl Fn() -> bool,
) -> Result<Publication, ()> {
    if bytes.is_empty()
        || bytes.len() > MAX_BYTES
        || !owned_profile_dir(root)
        || !verified_path(root, root_path)
    {
        return Err(());
    }
    if !still_accepted() {
        return Ok(Publication::UnverifiedProfile);
    }
    if !consent.is_current(root) {
        return Ok(Publication::NotEnabled);
    }
    match mkdirat(root, LEAF, MODE_DIR) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(_) => return Err(()),
    }
    let dir_path = root_path.join(LEAF);
    let dir = File::from(openat(root, LEAF, DIR_FLAGS, Mode::empty()).map_err(|_| ())?);
    if !owned_location(root, root_path, &dir, &dir_path) {
        return Err(());
    }

    // Inspect just the reserved namespace: no listing, deletion or overwrite.
    let mut empty = [false; SLOTS];
    for (index, vacant) in empty.iter_mut().enumerate() {
        *vacant = !slot(&dir, &format!("startup-{index:02}.jsonl"))?;
    }
    if !empty.iter().any(|empty| *empty) {
        return Ok(Publication::StorageFull);
    }
    // O_TMPFILE is required. A filesystem lacking it refuses the write; no
    // named temporary fallback or broad permissions. Publication is anchored
    // to the same verified directory, not to a newly resolved pathname.
    let mut staged = File::from(
        openat(
            &dir,
            ".",
            OFlags::WRONLY | OFlags::TMPFILE | OFlags::CLOEXEC,
            MODE_FILE,
        )
        .map_err(|_| ())?,
    );
    fchmod(&staged, MODE_FILE).map_err(|_| ())?;
    staged
        .write_all(bytes)
        .and_then(|_| staged.sync_all())
        .map_err(|_| ())?;
    for (index, vacant) in empty.into_iter().enumerate() {
        if !vacant {
            continue;
        }
        if !owned_location(root, root_path, &dir, &dir_path) {
            return Err(());
        }
        if !still_accepted() {
            return Ok(Publication::UnverifiedProfile);
        }
        if !consent.is_current(root) {
            return Ok(Publication::NotEnabled);
        }
        let name = format!("startup-{index:02}.jsonl");
        match linkat(
            CWD,
            fd_path(&staged),
            &dir,
            name.as_str(),
            AtFlags::SYMLINK_FOLLOW,
        ) {
            Ok(()) => {
                return Ok(if dir.sync_all().is_ok() && root.sync_all().is_ok() {
                    Publication::Published
                } else {
                    Publication::PublishedDurabilityUnknown
                });
            }
            Err(Errno::EXIST) if slot(&dir, &name)? => continue,
            _ => return Err(()),
        }
    }
    Ok(Publication::StorageFull)
}

impl ProfileAnchor {
    /// Call only after the ordinary GUI has successfully opened its repository.
    /// At most three fixed events per launch; no writable handle is returned.
    pub fn publish_after_open(self, events: [Option<StartupEvent>; 3]) -> Publication {
        self.publish_with_level(None, events)
    }

    fn publish_with_level(
        self,
        fixture_level: Option<LogLevel>,
        events: [Option<StartupEvent>; 3],
    ) -> Publication {
        let _lock = match self.lock(false) {
            Ok(lock) => lock,
            Err(LockFailure::Busy) => return Publication::ConsentBusy,
            Err(LockFailure::Unavailable) => return Publication::UnverifiedProfile,
        };
        let Ok(ConsentEntry::Present(consent)) = ConsentEntry::read(&self.root) else {
            return Publication::NotEnabled;
        };
        if !consent.enabled {
            return Publication::NotEnabled;
        }
        let bytes = event_bytes(
            fixture_level.unwrap_or_else(|| configured_level(&self.root)),
            events,
        );
        if bytes.is_empty() {
            return Publication::Filtered;
        }
        write_at_checked(&self.root, &self.path, &consent, &bytes, || {
            self.is_current()
        })
        .unwrap_or(Publication::Unavailable)
    }
}

#[cfg(test)]
pub(crate) fn publish(
    profile: super::DefaultProfile<'_>,
    level: LogLevel,
    events: [Option<StartupEvent>; 3],
) -> Publication {
    let Some(anchor) = ProfileAnchor::capture(profile) else {
        return Publication::Unavailable;
    };
    anchor.publish_with_level(Some(level), events)
}

fn event_bytes(level: LogLevel, events: [Option<StartupEvent>; 3]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for event in events.iter().flatten() {
        let (line, event_level) = wire(event);
        if severity(event_level) >= severity(level) {
            bytes.extend_from_slice(line);
        }
    }
    bytes
}

#[cfg(test)]
#[path = "startup_diagnostics_disk/tests.rs"]
mod tests;
