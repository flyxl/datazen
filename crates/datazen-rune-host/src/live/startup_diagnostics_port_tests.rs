use super::StartupDiagnosticsPort;
use crate::startup_diagnostics_consent::{DefaultProfile, ProfileAnchor, CONSENT_FILE};
use datazen_ui_api::{
    ports::ApplicationPort, NativeStartupDiagnosticsStatus as Status,
    NativeStartupDiagnosticsWrite as WriteOutcome,
};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

struct Fixture {
    xdg: tempfile::TempDir,
    profile: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let xdg = tempfile::tempdir().unwrap();
        let profile = xdg.path().join("datazen-native");
        create_profile(&profile);
        Self { xdg, profile }
    }

    fn anchor(&self) -> ProfileAnchor {
        let connections = self.profile.join("connections.json");
        ProfileAnchor::capture(DefaultProfile {
            connections: &connections,
            override_present: false,
            xdg_data_home: Some(self.xdg.path().as_os_str()),
            home: None,
        })
        .expect("the synthetic existing default profile is eligible")
    }

    fn port(&self) -> StartupDiagnosticsPort {
        StartupDiagnosticsPort::new(self.anchor())
    }

    fn consent(&self) -> PathBuf {
        self.profile.join(CONSENT_FILE)
    }
}

fn private_file(path: &Path, bytes: &[u8]) {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)
        .unwrap();
    file.write_all(bytes).unwrap();
}

fn create_profile(path: &Path) {
    fs::create_dir(path).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    private_file(&path.join("connections.json"), br#"{"connections":[]}"#);
}

fn enable_offer(port: &StartupDiagnosticsPort) -> String {
    match port.read() {
        Status::NotConfigured { enable_token } | Status::Disabled { enable_token } => {
            enable_token.expect("fresh review")
        }
        _ => panic!("expected a passive or disabled preference"),
    }
}

fn disable_offer(port: &StartupDiagnosticsPort) -> String {
    match port.read() {
        Status::Enabled { disable_token } => disable_token.expect("fresh review"),
        _ => panic!("expected an enabled preference"),
    }
}

#[test]
fn reread_after_one_shot_save_samples_only_the_dedicated_consent() {
    let fixture = Fixture::new();
    let settings = fixture.profile.join("settings.json");
    let connections = fixture.profile.join("connections.json");
    let initial_settings = br#"{"logLevel":"debug","custom":true}"#;
    private_file(&settings, initial_settings);
    let initial_connections = fs::read(&connections).unwrap();
    let mut port = fixture.port();

    let read_offer = enable_offer(&port);
    assert!(
        !fixture.consent().exists(),
        "read must never provision consent"
    );
    assert!(matches!(port.save(&read_offer, true), WriteOutcome::Saved));
    assert!(matches!(port.save(&read_offer, true), WriteOutcome::Stale));
    assert_eq!(
        fs::read(fixture.consent()).unwrap(),
        b"{\"version\":1,\"enabled\":true}\n"
    );

    let disable = disable_offer(&port);
    assert!(matches!(port.save(&disable, false), WriteOutcome::Saved));
    assert!(matches!(
        port.read(),
        Status::Disabled {
            enable_token: Some(_)
        }
    ));
    assert_eq!(
        fs::read(fixture.consent()).unwrap(),
        b"{\"version\":1,\"enabled\":false}\n"
    );
    assert_eq!(fs::read(settings).unwrap(), initial_settings);
    assert_eq!(fs::read(connections).unwrap(), initial_connections);
}

#[test]
fn read_replacement_route_dismissal_wrong_action_and_cross_owner_cannot_write() {
    let fixture = Fixture::new();
    let mut a = fixture.port();
    let mut b = fixture.port();

    let superseded = enable_offer(&a);
    let newest = enable_offer(&a);
    assert_ne!(superseded, newest);
    assert!(matches!(a.save(&superseded, true), WriteOutcome::Stale));

    let cross_owner = enable_offer(&a);
    let _unrelated_review = enable_offer(&b);
    assert!(matches!(b.save(&cross_owner, true), WriteOutcome::Stale));
    assert!(!fixture.consent().exists());

    a.invalidate();
    assert!(matches!(a.save(&cross_owner, true), WriteOutcome::Stale));
    let wrong_action = enable_offer(&a);
    assert!(matches!(a.save(&wrong_action, false), WriteOutcome::Stale));
    assert!(matches!(a.save(&wrong_action, true), WriteOutcome::Stale));
    assert!(!fixture.consent().exists());

    let fresh = enable_offer(&b);
    assert!(matches!(b.save(&fresh, true), WriteOutcome::Saved));
}

#[test]
fn an_actual_concurrent_change_is_stale_and_the_next_read_is_fresh() {
    let fixture = Fixture::new();
    let mut first = fixture.port();
    let mut second = fixture.port();
    let old = enable_offer(&first);
    let concurrent = enable_offer(&second);

    assert!(matches!(
        second.save(&concurrent, true),
        WriteOutcome::Saved
    ));
    assert!(matches!(first.save(&old, true), WriteOutcome::Stale));
    let bytes = fs::read(fixture.consent()).unwrap();
    assert_eq!(bytes, b"{\"version\":1,\"enabled\":true}\n");
    let same_value_review = disable_offer(&first);
    let replacement = fixture.profile.join("consent.next");
    private_file(&replacement, &bytes);
    fs::rename(replacement, fixture.consent()).unwrap();
    assert!(matches!(
        first.save(&same_value_review, false),
        WriteOutcome::Stale
    ));
    assert_eq!(fs::read(fixture.consent()).unwrap(), bytes);

    let new = disable_offer(&first);
    assert!(matches!(first.save(&new, false), WriteOutcome::Saved));
}

#[test]
fn a_normal_connections_save_can_renew_but_a_replaced_root_cannot_be_adopted() {
    let fixture = Fixture::new();
    let mut port = fixture.port();
    let enable = enable_offer(&port);

    let replacement = fixture.profile.join("connections.next");
    private_file(&replacement, br#"{"connections":[]}"#);
    fs::rename(replacement, fixture.profile.join("connections.json")).unwrap();
    assert!(matches!(port.save(&enable, true), WriteOutcome::Saved));

    let disable = disable_offer(&port);
    let moved = fixture.xdg.path().join("moved-profile");
    fs::rename(&fixture.profile, &moved).unwrap();
    create_profile(&fixture.profile);

    assert!(matches!(
        port.save(&disable, false),
        WriteOutcome::Unavailable
    ));
    assert!(matches!(port.read(), Status::Unavailable));
    assert!(!fixture.consent().exists());
    assert_eq!(
        fs::read(moved.join(CONSENT_FILE)).unwrap(),
        b"{\"version\":1,\"enabled\":true}\n"
    );
}

#[test]
fn passive_failure_drops_previous_offer_without_repairing_consent() {
    let fixture = Fixture::new();
    let mut port = fixture.port();
    let previous = enable_offer(&port);

    let malformed = b"not consent";
    private_file(&fixture.consent(), malformed);
    assert!(matches!(port.read(), Status::Unavailable));
    assert!(matches!(port.save(&previous, true), WriteOutcome::Stale));
    assert_eq!(fs::read(fixture.consent()).unwrap(), malformed);
}

#[test]
fn live_adapter_does_not_use_an_unapproved_or_mismatched_profile() {
    use super::LiveAdapter;
    use datazen_ui_api::DesktopAdapter;
    use std::sync::Arc;

    let fixture = Fixture::new();
    let other = Fixture::new();
    let path = fixture.profile.join("connections.json");
    let mismatch = Arc::new(
        crate::FileConnectionRepository::open(&other.profile.join("connections.json")).unwrap(),
    );
    let mismatch_host = LiveAdapter::with_file_repository(mismatch, &fixture.profile)
        .with_startup_diagnostics(fixture.anchor());
    assert!(matches!(
        mismatch_host.read_native_startup_diagnostics(),
        Some(Status::Unavailable)
    ));
    drop(mismatch_host);

    let repository = Arc::new(crate::FileConnectionRepository::open(&path).unwrap());
    let mut host = LiveAdapter::with_file_repository(repository, &fixture.profile);
    assert!(matches!(
        host.read_native_startup_diagnostics(),
        Some(Status::Unavailable)
    ));
    assert!(matches!(
        host.set_native_startup_diagnostics("unissued", true),
        WriteOutcome::Unavailable
    ));
    host = host.with_startup_diagnostics(other.anchor());
    assert!(matches!(
        host.read_native_startup_diagnostics(),
        Some(Status::Unavailable)
    ));

    let old = fixture.anchor();
    let replacement = fixture.profile.join("connections.next");
    private_file(&replacement, br#"{"connections":[]}"#);
    fs::rename(replacement, path).unwrap();
    host = host.with_startup_diagnostics(old);
    assert!(matches!(
        host.read_native_startup_diagnostics(),
        Some(Status::Unavailable)
    ));

    host = host.with_startup_diagnostics(fixture.anchor());
    let Some(Status::NotConfigured {
        enable_token: Some(token),
    }) = host.read_native_startup_diagnostics()
    else {
        panic!("expected one action on the approved existing default profile");
    };
    host.invalidate_native_startup_diagnostics();
    assert!(matches!(
        host.set_native_startup_diagnostics(&token, true),
        WriteOutcome::Stale
    ));
    assert!(!fixture.consent().exists());
    assert!(!other.consent().exists());
}
