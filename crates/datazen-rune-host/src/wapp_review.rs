//! Review a package into a private, validated snapshot. Confirmation installs
//! that snapshot, so a picked path cannot change behind the review dialog.

use datazen_ui_api::{ReviewedWapp, WappReviewDelivery};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

pub(crate) struct PreparedWapp {
    pub(crate) _scratch: tempfile::TempDir,
    pub(crate) package_dir: PathBuf,
}

impl PreparedWapp {
    pub(crate) fn package_dir(&self) -> &Path {
        &self.package_dir
    }
}

#[derive(Default)]
pub(crate) struct ReviewWorker {
    pending: Option<(u64, Receiver<Option<(PreparedWapp, ReviewedWapp)>>)>,
    cancelled: HashSet<u64>,
    prepared: HashMap<String, PreparedWapp>,
}

impl ReviewWorker {
    pub fn begin(&mut self, epoch: u64, path: PathBuf) -> bool {
        if !cfg!(unix) || self.pending.is_some() || self.prepared.len() >= 8 {
            return false;
        }
        self.cancelled.remove(&epoch);
        let (tx, rx) = mpsc::sync_channel(1);
        if std::thread::Builder::new()
            .name("workspace-app-package-review".into())
            .spawn(move || {
                let _ = tx.send(review(&path));
            })
            .is_err()
        {
            return false;
        }
        self.pending = Some((epoch, rx));
        true
    }

    pub fn cancel(&mut self, epoch: u64) {
        if self
            .pending
            .as_ref()
            .is_some_and(|(current, _)| *current == epoch)
        {
            self.cancelled.insert(epoch);
        }
    }

    pub fn discard(&mut self, token: &str) {
        self.prepared.remove(token);
    }

    pub fn take(&mut self, token: &str) -> Option<PreparedWapp> {
        self.prepared.remove(token)
    }

    pub fn poll(&mut self) -> Option<WappReviewDelivery> {
        let (epoch, rx) = self.pending.as_ref()?;
        let prepared = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => return None,
        };
        let epoch = *epoch;
        self.pending = None;
        if self.cancelled.remove(&epoch) {
            return Some(WappReviewDelivery {
                epoch,
                preview: None,
            });
        }
        let preview = prepared.map(|(prepared, mut preview)| {
            let token = uuid::Uuid::new_v4().to_string();
            preview.pick_token = token.clone();
            self.prepared.insert(token, prepared);
            preview
        });
        Some(WappReviewDelivery { epoch, preview })
    }
}

#[cfg(not(unix))]
fn review(_: &Path) -> Option<(PreparedWapp, ReviewedWapp)> {
    None
}

#[cfg(unix)]
fn review(path: &Path) -> Option<(PreparedWapp, ReviewedWapp)> {
    use datazen::workspace_apps::install::{install_from_dir, install_from_zip};
    use std::fs;
    const ZIP_LIMIT: u64 = 8 << 20;

    if !path.is_absolute() {
        return None;
    }
    let label = path.file_name()?.to_str()?.to_owned();
    if !safe_text(&label) {
        return None;
    }

    let scratch = tempfile::Builder::new()
        .prefix("datazen-wapp-review-")
        .tempdir()
        .ok()?;
    let staged_root = scratch.path().join("wapps");
    let is_zip = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"));
    let manifest = if is_zip {
        let snapshot = read_zip_snapshot(path, ZIP_LIMIT)?;
        let archive = scratch.path().join("picked.zip");
        fs::write(&archive, snapshot).ok()?;
        install_from_zip(&archive, &staged_root).ok()?
    } else {
        let source_meta = fs::symlink_metadata(path).ok()?;
        if !source_meta.is_dir() || source_meta.file_type().is_symlink() {
            return None;
        }
        install_from_dir(path, &staged_root).ok()?
    };

    let safe = |value: &str| safe_text(value);
    if ![
        Some(manifest.name.as_str()),
        Some(manifest.version.as_str()),
        manifest.author.as_deref(),
        manifest.description.as_deref(),
    ]
    .into_iter()
    .flatten()
    .all(safe)
        || manifest.permissions.len() > 32
    {
        return None;
    }
    let preview = ReviewedWapp {
        pick_token: String::new(),
        label,
        name: manifest.name,
        version: manifest.version,
        author: manifest.author,
        description: manifest.description,
        permissions: manifest
            .permissions
            .iter()
            .map(ToString::to_string)
            .collect(),
    };
    let package_dir = staged_root.join(manifest.id);
    Some((
        PreparedWapp {
            _scratch: scratch,
            package_dir,
        },
        preview,
    ))
}

#[cfg(unix)]
fn read_zip_snapshot(path: &Path, limit: u64) -> Option<Vec<u8>> {
    use rustix::fs::{open, openat, Mode, OFlags};
    use std::{fs::File, io::Read, os::unix::fs::MetadataExt, path::Component};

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
    let fd = openat(
        &at,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let file = File::from(fd);
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.nlink() != 1 || meta.len() > limit {
        return None;
    }
    let mut snapshot = Vec::with_capacity(meta.len() as usize);
    (&file).take(limit + 1).read_to_end(&mut snapshot).ok()?;
    let end = file.metadata().ok()?;
    if snapshot.len() as u64 != meta.len()
        || end.len() != meta.len()
        || end.nlink() != 1
        || (end.mtime(), end.mtime_nsec(), end.ctime(), end.ctime_nsec())
            != (
                meta.mtime(),
                meta.mtime_nsec(),
                meta.ctime(),
                meta.ctime_nsec(),
            )
    {
        return None;
    }
    Some(snapshot)
}

fn safe_text(value: &str) -> bool {
    value.len() <= 4096
        && !value.chars().any(|character| {
            character.is_control()
                || matches!(
                    character,
                    '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
                )
        })
}
