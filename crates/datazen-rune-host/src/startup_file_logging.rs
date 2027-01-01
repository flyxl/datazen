//! Adapter for the established-profile Native Linux GUI composition root.
use datazen_rune_host::startup_diagnostics_consent::{
    DefaultProfile, ProfileAnchor, Publication, StartupEvent,
};
use std::{
    io::{self, Write},
    path::Path,
};

pub(super) fn before_profile_open(path: &Path, first_run: bool) -> Option<ProfileAnchor> {
    let override_present = std::env::var_os("DATAZEN_NATIVE_CONNECTIONS").is_some();
    let xdg_data_home = std::env::var_os("XDG_DATA_HOME");
    let home = std::env::var_os("HOME");
    begin_candidate(
        first_run,
        std::env::args_os().nth(1).is_some(),
        DefaultProfile {
            connections: path,
            override_present,
            xdg_data_home: xdg_data_home.as_deref(),
            home: home.as_deref(),
        },
    )
}

fn begin_candidate(
    first_run: bool,
    has_extra_args: bool,
    profile: DefaultProfile<'_>,
) -> Option<ProfileAnchor> {
    // Refuse all arguments, known or otherwise. This excludes host commands,
    // Rune render/replay/test modes and experimental launch flags alike.
    if first_run || has_extra_args {
        return None;
    }
    ProfileAnchor::capture(profile)
}

fn complete(candidate: Option<ProfileAnchor>) -> Option<Publication> {
    let candidate = candidate?;
    Some(candidate.publish_after_open([
        Some(StartupEvent::OpeningProfile),
        Some(StartupEvent::TrayInitialized),
        Some(StartupEvent::GuiStarting),
    ]))
}

fn advisory(result: Option<Publication>) -> Option<&'static str> {
    // Fixed text only, with no subscriber, environment override, error debug,
    // filename, sensitive value, or ordinary log-output changes.
    match result {
        Some(Publication::StorageFull) => {
            Some("Native startup diagnostics were not saved: diagnostic storage is full.")
        }
        Some(Publication::Unavailable) => Some("Native startup diagnostics could not be saved."),
        Some(Publication::PublishedDurabilityUnknown) => {
            Some("Native startup diagnostics were saved, but could not be confirmed on disk.")
        }
        _ => None,
    }
}

/// Called only after repository acceptance, the established-profile GUI
/// branch, and tray initialization. No output is written without valid consent.
pub(super) fn before_event_loop(candidate: Option<ProfileAnchor>) {
    if let Some(message) = advisory(complete(candidate)) {
        let _ = writeln!(io::stderr().lock(), "{message}");
    }
}

#[cfg(test)]
mod tests;
