//! Explicit Native-only approval; not a portal grant or a same-user sandbox.
//! A consumer must acquire a fresh descriptor for each operation and must
//! confine descendants to it. No absolute path is returned to the consumer.
use std::{
    fs::File,
    io::{Read, Write},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
    time::UNIX_EPOCH,
};

use rustix::fs::{
    flock, fstatfs, mkdirat, openat, renameat, unlinkat, AtFlags, FlockOperation, Mode, OFlags,
};

use super::native_ai_context_selected_dir::{open_exact, SelectedDirectory};
use crate::startup_diagnostics_consent::ProfileAnchor;

const PRIVATE: &str = "ai-context-approval";
const RECORD: &str = "approved-v1";
const STAGE: &str = ".pending-v1";
const MAX: usize = 4128;
const MAGIC: &[u8; 4] = b"DZC1";
const READ: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

#[derive(Debug)]
pub(crate) enum ApprovalError {
    StoreUnavailable,
    Reselect,
}

type Result<T> = std::result::Result<T, ApprovalError>;

pub(crate) struct ApprovedContextDirectory(File);

impl ApprovedContextDirectory {
    pub(crate) fn into_file(self) -> File {
        self.0
    }
}

pub(crate) struct ContextApproval<'a>(pub(crate) &'a ProfileAnchor);

impl ContextApproval<'_> {
    /// Call only on the explicit approval action, not on a chooser callback.
    pub(crate) fn approve(&self, selection: &SelectedDirectory) -> Result<()> {
        approve_at(&self.root()?, selection, supported_witness)
    }

    /// No default fallback when consent exists but no longer matches.
    pub(crate) fn acquire(&self) -> Result<Option<ApprovedContextDirectory>> {
        acquire_at(&self.root()?, supported_witness)
            .map(|value| value.map(ApprovedContextDirectory))
    }

    pub(crate) fn revoke(&self) -> Result<()> {
        revoke_at(&self.root()?)
    }

    fn root(&self) -> Result<File> {
        self.0
            .try_clone_current_root()
            .ok_or(ApprovalError::StoreUnavailable)
    }
}

type Witness = [u64; 4];

fn metadata_witness(directory: &File) -> Option<Witness> {
    let meta = directory.metadata().ok()?;
    let birth = meta.created().ok()?.duration_since(UNIX_EPOCH).ok()?;
    (birth.as_secs() != 0).then_some([
        meta.dev(),
        meta.ino(),
        birth.as_secs(),
        birth.subsec_nanos().into(),
    ])
}

fn supported_witness(directory: &File) -> Option<Witness> {
    // ext-family signature; old ext configurations with no creation stamp
    // are excluded. No overlay, network, removable FAT, FUSE, or bind
    // remapping guarantee. Device renumbering causes safe reselection.
    supports_filesystem(fstatfs(directory).ok()?.f_type as i64).then_some(())?;
    metadata_witness(directory)
}

fn supports_filesystem(magic: i64) -> bool {
    magic == 0xef53
}

fn store(root: &File, create: bool) -> Result<Option<File>> {
    if create {
        match mkdirat(root, PRIVATE, Mode::from_raw_mode(0o700)) {
            Ok(()) => root
                .sync_all()
                .map_err(|_| ApprovalError::StoreUnavailable)?,
            Err(rustix::io::Errno::EXIST) => (),
            _ => return Err(ApprovalError::StoreUnavailable),
        }
    }
    let dir = match openat(root, PRIVATE, READ | OFlags::DIRECTORY, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(rustix::io::Errno::NOENT) if !create => return Ok(None),
        _ => return Err(ApprovalError::StoreUnavailable),
    };
    let m = dir
        .metadata()
        .map_err(|_| ApprovalError::StoreUnavailable)?;
    if m.uid() != rustix::process::geteuid().as_raw() || m.mode() & 0o7777 != 0o700 {
        return Err(ApprovalError::StoreUnavailable);
    }
    flock(&dir, FlockOperation::NonBlockingLockExclusive)
        .map_err(|_| ApprovalError::StoreUnavailable)?;
    Ok(Some(dir))
}

fn approve_at(
    root: &File,
    selected: &SelectedDirectory,
    witness: fn(&File) -> Option<Witness>,
) -> Result<()> {
    let (path, descriptor) = selected
        .revalidate_with_path()
        .ok_or(ApprovalError::Reselect)?;
    let identity = witness(&descriptor).ok_or(ApprovalError::Reselect)?;
    let mut bytes = Vec::from(*MAGIC);
    for n in identity {
        bytes.extend_from_slice(&n.to_le_bytes());
    }
    bytes.extend_from_slice(path.as_os_str().as_bytes());
    let dir = store(root, true)?.ok_or(ApprovalError::StoreUnavailable)?;
    // All app writers hold this directory lock. Never open an existing stage.
    let _ = unlinkat(&dir, STAGE, AtFlags::empty());
    let mut file = File::from(
        openat(
            &dir,
            STAGE,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        )
        .map_err(|_| ApprovalError::StoreUnavailable)?,
    );
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| ApprovalError::StoreUnavailable)?;
    renameat(&dir, STAGE, &dir, RECORD).map_err(|_| ApprovalError::StoreUnavailable)?;
    dir.sync_all().map_err(|_| ApprovalError::StoreUnavailable)
}

fn acquire_at(root: &File, witness: fn(&File) -> Option<Witness>) -> Result<Option<File>> {
    let Some(dir) = store(root, false)? else {
        return Ok(None);
    };
    let file = match openat(&dir, RECORD, READ | OFlags::NONBLOCK, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        _ => return Err(ApprovalError::Reselect),
    };
    let m = file.metadata().map_err(|_| ApprovalError::Reselect)?;
    if !m.is_file()
        || m.nlink() != 1
        || m.mode() & 0o7777 != 0o600
        || m.uid() != rustix::process::geteuid().as_raw()
    {
        return Err(ApprovalError::Reselect);
    }
    let mut bytes = Vec::new();
    file.take((MAX + 5) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| ApprovalError::Reselect)?;
    if bytes.len() <= 36 || bytes.len() > MAX + 4 || &bytes[..4] != MAGIC {
        return Err(ApprovalError::Reselect);
    }
    let mut identity = [0; 4];
    for (i, chunk) in bytes[4..36].chunks_exact(8).enumerate() {
        identity[i] = u64::from_le_bytes(chunk.try_into().map_err(|_| ApprovalError::Reselect)?);
    }
    let path = Path::new(std::ffi::OsStr::from_bytes(&bytes[36..]));
    let file = open_exact(path).ok_or(ApprovalError::Reselect)?;
    if witness(&file) != Some(identity) {
        return Err(ApprovalError::Reselect);
    }
    Ok(Some(file))
}

fn revoke_at(root: &File) -> Result<()> {
    let Some(dir) = store(root, false)? else {
        return Ok(());
    };
    match unlinkat(&dir, RECORD, AtFlags::empty()) {
        Ok(()) => dir.sync_all().map_err(|_| ApprovalError::StoreUnavailable),
        Err(rustix::io::Errno::NOENT) => Ok(()),
        _ => Err(ApprovalError::StoreUnavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::DirBuilderExt};

    #[test]
    fn draft_cancel_restart_replacement_and_revocation() {
        let tmp = tempfile::tempdir().unwrap();
        let profile = File::open(tmp.path()).unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        for p in [&a, &b] {
            fs::DirBuilder::new().mode(0o700).create(p).unwrap();
        }
        let sa = SelectedDirectory::capture(a.clone()).unwrap();
        assert!(acquire_at(&profile, metadata_witness).unwrap().is_none());
        approve_at(&profile, &sa, metadata_witness).unwrap();
        {
            let _draft = SelectedDirectory::capture(b.clone()).unwrap();
        }
        let new_process_root = File::open(tmp.path()).unwrap();
        let original = acquire_at(&new_process_root, metadata_witness)
            .unwrap()
            .unwrap();
        assert_eq!(
            original.metadata().unwrap().ino(),
            a.metadata().unwrap().ino()
        );
        assert!(!tmp.path().join("settings.json").exists());
        let sb = SelectedDirectory::capture(b.clone()).unwrap();
        approve_at(&profile, &sb, metadata_witness).unwrap();
        fs::rename(&b, b.with_extension("old")).unwrap();
        fs::DirBuilder::new().mode(0o700).create(&b).unwrap();
        assert!(matches!(
            acquire_at(&new_process_root, metadata_witness),
            Err(ApprovalError::Reselect)
        ));
        revoke_at(&profile).unwrap();
        assert!(acquire_at(&new_process_root, metadata_witness)
            .unwrap()
            .is_none());
    }
}

#[cfg(test)]
mod rejection_tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    #[test]
    fn unsupported_and_malformed_receipts_fail_closed() {
        assert!(supports_filesystem(0xef53));
        assert!(!supports_filesystem(0x794c7630)); // overlay
        assert!(!supports_filesystem(0x65735546)); // FUSE
        assert!(!supports_filesystem(0x6969)); // NFS
        let tmp = tempfile::tempdir().unwrap();
        let profile = File::open(tmp.path()).unwrap();
        let path = tmp.path().join("candidate");
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        let selection = SelectedDirectory::capture(path).unwrap();
        assert!(matches!(
            approve_at(&profile, &selection, |_| None),
            Err(ApprovalError::Reselect)
        ));
        assert!(!tmp.path().join(PRIVATE).exists());
        approve_at(&profile, &selection, metadata_witness).unwrap();
        let receipt = tmp.path().join(PRIVATE).join(RECORD);
        fs::set_permissions(&receipt, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(
            acquire_at(&profile, metadata_witness),
            Err(ApprovalError::Reselect)
        ));
        fs::set_permissions(&receipt, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(receipt, b"DZC1truncated").unwrap();
        assert!(matches!(
            acquire_at(&profile, metadata_witness),
            Err(ApprovalError::Reselect)
        ));
    }
}
