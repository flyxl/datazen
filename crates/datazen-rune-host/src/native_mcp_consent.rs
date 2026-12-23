//! Default-off launch permission for the capability-only Native MCP service.
use crate::startup_diagnostics_consent::{DefaultProfile, ProfileAnchor};
use rustix::fs::{openat, unlinkat, AtFlags, Mode, OFlags};
use rustix::io::Errno;
use std::{fs::File, os::unix::fs::MetadataExt};

const NAME: &str = "native-mcp-stdio-v1.enabled";

fn profile() -> Option<ProfileAnchor> {
    ProfileAnchor::capture(DefaultProfile {
        connections: &crate::default_connections_path(),
        override_present: std::env::var_os("DATAZEN_NATIVE_CONNECTIONS").is_some(),
        xdg_data_home: std::env::var_os("XDG_DATA_HOME").as_deref(),
        home: std::env::var_os("HOME").as_deref(),
    })
}

fn marker(root: &File) -> Result<(), Errno> {
    let fd = openat(
        root,
        NAME,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    )?;
    let m = File::from(fd).metadata().map_err(|_| Errno::IO)?;
    if m.file_type().is_file()
        && m.mode() & 0o7777 == 0o600
        && m.uid() == rustix::process::geteuid().as_raw()
        && m.nlink() == 1
        && m.len() == 0
    {
        Ok(())
    } else {
        Err(Errno::INVAL)
    }
}

pub fn status() -> datazen_ui_api::NativeMcpLaunchPermission {
    use datazen_ui_api::NativeMcpLaunchPermission as P;
    let Some(anchor) = profile() else {
        return P::Unavailable;
    };
    let Some(root) = anchor.try_clone_current_root() else {
        return P::Unavailable;
    };
    let state = match marker(&root) {
        Ok(()) => P::Enabled,
        Err(Errno::NOENT) => P::Disabled,
        Err(_) => P::Invalid,
    };
    if anchor.is_current() {
        state
    } else {
        P::Unavailable
    }
}

pub fn allowed() -> bool {
    status() == datazen_ui_api::NativeMcpLaunchPermission::Enabled
}

pub fn configure(enable: bool) -> Result<(), ()> {
    configure_inner(enable, false)
}

/// An explicit Settings action is stale if the on-disk state is already the
/// intended target. CLI enable/disable remain idempotent.
pub(crate) fn configure_change(enable: bool) -> Result<(), ()> {
    configure_inner(enable, true)
}

fn configure_inner(enable: bool, require_change: bool) -> Result<(), ()> {
    let anchor = profile().ok_or(())?;
    let root = anchor.try_clone_current_root().ok_or(())?;
    match (enable, marker(&root)) {
        (_, Err(e)) if e != Errno::NOENT => return Err(()),
        (true, Err(_)) => {
            openat(
                &root,
                NAME,
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )
            .map_err(|_| ())?;
        }
        (false, Ok(())) => unlinkat(&root, NAME, AtFlags::empty()).map_err(|_| ())?,
        _ if require_change => return Err(()),
        _ => {}
    }
    root.sync_all().map_err(|_| ())?;
    let exact = matches!(
        (enable, marker(&root)),
        (true, Ok(())) | (false, Err(Errno::NOENT))
    );
    if anchor.is_current() && exact {
        Ok(())
    } else {
        Err(())
    }
}
