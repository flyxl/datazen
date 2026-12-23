use super::*;
use crate::startup_diagnostics_consent::DefaultProfile;
use rustix::fs::{mkfifoat, Mode, CWD};
use std::fs::{self, Permissions};
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::PathBuf;
use tempfile::TempDir;

struct Fixture {
    base: TempDir,
    root: PathBuf,
    connections: PathBuf,
    settings: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("datazen-native");
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, Permissions::from_mode(0o700)).unwrap();
        let connections = root.join("connections.json");
        let settings = root.join("settings.json");
        fs::write(&connections, b"[]").unwrap();
        fs::set_permissions(&connections, Permissions::from_mode(0o600)).unwrap();
        Self {
            base,
            root,
            connections,
            settings,
        }
    }

    fn profile(&self, override_present: bool) -> DefaultProfile<'_> {
        DefaultProfile {
            connections: &self.connections,
            override_present,
            xdg_data_home: Some(self.base.path().as_os_str()),
            home: None,
        }
    }

    fn anchor(&self) -> ProfileAnchor {
        ProfileAnchor::capture(self.profile(false)).unwrap()
    }

    fn authority(&self) -> TimeDisplayAuthority {
        TimeDisplayAuthority::from_approved_profile(&self.anchor(), &self.root).unwrap()
    }
}

#[test]
fn passive_status_never_creates_files_or_a_save_ticket() {
    let fixture = Fixture::new();
    let owner = fixture.authority();
    assert_eq!(owner.cached_settings(), Err(AuthorityFailure::Refused));
    assert!(owner.refresh().unwrap().is_none());
    assert_eq!(owner.cached_settings(), Ok(false));
    assert_eq!(
        owner.save(NonZeroU64::MIN, true),
        Err(AuthorityFailure::Stale)
    );
    assert!(!fixture.settings.exists());
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 1);
}

#[test]
fn review_is_bound_to_its_authority_replace_cancel_expire_and_replay_are_stale() {
    let fixture = Fixture::new();
    let owner = fixture.authority();
    let another = fixture.authority();
    let first = owner.begin_review().unwrap();
    let replacement = owner.begin_review().unwrap();
    let other = another.begin_review().unwrap();
    assert!(replacement.revision > first.revision && other.revision > replacement.revision);
    assert_eq!(
        owner.save(first.revision, true),
        Err(AuthorityFailure::Stale)
    );
    assert_eq!(
        owner.save(other.revision, true),
        Err(AuthorityFailure::Stale)
    );
    owner.retire_review(first.revision);
    assert_eq!(
        owner.save(replacement.revision, false),
        Ok(SaveOutcome::Unchanged { enabled: false })
    );
    assert_eq!(
        owner.save(replacement.revision, true),
        Err(AuthorityFailure::Stale)
    );
    owner.retire_review(owner.begin_review().unwrap().revision);
    assert!(!fixture.settings.exists());

    let cancelled = owner.begin_review().unwrap();
    owner.retire_review(cancelled.revision);
    assert_eq!(
        owner.save(cancelled.revision, true),
        Err(AuthorityFailure::Stale)
    );
    let expired = owner.begin_review().unwrap();
    owner.state_lock().unwrap().review.as_mut().unwrap().issued = Instant::now()
        .checked_sub(REVIEW_LIMIT + Duration::from_secs(1))
        .unwrap();
    assert_eq!(
        owner.save(expired.revision, true),
        Err(AuthorityFailure::Stale)
    );
    assert_eq!(
        owner.save(expired.revision, true),
        Err(AuthorityFailure::Stale)
    );
    assert!(!fixture.settings.exists());
}

#[test]
fn real_saves_preserve_latest_siblings_retire_epochs_and_do_not_rewrite_noop() {
    let fixture = Fixture::new();
    let owner = fixture.authority();
    let start = owner.begin_review().unwrap();
    let sibling = r#" { "unknown":1e+077, "other": { "x": 1, "x": 2 } } "#;
    fs::write(&fixture.settings, sibling).unwrap();
    assert_eq!(
        owner.save(start.revision, true),
        Ok(SaveOutcome::Saved { enabled: true })
    );
    let on = fs::read_to_string(&fixture.settings).unwrap();
    assert_eq!(
        on.split_once(",\"valuePresentation\":").unwrap().0,
        sibling.trim_end().strip_suffix('}').unwrap()
    );
    let first = owner.try_current().unwrap();
    assert_eq!(owner.with_owned(&first, || "shown"), Some("shown"));
    let before = fs::metadata(&fixture.settings).unwrap();
    assert_eq!(
        owner.save(owner.begin_review().unwrap().revision, true),
        Ok(SaveOutcome::Unchanged { enabled: true })
    );
    assert_eq!(fs::metadata(&fixture.settings).unwrap().ino(), before.ino());
    assert_eq!(fs::read_to_string(&fixture.settings).unwrap(), on);
    assert!(owner.try_owns(&first));

    assert_eq!(
        owner.save(owner.begin_review().unwrap().revision, false),
        Ok(SaveOutcome::Saved { enabled: false })
    );
    assert_eq!(
        owner.with_owned(&first, || panic!("retired result cannot run")),
        None::<()>
    );
    assert_eq!(
        owner.save(owner.begin_review().unwrap().revision, true),
        Ok(SaveOutcome::Saved { enabled: true })
    );
    assert!(owner.try_current().unwrap().epoch() > first.epoch());
    assert_eq!(fs::read_to_string(&fixture.settings).unwrap(), on);
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 2);
}

#[test]
fn observed_off_or_invalid_invalidates_review_and_reenable_does_not_revive_lease() {
    let fixture = Fixture::new();
    let owner = fixture.authority();
    owner
        .save(owner.begin_review().unwrap().revision, true)
        .unwrap();
    let original = owner.try_current().unwrap();
    let ticket = owner.begin_review().unwrap();
    let on = fs::read_to_string(&fixture.settings).unwrap();
    fs::write(&fixture.settings, on.replacen("true", "false", 1)).unwrap();
    assert!(owner.refresh().unwrap().is_none());
    fs::write(&fixture.settings, &on).unwrap();
    let restored = owner.refresh().unwrap().unwrap();
    assert!(restored.epoch() > original.epoch());
    assert_eq!(
        owner.save(ticket.revision, false),
        Err(AuthorityFailure::Stale)
    );

    let reviewed = owner.begin_review().unwrap();
    let unsupported = on.replace("\"iso\"", "\"iso-tz\"");
    fs::write(&fixture.settings, &unsupported).unwrap();
    assert!(matches!(owner.refresh(), Err(AuthorityFailure::Refused)));
    assert!(owner.try_current().is_none());
    assert_eq!(owner.begin_review(), Err(AuthorityFailure::Refused));
    assert_eq!(
        owner.save(reviewed.revision, false),
        Err(AuthorityFailure::Stale)
    );
    assert_eq!(fs::read_to_string(&fixture.settings).unwrap(), unsupported);
    fs::write(&fixture.settings, &on).unwrap();
    let recovered = owner.refresh().unwrap().unwrap();
    assert!(recovered.epoch() > restored.epoch());
    assert!(!owner.try_owns(&restored));
}

#[test]
fn save_rechecks_persisted_leaf_even_without_worker_refresh() {
    let fixture = Fixture::new();
    let owner = fixture.authority();
    owner
        .save(owner.begin_review().unwrap().revision, true)
        .unwrap();
    let lease = owner.try_current().unwrap();
    let review = owner.begin_review().unwrap();
    let off = fs::read_to_string(&fixture.settings)
        .unwrap()
        .replacen("true", "false", 1);
    fs::write(&fixture.settings, &off).unwrap();
    assert_eq!(
        owner.save(review.revision, false),
        Err(AuthorityFailure::Stale)
    );
    assert_eq!(owner.cached_settings(), Ok(false));
    assert!(!owner.try_owns(&lease));
    assert_eq!(fs::read_to_string(&fixture.settings).unwrap(), off);
}

#[test]
fn only_the_approved_persisted_root_can_receive_a_write() {
    let fixture = Fixture::new();
    assert!(ProfileAnchor::capture(fixture.profile(true)).is_none());
    let anchor = fixture.anchor();
    let other = Fixture::new();
    assert!(TimeDisplayAuthority::from_approved_profile(&anchor, &other.root).is_none());
    let owner = fixture.authority();
    let old_review = owner.begin_review().unwrap();
    let previous = fixture.base.path().join("old");
    fs::rename(&fixture.root, &previous).unwrap();
    fs::create_dir(&fixture.root).unwrap();
    fs::write(&fixture.connections, b"[]").unwrap();
    fs::set_permissions(&fixture.connections, Permissions::from_mode(0o600)).unwrap();
    assert!(matches!(owner.refresh(), Err(AuthorityFailure::Stale)));
    assert_eq!(
        owner.save(old_review.revision, true),
        Err(AuthorityFailure::Stale)
    );
    assert!(TimeDisplayAuthority::from_approved_profile(&anchor, &fixture.root).is_none());
    assert!(!fixture.settings.exists());
    assert!(!previous.join("settings.json").exists());
}

#[test]
fn busy_claim_does_not_consume_a_valid_review_and_fifo_never_enters_io() {
    let fixture = Fixture::new();
    let owner = fixture.authority();
    let review = owner.begin_review().unwrap();
    let operation = owner.begin().unwrap();
    assert_eq!(owner.cached_settings(), Err(AuthorityFailure::Busy));
    assert_eq!(
        owner.save(review.revision, true),
        Err(AuthorityFailure::Busy)
    );
    drop(operation);

    mkfifoat(CWD, &fixture.settings, Mode::RUSR | Mode::WUSR).unwrap();
    assert!(owner.save(review.revision, true).is_err());
    assert!(owner.try_current().is_none());
    assert_eq!(
        owner.save(review.revision, true),
        Err(AuthorityFailure::Stale)
    );
    assert!(fs::symlink_metadata(&fixture.settings)
        .unwrap()
        .file_type()
        .is_fifo());
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 2);
}

#[test]
fn connection_proof_is_rechecked_after_staging_before_publication() {
    use std::cell::Cell;

    let fixture = Fixture::new();
    let owner = fixture.authority();
    let other = Fixture::new();
    assert!(Profile::from_pinned_root(
        &fixture.root,
        other.anchor().try_clone_current_root().unwrap()
    )
    .is_err());

    let anchor = fixture.anchor();
    let observed = owner.read_current().unwrap();
    let checks = Cell::new(0);
    let outcome =
        owner
            .repository
            .save_pinned_time_display(&owner.profile, &observed, true, || {
                checks.set(checks.get() + 1);
                if checks.get() == 2 {
                    let connection_symlink = fixture.root.join("physical-connections.json");
                    fs::rename(&fixture.connections, &connection_symlink).unwrap();
                    std::os::unix::fs::symlink(&connection_symlink, &fixture.connections).unwrap();
                }
                require_current(&anchor)
            });
    assert_eq!(checks.get(), 2);
    assert!(matches!(outcome, Err(TimeDisplayRefusal::Stale)));
    assert!(!fixture.settings.exists());
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 2);
    assert!(matches!(owner.refresh(), Err(AuthorityFailure::Stale)));
}

#[test]
fn ordinary_private_connection_update_may_renew_only_in_the_same_root() {
    let fixture = Fixture::new();
    let owner = fixture.authority();
    let reviewed = owner.begin_review().unwrap();
    let next = fixture.root.join("connections-next.json");
    fs::write(&next, b"[]").unwrap();
    fs::set_permissions(&next, Permissions::from_mode(0o600)).unwrap();
    fs::rename(&next, &fixture.connections).unwrap();
    assert_eq!(
        owner.save(reviewed.revision, true),
        Ok(SaveOutcome::Saved { enabled: true })
    );
}

#[test]
fn physical_read_only_setting_is_not_replaced_by_explicit_save() {
    let fixture = Fixture::new();
    let owner = fixture.authority();
    fs::write(&fixture.settings, b"{}").unwrap();
    fs::set_permissions(&fixture.settings, Permissions::from_mode(0o400)).unwrap();
    let before = fs::metadata(&fixture.settings).unwrap();
    let review = owner.begin_review().unwrap();
    assert_eq!(
        owner.save(review.revision, true),
        Err(AuthorityFailure::Persistence)
    );
    assert_eq!(
        owner.save(review.revision, true),
        Err(AuthorityFailure::Stale)
    );
    assert_eq!(fs::metadata(&fixture.settings).unwrap().ino(), before.ino());
    assert_eq!(fs::read(&fixture.settings).unwrap(), b"{}");
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 2);
}
