//! Refuse unless the selected SQLite Unix VFS main file is the same observed
//! object as the live attachment. Path monitoring makes the VFS path/inode
//! check fail closed on namespace ABA, including ancestor replacement.
use libsqlite3_sys as ffi;
use std::{
    collections::BTreeMap, ffi::{CStr, CString, OsStr},
    fs, os::{fd::{AsRawFd, FromRawFd, OwnedFd}, unix::{ffi::OsStrExt, fs::MetadataExt}},
    path::{Component, Path, PathBuf}, sync::Mutex, time::{Duration, Instant},
};

const DIR_EVENTS: u32 = libc::IN_ATTRIB | libc::IN_CREATE | libc::IN_DELETE |
    libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF |
    libc::IN_MODIFY | libc::IN_CLOSE_WRITE | libc::IN_UNMOUNT;
const MAX_ANCESTORS: usize = 48;
const MAX_DRAIN: usize = 32;
const MAX_AGE: Duration = Duration::from_secs(60);

/// Opaque to callers. One proof is held by the worker for the active control;
/// it retains no SQLite connection, locks, transaction or file contents.
pub struct ProjectionMainProof {
    fd: OwnedFd,
    watches: BTreeMap<i32, Vec<u8>>,
    path: PathBuf,
    expected: String,
    expired: Instant,
    valid: Mutex<bool>,
}

pub(super) enum ReportSourceState { Ready, NeedsInitialization, Unverifiable }

fn c_path(path: &Path) -> Option<CString> {
    CString::new(path.as_os_str().as_bytes()).ok()
}

impl ProjectionMainProof {
    /// Caller holds the selected SQLite connection's exclusive raw lock.
    pub(super) unsafe fn establish(db: *mut ffi::sqlite3, expected: &str) -> Option<Self> {
        let file = unsafe { ffi::sqlite3_db_filename(db, c"main".as_ptr()) };
        if file.is_null() { return None; }
        let path = PathBuf::from(OsStr::from_bytes(unsafe { CStr::from_ptr(file) }.to_bytes()));
        let mut parts = path.components();
        if parts.next()? != Component::RootDir { return None; }
        let components = parts.map(|part| match part {
            Component::Normal(name) => Some(name),
            _ => None,
        }).collect::<Option<Vec<_>>>()?;
        if components.is_empty() || components.len() > MAX_ANCESTORS { return None; }

        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 { return None; }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut watches = BTreeMap::new();
        let mut current = PathBuf::from("/");
        for part in components {
            // Attach the watch BEFORE resolving the child. A race between
            // walking components and installing later watches is then a
            // queued event on a previously watched ancestor.
            let watch = unsafe { libc::inotify_add_watch(fd.as_raw_fd(), c_path(&current)?.as_ptr(),
                DIR_EVENTS | libc::IN_ONLYDIR | libc::IN_DONT_FOLLOW) };
            if watch < 0 || watches.insert(watch, part.as_bytes().to_vec()).is_some() {
                return None;
            }
            current.push(part);
            let metadata = fs::symlink_metadata(&current).ok()?;
            if metadata.file_type().is_symlink()
                || (current != path && !metadata.is_dir())
                || (current == path && !metadata.is_file())
            {
                return None;
            }
        }
        // Scope to kernel-local, known notification-capable filesystems.
        // This is a pathname namespace guard, not a promise about writes
        // through hidden backing mounts or adversarial mount privileges.
        let mut info = std::mem::MaybeUninit::<libc::statfs>::uninit();
        if unsafe { libc::statfs(c_path(&path)?.as_ptr(), info.as_mut_ptr()) } != 0 { return None; }
        let fstype = unsafe { info.assume_init() }.f_type as u64;
        if !matches!(fstype, 0xef53 | 0x58465342 | 0x9123683e | 0x01021994 | 0x794c7630) { return None; }
        let proof = Self { fd, watches, path: path.clone(), expected: expected.to_owned(),
            expired: Instant::now() + MAX_AGE, valid: Mutex::new(true) };
        unsafe { proof.matches_handle(db) }.then_some(proof)
    }

    /// Used from SQLite callbacks as well as the host terminal boundary.
    /// Every suspicious event invalidates permanently. Ignore unrelated
    /// entries, but reject overflow/errors and bounded drain exhaustion.
    pub fn still_current(&self) -> bool {
        Instant::now() < self.expired && self.namespace_current() && Instant::now() < self.expired
    }

    fn namespace_current(&self) -> bool {
        let Ok(mut valid) = self.valid.lock() else { return false; };
        if !*valid { return false; }
        *valid = self.drain();
        *valid
    }

    pub(super) fn current_history_identity(&self) -> Option<[u8; 32]> {
        use sha2::{Digest, Sha256};
        self.identity_if(|| self.still_current())
    }

    fn identity_if(&self, current: impl Fn() -> bool) -> Option<[u8; 32]> {
        if !current() { return None; }
        let m = fs::symlink_metadata(&self.path).ok()?;
        if !m.is_file() { return None; }
        // dev/inode alone can be reused after close. Require birth time
        // across sessions; mtime/ctime would invalidate history on edits.
        let birth = m.created().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
        let mut sha = Sha256::new();
        sha.update(b"datazen-sqlite-dashboard-history-incarnation-v1");
        sha.update(m.dev().to_le_bytes());
        sha.update(m.ino().to_le_bytes());
        sha.update(birth.as_secs().to_le_bytes());
        sha.update(birth.subsec_nanos().to_le_bytes());
        current().then(|| sha.finalize().into())
    }

    fn drain(&self) -> bool {
        let mut buf = [0u8; 8192];
        for _ in 0..MAX_DRAIN {
            let read = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if read < 0 {
                return std::io::Error::last_os_error().raw_os_error() == Some(libc::EAGAIN);
            }
            if read == 0 { return false; }
            let mut remaining = &buf[..read as usize];
            while !remaining.is_empty() {
                let size = std::mem::size_of::<libc::inotify_event>();
                if remaining.len() < size { return false; }
                let event = unsafe { remaining.as_ptr().cast::<libc::inotify_event>().read_unaligned() };
                let Some(end) = size.checked_add(event.len as usize) else { return false };
                if end > remaining.len() { return false; }
                if event.mask & (libc::IN_IGNORED | libc::IN_Q_OVERFLOW | libc::IN_UNMOUNT |
                    libc::IN_MOVE_SELF | libc::IN_DELETE_SELF) != 0 { return false; }
                let Some(expected) = self.watches.get(&event.wd) else { return false; };
                let name = remaining[size..end].split(|&c| c == 0).next().unwrap_or_default();
                if name.is_empty() || name == expected ||
                    (expected.as_slice() == self.path.file_name().map(OsStr::as_bytes).unwrap_or_default()
                        && name.strip_prefix(expected.as_slice()).is_some_and(|suffix|
                            matches!(suffix, b"-wal" | b"-shm" | b"-journal")))
                {
                    return false;
                }
                remaining = &remaining[end..];
            }
        }
        false
    }

    /// Inspect the already-verified SQLite file using its own VFS descriptor,
    /// never through a second OS fd and never via metadata SQL (SQLite can
    /// initialize WAL/SHM on its first schema read). No lock or pager state is
    /// changed; reject a partial/unrecognized header and end with the normal
    /// namespace/physical proof recheck.
    pub(super) unsafe fn report_source_state(&self, db: *mut ffi::sqlite3) -> ReportSourceState {
        if !unsafe { self.matches_handle(db) } { return ReportSourceState::Unverifiable; }
        let mut file: *mut ffi::sqlite3_file = std::ptr::null_mut();
        if unsafe { ffi::sqlite3_file_control(db, c"main".as_ptr(), ffi::SQLITE_FCNTL_FILE_POINTER,
            (&mut file as *mut *mut ffi::sqlite3_file).cast()) } != ffi::SQLITE_OK || file.is_null()
        { return ReportSourceState::Unverifiable; }
        let Some(methods) = (unsafe { (*file).pMethods.as_ref() }) else { return ReportSourceState::Unverifiable; };
        let Some(read) = methods.xRead else { return ReportSourceState::Unverifiable; };
        let mut header = [0u8; 20];
        if unsafe { read(file, header.as_mut_ptr().cast(), header.len() as i32, 0) } != ffi::SQLITE_OK
            || &header[..16] != b"SQLite format 3\0"
        { return ReportSourceState::Unverifiable; }

        use std::io::ErrorKind;
        let sidecar = |suffix:&str| {
            let mut name = self.path.as_os_str().to_owned();
            name.push(suffix);
            match fs::symlink_metadata(name) {
                Ok(meta) if meta.is_file() && meta.nlink() == 1 => Some(Some(meta)),
                Err(err) if err.kind() == ErrorKind::NotFound => Some(None),
                _ => None,
            }
        };
        let mode = match (&header[18..20],sidecar("-wal"),sidecar("-shm"),sidecar("-journal")) {
            ([1,1],Some(None),Some(None),Some(None)) => ReportSourceState::Ready,
            ([2,2],Some(Some(wal)),Some(Some(shm)),Some(None))
                if wal.dev()==shm.dev() && (wal.dev(),wal.ino())!=(shm.dev(),shm.ino()) => ReportSourceState::Ready,
            ([2,2],Some(wal),Some(shm),Some(None)) if wal.is_none() || shm.is_none() => ReportSourceState::NeedsInitialization,
            _ => ReportSourceState::Unverifiable,
        };
        if !unsafe{self.matches_handle(db)} {ReportSourceState::Unverifiable} else {mode}
    }

    /// After authorized metadata establishes a read transaction, require
    /// the Unix VFS's actual SHARED-or-higher lock state.
    pub(super) unsafe fn matches_locked_handle(&self, db: *mut ffi::sqlite3) -> bool {
        let mut lock_state: std::ffi::c_int = -1;
        let has_lock = unsafe { ffi::sqlite3_file_control(db, c"main".as_ptr(),
            ffi::SQLITE_FCNTL_LOCKSTATE, (&mut lock_state as *mut std::ffi::c_int).cast()) } == ffi::SQLITE_OK
            && lock_state >= ffi::SQLITE_LOCK_SHARED;
        has_lock && unsafe { self.matches_handle(db) }
    }

    /// The Unix VFS reports a moved file by comparing its actual open inode
    /// with its pathname. The expected identity is checked on that same
    /// watched pathname, not separately sampled against an unrelated file.
    /// No custom VFS or unsupported HAS_MOVED result is admitted.
    pub(super) unsafe fn matches_handle(&self, db: *mut ffi::sqlite3) -> bool {
        if !self.still_current() { return false; }
        let result = (|| {
            let filename = unsafe { ffi::sqlite3_db_filename(db, c"main".as_ptr()) };
            if filename.is_null() || unsafe { CStr::from_ptr(filename) }.to_bytes() != self.path.as_os_str().as_bytes()
                || unsafe { ffi::sqlite3_db_readonly(db, c"main".as_ptr()) } != 1
                // HAS_MOVED is not evidence on Unix no-lock/immutable
                // open methods, which may have no tracked VFS inode.
                || !unsafe { ffi::sqlite3_uri_parameter(filename, c"immutable".as_ptr()) }.is_null()
                || !unsafe { ffi::sqlite3_uri_parameter(filename, c"nolock".as_ptr()) }.is_null()
            {
                return false;
            }
            let mut vfs: *mut ffi::sqlite3_vfs = std::ptr::null_mut();
            if unsafe { ffi::sqlite3_file_control(db, c"main".as_ptr(), ffi::SQLITE_FCNTL_VFS_POINTER,
                    (&mut vfs as *mut *mut ffi::sqlite3_vfs).cast()) } != ffi::SQLITE_OK
                || vfs.is_null() || vfs != unsafe { ffi::sqlite3_vfs_find(c"unix".as_ptr()) }
            {
                return false;
            }
            let mut moved: std::ffi::c_int = -1;
            if unsafe { ffi::sqlite3_file_control(db, c"main".as_ptr(), ffi::SQLITE_FCNTL_HAS_MOVED,
                    (&mut moved as *mut std::ffi::c_int).cast()) } != ffi::SQLITE_OK || moved != 0
            {
                return false;
            }
            // Do not open/close a second ordinary descriptor while SQLite
            // owns POSIX locks: close(2) could release this process's locks.
            // same-file's Unix key hashes these exact metadata fields, in
            // order. Read them via stat only and compare the existing wire key.
            use std::hash::Hash;
            fs::symlink_metadata(&self.path).ok().is_some_and(|metadata| {
                if !metadata.is_file() { return false; }
                let mut encoded = super::FileIdentityHasher(Vec::new());
                metadata.dev().hash(&mut encoded);
                metadata.ino().hash(&mut encoded);
                serde_json::json!({"driver":"sqlite","fileId":encoded.0}).to_string() == self.expected
            })
        })();
        let valid = result && self.still_current();
        if !valid {
            if let Ok(mut cached) = self.valid.lock() { *cached = false; }
        }
        valid
    }
}

/// Private wrapper: only the observation remains reachable, not the driver
/// or its read operations. The original watch queue is transferred intact.
struct DisplayObservation(ProjectionMainProof);

impl datazen_driver_api::retained_report::RetainedReportDisplay for DisplayObservation {
    fn current_history_identity(&self) -> Option<[u8; 32]> {
        self.0.identity_if(|| self.0.namespace_current())
    }
}

impl ProjectionMainProof {
    pub(super) fn into_display(self) -> Option<Box<dyn datazen_driver_api::retained_report::RetainedReportDisplay>> {
        self.current_history_identity()?;
        Some(Box::new(DisplayObservation(self)))
    }
}
