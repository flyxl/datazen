//! Preview only. The worker never receives the profile or a registry handle.
use datazen_ui_api::{ReviewedWapp, WappReviewDelivery};
use std::{path::{Path, PathBuf}, sync::mpsc::{self, Receiver, TryRecvError}};

#[derive(Default)]
pub(crate) struct ReviewWorker(Option<(u64, Receiver<Option<ReviewedWapp>>)>);

impl ReviewWorker {
    pub fn begin(&mut self, epoch: u64, path: PathBuf) -> bool {
        if !cfg!(unix) || self.0.is_some() { return false; }
        let (tx, rx) = mpsc::sync_channel(1);
        if std::thread::Builder::new().name("extension-zip-review".into()).spawn(move || {
            let _ = tx.send(review(&path));
        }).is_err() { return false; }
        self.0 = Some((epoch, rx));
        true
    }

    pub fn poll(&mut self) -> Option<WappReviewDelivery> {
        let (epoch, rx) = self.0.as_ref()?;
        let preview = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => return None,
        };
        let epoch = *epoch;
        self.0 = None;
        Some(WappReviewDelivery { epoch, preview })
    }
}

#[cfg(not(unix))]
fn review(_: &Path) -> Option<ReviewedWapp> { None }

#[cfg(unix)]
fn review(path: &Path) -> Option<ReviewedWapp> {
    use rustix::fs::{open, openat, Mode, OFlags};
    use std::{fs::File, io::Read, os::unix::fs::MetadataExt, path::Component};
    const LIMIT: u64 = 8 << 20;
    if !path.is_absolute() || !path.extension()?.to_str()?.eq_ignore_ascii_case("zip") { return None; }
    let dirs = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let mut at = open("/", dirs, Mode::empty()).ok()?;
    for part in path.parent()?.components() {
        match part {
            Component::RootDir => (),
            Component::Normal(name) => at = openat(&at, name, dirs, Mode::empty()).ok()?,
            _ => return None,
        }
    }
    let name = path.file_name()?;
    let label = name.to_str()?;
    let fd = openat(&at, name, OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty()).ok()?;
    let file = File::from(fd);
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.nlink() != 1 || meta.len() > LIMIT { return None; }
    let mut snapshot = Vec::with_capacity(meta.len() as usize);
    (&file).take(LIMIT + 1).read_to_end(&mut snapshot).ok()?;
    let end = file.metadata().ok()?;
    if snapshot.len() as u64 != meta.len()
        || end.len() != meta.len()
        || end.nlink() != 1
        || (end.mtime(), end.mtime_nsec(), end.ctime(), end.ctime_nsec())
            != (meta.mtime(), meta.mtime_nsec(), meta.ctime(), meta.ctime_nsec())
    {
        return None;
    }
    let m = datazen::workspace_apps::install::inspect_wapp_zip_snapshot(&snapshot).ok()?;
    let safe = |s: &str| s.len() <= 4096 && !s.chars().any(|c| c.is_control() || matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'));
    if ![Some(label), Some(&m.name), Some(&m.version), m.author.as_deref(), m.description.as_deref()].into_iter().flatten().all(safe) || m.permissions.len() > 32 { return None; }
    Some(ReviewedWapp { label: label.into(), name: m.name, version: m.version, author: m.author, description: m.description, permissions: m.permissions.iter().map(ToString::to_string).collect() })
}
