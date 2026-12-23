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
mod tests {
    use super::*;
    use datazen_rune_host::startup_diagnostics_consent::CONSENT_FILE;
    use std::{
        fs,
        os::unix::fs::{MetadataExt, PermissionsExt},
    };

    struct Fixture {
        _dir: tempfile::TempDir,
        base: std::path::PathBuf,
        store: std::path::PathBuf,
        settings: std::path::PathBuf,
        consent: std::path::PathBuf,
        diagnostics: std::path::PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let base = dir.path().canonicalize().unwrap();
            let root = base.join("datazen-native");
            fs::create_dir(&root).unwrap();
            fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
            let store = root.join("connections.json");
            let settings = root.join("settings.json");
            fs::write(&store, br#"{"connections":[]}"#).unwrap();
            fs::set_permissions(&store, fs::Permissions::from_mode(0o600)).unwrap();
            Self {
                _dir: dir,
                base,
                store,
                settings,
                consent: root.join(CONSENT_FILE),
                diagnostics: root.join("diagnostics-v1"),
            }
        }

        fn before(
            &self,
            first_run: bool,
            args: &[&str],
            override_present: bool,
        ) -> Option<ProfileAnchor> {
            begin_candidate(
                first_run,
                !args.is_empty(),
                DefaultProfile {
                    connections: &self.store,
                    override_present,
                    xdg_data_home: Some(self.base.as_os_str()),
                    home: None,
                },
            )
        }

        fn write_settings(&self, document: &[u8]) {
            fs::write(&self.settings, document).unwrap();
            fs::set_permissions(&self.settings, fs::Permissions::from_mode(0o644)).unwrap();
        }

        fn write_consent(&self, document: &[u8]) {
            fs::write(&self.consent, document).unwrap();
            fs::set_permissions(&self.consent, fs::Permissions::from_mode(0o600)).unwrap();
        }
    }

    const TRUE: &[u8] = br#"{"version":1,"enabled":true}"#;
    const FALSE: &[u8] = br#"{"version":1,"enabled":false}"#;

    #[test]
    fn only_ordinary_existing_default_gui_launch_can_pass() {
        let f = Fixture::new();
        f.write_consent(TRUE);
        for args in [
            &["--script", "synthetic.json"][..],
            &["--tree", "synthetic.json"],
            &["--window", "settings"],
            &["--replace-saved-passwords"],
            &["--redis-driver-fixture"],
            &["--mcp-server"],
            &["--export"],
            &["--unknown"],
            &[""],
            &["-h"],
        ] {
            assert!(f.before(false, args, false).is_none());
        }
        assert!(f.before(true, &[], false).is_none());
        assert!(f.before(false, &[], true).is_none());
        assert!(!f.diagnostics.exists());
        assert!(f.before(false, &[], false).is_some());
        assert!(
            !f.diagnostics.exists(),
            "the pre-open side only pins metadata"
        );
    }

    #[test]
    fn absent_or_invalid_dedicated_consent_is_silent_even_with_legacy_opt_in() {
        let f = Fixture::new();
        let legacy =
            br#"{"nativeStartupFileLogging":{"version":1,"enabled":true},"logLevel":"trace"}"#;
        f.write_settings(legacy);
        assert_eq!(
            complete(f.before(false, &[], false)),
            Some(Publication::NotEnabled)
        );
        for input in [FALSE, b"{", b"{}", br#"{"nativeStartupFileLogging":true}"#] {
            f.write_consent(input);
            let result = complete(f.before(false, &[], false));
            assert_eq!(result, Some(Publication::NotEnabled));
            assert_eq!(advisory(result), None);
            assert!(!f.diagnostics.exists());
            assert_eq!(fs::read(&f.consent).unwrap(), input);
            assert_eq!(fs::read(&f.settings).unwrap(), legacy);
        }
    }

    #[test]
    fn no_file_consent_is_taken_during_profile_probe() {
        let f = Fixture::new();
        f.write_consent(TRUE);
        let candidate = f.before(false, &[], false);
        assert!(candidate.is_some());
        f.write_consent(FALSE);
        assert_eq!(complete(candidate), Some(Publication::NotEnabled));
        assert!(!f.diagnostics.exists());
    }

    #[test]
    fn only_the_same_accepted_profile_and_pinned_level_can_produce_events() {
        let f = Fixture::new();
        f.write_consent(TRUE);
        let before = f.before(false, &[], false).unwrap();
        let replaced = f.base.join("other-store");
        fs::write(&replaced, br#"{"connections":[]}"#).unwrap();
        fs::set_permissions(&replaced, fs::Permissions::from_mode(0o600)).unwrap();
        fs::rename(replaced, &f.store).unwrap();
        let stale = complete(Some(before));
        assert_eq!(stale, Some(Publication::UnverifiedProfile));
        assert_eq!(advisory(stale), None);
        assert!(!f.diagnostics.exists());
        f.write_settings(br#"{"nativeStartupFileLogging":false,"logLevel":"warn"}"#);
        let filtered = complete(f.before(false, &[], false));
        assert_eq!(filtered, Some(Publication::Filtered));
        assert_eq!(advisory(filtered), None);
        assert!(!f.diagnostics.exists());
        f.write_settings(br#"{"nativeStartupFileLogging":false,"logLevel":"trace","other":"private synthetic marker"}"#);
        let result = complete(f.before(false, &[], false));
        assert_eq!(result, Some(Publication::Published));
        assert_eq!(advisory(result), None);
        assert_eq!(fs::read(f.diagnostics.join("startup-00.jsonl")).unwrap(),
            b"{\"v\":1,\"event\":\"opening_profile\"}\n{\"v\":1,\"event\":\"tray_initialized\"}\n{\"v\":1,\"event\":\"gui_starting\"}\n");
        f.write_settings(br#"{"logLevel":false}"#);
        assert_eq!(
            complete(f.before(false, &[], false)),
            Some(Publication::Published)
        );
        assert_eq!(
            fs::read(f.diagnostics.join("startup-01.jsonl")).unwrap(),
            b"{\"v\":1,\"event\":\"gui_starting\"}\n"
        );
    }

    #[test]
    fn failed_enabled_state_has_fixed_advisory_without_artifact_path() {
        let f = Fixture::new();
        f.write_consent(TRUE);
        fs::create_dir(&f.diagnostics).unwrap();
        fs::set_permissions(&f.diagnostics, fs::Permissions::from_mode(0o755)).unwrap();
        let result = complete(f.before(false, &[], false));
        assert_eq!(result, Some(Publication::Unavailable));
        assert_eq!(
            advisory(result),
            Some("Native startup diagnostics could not be saved.")
        );
        assert_eq!(fs::read_dir(&f.diagnostics).unwrap().count(), 0);
        assert_eq!(fs::metadata(&f.diagnostics).unwrap().mode() & 0o7777, 0o755);
        assert!(advisory(Some(Publication::StorageFull))
            .unwrap()
            .contains("storage is full"));
        assert!(advisory(Some(Publication::PublishedDurabilityUnknown))
            .unwrap()
            .contains("could not be confirmed on disk"));
    }
}
