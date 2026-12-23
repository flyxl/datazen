use super::*;
use std::{fs, path::PathBuf};
use tempfile::TempDir;

fn profile() -> (TempDir, PathBuf, FileSettingsRepository) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let repo = FileSettingsRepository::open(&path);
    (dir, path, repo)
}

fn renderer(entry: &str) -> String {
    format!(
        r#"{{"valuePresentation":{{"version":1,"renderers":{{"datazen.timestamp":{entry}}}}}}}"#
    )
}

fn enabled(options: &str) -> String {
    renderer(&format!(r#"{{"enabled":true,"options":{options}}}"#))
}

#[test]
fn fresh_reads_and_off_save_do_not_create_anything_but_explicit_enable_does() {
    let (dir, path, repo) = profile();
    let off = repo.time_display_preference().unwrap();
    assert!(!off.enabled());
    assert!(!repo
        .compare_and_set_time_display(&off, false)
        .unwrap()
        .enabled());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);

    assert!(repo
        .compare_and_set_time_display(&off, true)
        .unwrap()
        .enabled());
    let text = fs::read_to_string(&path).unwrap();
    assert_eq!(text, enabled(OPTIONS));
    let reopened = FileSettingsRepository::open(&path);
    assert!(reopened.time_display_preference().unwrap().enabled());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn explicit_toggle_preserves_every_byte_outside_the_owned_boolean() {
    let (dir, path, repo) = profile();
    let before = r#"{
      "future":{"duplicate":1e1000,"duplicate":"\u0061"},
      "future":"duplicate root siblings are deliberately preserved",
      "ui":{"rowNumbers":true},"dataBrowsing":{"gridShowRowNumbers":false},
      "valuePresentation":{"future":{"n":-0.0012300},
        "rules":[ ],"columnOverrides":{ },"version":1.0,"renderers":{
          "other":{"enabled":true,"enabled":false},
          "datazen.timestamp":{
            "options":{"displayTimeZone":{"kind":"utc"},"format":"iso","interpretation":{"kind":"native"}},
            "unknown":"opaque","unknown":"keep duplicate renderer sibling",
            "\u0065nabled" : true
          }
        }
      }
    } "#;
    fs::write(&path, before).unwrap();
    // The old repository's predictable staging name remains untouched.
    let legacy_temp = dir.path().join("settings.json.tmp");
    fs::write(&legacy_temp, "do-not-touch").unwrap();
    let on = repo.time_display_preference().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    assert!(repo
        .compare_and_set_time_display(&on, true)
        .unwrap()
        .enabled());
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    let off = repo.compare_and_set_time_display(&on, false).unwrap();
    let after = before.replace(r#""\u0065nabled" : true"#, r#""\u0065nabled" : false"#);
    assert_eq!(fs::read_to_string(&path).unwrap(), after);
    assert_eq!(fs::read_to_string(&legacy_temp).unwrap(), "do-not-touch");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    assert!(!off.enabled());
    assert!(repo
        .compare_and_set_time_display(&off, true)
        .unwrap()
        .enabled());
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn adds_only_at_the_lowest_missing_namespace_without_normalizing_siblings() {
    let (_dir, path, repo) = profile();
    let entry = format!(r#""{TIMESTAMP}":{{"enabled":true,"options":{OPTIONS}}}"#);
    for (before, after) in [
        (
            "  { \"keep\":1e+009 }\n\t",
            format!(
                "  {{ \"keep\":1e+009 ,\"valuePresentation\":{{\"version\":1,\"renderers\":{{{entry}}}}}}}\n\t"
            ),
        ),
        (
            r#"{"valuePresentation":{"version":1,"renderers":{   },"ext":0}}"#,
            format!(
                r#"{{"valuePresentation":{{"version":1,"renderers":{{   {entry}}},"ext":0}}}}"#
            ),
        ),
        (
            r#"{"valuePresentation":{"version":1,"renderers":{"other" : "untouched" }}}"#,
            format!(
                r#"{{"valuePresentation":{{"version":1,"renderers":{{"other" : "untouched" ,{entry}}}}}}}"#
            ),
        ),
    ] {
        fs::write(&path, before).unwrap();
        let off = repo.time_display_preference().unwrap();
        assert!(!off.enabled());
        assert!(
            repo.compare_and_set_time_display(&off, true)
                .unwrap()
                .enabled()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), after);
    }
}

#[test]
fn rejects_malformed_future_and_ambiguous_documents_without_write() {
    let (dir, path, repo) = profile();
    let expected = repo.time_display_preference().unwrap();
    let options = OPTIONS;
    let iso_utc = OPTIONS.replace("local", "utc");
    let malformed = [
        (" ".into(), TimeDisplayRefusal::Malformed),
        ("[]".into(), TimeDisplayRefusal::Malformed),
        ("{} {} ".into(), TimeDisplayRefusal::Malformed),
        (r#"{"valuePresentation":null}"#.into(), TimeDisplayRefusal::Malformed),
        (r#"{"valuePresentation":{"renderers":{}}}"#.into(), TimeDisplayRefusal::Malformed),
        (r#"{"valuePresentation":{"version":1,"renderers":[]}}"#.into(), TimeDisplayRefusal::Malformed),
        (r#"{"valuePresentation":{"version":2,"renderers":{}}}"#.into(), TimeDisplayRefusal::Unsupported),
        (r#"{"valuePresentation":{"version":1,"renderers":{},"rules":{}}}"#.into(), TimeDisplayRefusal::Malformed),
        (r#"{"valuePresentation":{"version":1,"renderers":{},"columnOverrides":[]}}"#.into(), TimeDisplayRefusal::Malformed),
        (r#"{"valuePresentation":{},"value\u0050resentation":{}}"#.into(), TimeDisplayRefusal::Ambiguous),
        (r#"{"valuePresentation":{"version":1,"versio\u006e":1,"renderers":{}}}"#.into(), TimeDisplayRefusal::Ambiguous),
        (r#"{"valuePresentation":{"version":1,"renderers":{},"renderers":{}}}"#.into(), TimeDisplayRefusal::Ambiguous),
        (r#"{"valuePresentation":{"version":1,"renderers":{},"rules":[],"rules":[]}}"#.into(), TimeDisplayRefusal::Ambiguous),
        (r#"{"valuePresentation":{"version":1,"renderers":{},"columnOverrides":{},"columnOverrides":{}}}"#.into(), TimeDisplayRefusal::Ambiguous),
        (r#"{"valuePresentation":{"version":1,"renderers":{"datazen.timestamp":{},"datazen\u002etimestamp":{}}}}"#.into(), TimeDisplayRefusal::Ambiguous),
        (renderer(&format!(r#"{{"enabled":false,"enabled":true,"options":{options}}}"#)), TimeDisplayRefusal::Ambiguous),
        (renderer(&format!(r#"{{"enabled":"true","options":{options}}}"#)), TimeDisplayRefusal::Malformed),
        (renderer(&format!(r#"{{"enabled":true,"options":{iso_utc},"options":{options}}}"#)), TimeDisplayRefusal::Ambiguous),
        (enabled(&OPTIONS.replace(r#""format":"iso""#, r#""format":"locale","forma\u0074":"iso""#)), TimeDisplayRefusal::Ambiguous),
        (enabled(&OPTIONS.replace(r#""kind":"local""#, r#""kind":"utc","kind":"local""#)), TimeDisplayRefusal::Ambiguous),
        (enabled(&OPTIONS.replace(r#""kind":"native""#, r#""kind":"text","kind":"native""#)), TimeDisplayRefusal::Ambiguous),
    ];
    for (bytes, refusal) in malformed {
        fs::write(&path, &bytes).unwrap();
        assert_eq!(
            repo.time_display_preference().err(),
            Some(refusal),
            "{bytes}"
        );
        assert_eq!(
            repo.compare_and_set_time_display(&expected, true).err(),
            Some(refusal),
            "{bytes}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), bytes);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

#[test]
fn refuses_precedence_and_options_that_native_cannot_honor() {
    let (_dir, path, repo) = profile();
    let expected = repo.time_display_preference().unwrap();
    let unsupported = [
        enabled(&OPTIONS.replace(r#""iso""#, r#""iso-tz""#)),
        enabled(&OPTIONS.replace(r#""kind":"native""#, r#""kind":"unix","unit":"seconds""#)),
        enabled(&OPTIONS.replace(
            r#""kind":"local""#,
            r#""kind":"iana","name":"Asia/Shanghai""#,
        )),
        enabled(&OPTIONS.replace(
            r#""format":"iso""#,
            r#""format":"iso","sourceTimeZone":{"kind":"utc"}"#,
        )),
        enabled(&OPTIONS.replace(
            r#""format":"iso""#,
            r#""format":"iso","sourceTimeZone":null"#,
        )),
        enabled(&OPTIONS.replace(r#""format":"iso""#, r#""format":"iso","unknown":0"#)),
        enabled(OPTIONS).replace(r#""version":1"#, r#""version":1,"rules":[{"opaque":true}]"#),
        enabled(OPTIONS).replace(
            r#""version":1"#,
            r#""version":1,"columnOverrides":{"some-id":{"mode":"raw"}}"#,
        ),
        enabled(OPTIONS)
            .replace(
                r#""version":1"#,
                r#""version":1,"columnOverrides":{"some-id":{"mode":"custom"}}"#,
            )
            .replace(r#""enabled":true"#, r#""enabled":false"#),
    ];
    for bytes in unsupported {
        fs::write(&path, &bytes).unwrap();
        assert_eq!(
            repo.time_display_preference().err(),
            Some(TimeDisplayRefusal::Unsupported),
            "{bytes}"
        );
        assert_eq!(
            repo.compare_and_set_time_display(&expected, true).err(),
            Some(TimeDisplayRefusal::Unsupported),
            "{bytes}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), bytes);
    }
}

#[test]
fn rejects_stale_or_cross_profile_review_even_if_requested_value_already_matches() {
    let (_dir, path, repo) = profile();
    let (_other_dir, other_path, other) = profile();
    fs::write(&path, enabled(OPTIONS)).unwrap();
    let reviewed = repo.time_display_preference().unwrap();

    let changed = enabled(&OPTIONS.replace("local", "utc"));
    fs::write(&path, &changed).unwrap();
    assert_eq!(
        repo.compare_and_set_time_display(&reviewed, true).err(),
        Some(TimeDisplayRefusal::Stale)
    );
    assert_eq!(
        repo.compare_and_set_time_display(&reviewed, false).err(),
        Some(TimeDisplayRefusal::Stale)
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), changed);

    fs::write(&other_path, enabled(OPTIONS)).unwrap();
    assert_eq!(
        other.compare_and_set_time_display(&reviewed, false).err(),
        Some(TimeDisplayRefusal::Stale)
    );
    assert_eq!(fs::read_to_string(&other_path).unwrap(), enabled(OPTIONS));
}

#[test]
fn unrelated_change_after_review_merges_with_the_latest_document() {
    let (_dir, path, a) = profile();
    let before = enabled(OPTIONS);
    fs::write(&path, &before).unwrap();
    let reviewed = a.time_display_preference().unwrap();
    let latest = before.replacen('{', r#"{"anythingElse" : -0.00e+399,"ui":{"rows":25},"#, 1);
    fs::write(&path, &latest).unwrap();
    let b = FileSettingsRepository::open(&path);
    assert!(!b
        .compare_and_set_time_display(&reviewed, false)
        .unwrap()
        .enabled());
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        latest.replace("true", "false")
    );
}

#[test]
fn missing_profile_is_not_created_and_no_clobber_protects_a_new_store() {
    let (dir, path, repo) = profile();
    let missing = dir.path().join("absent-profile");
    let target = FileSettingsRepository::open(&missing.join("settings.json"));
    assert_eq!(
        target.time_display_preference().err(),
        Some(TimeDisplayRefusal::Unavailable)
    );
    assert!(!missing.exists());

    let profile = Profile::open(&path).unwrap();
    let original = profile.read().unwrap();
    let off = repo.time_display_preference().unwrap();
    fs::write(&path, r#"{"unrelated":"appeared"}"#).unwrap();
    assert_eq!(
        profile.publish(&original, &enabled(OPTIONS)),
        Err(TimeDisplayRefusal::Stale)
    );
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        r#"{"unrelated":"appeared"}"#
    );
    assert!(repo
        .compare_and_set_time_display(&off, true)
        .unwrap()
        .enabled());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn refuses_symbolic_links_and_no_stage_touches_the_target() {
    let (dir, path, repo) = profile();
    let before = repo.time_display_preference().unwrap();
    let elsewhere = dir.path().join("elsewhere");
    fs::write(&elsewhere, "{}").unwrap();
    std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
    assert_eq!(
        repo.time_display_preference().err(),
        Some(TimeDisplayRefusal::Unavailable)
    );
    assert_eq!(
        repo.compare_and_set_time_display(&before, true).err(),
        Some(TimeDisplayRefusal::Unavailable)
    );
    assert!(fs::symlink_metadata(&path).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "{}");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn separately_opened_repositories_cannot_both_commit_the_same_review() {
    let (_dir, path, repo) = profile();
    let before = enabled(OPTIONS).replace("true", "false");
    fs::write(&path, before).unwrap();
    let start = std::sync::Barrier::new(2);
    let successes = std::thread::scope(|threads| {
        let handles: Vec<_> = (0..2)
            .map(|_| {
                threads.spawn(|| {
                    let repository = FileSettingsRepository::open(&path);
                    let reviewed = repository.time_display_preference().unwrap();
                    assert!(!reviewed.enabled());
                    start.wait();
                    match repository.compare_and_set_time_display(&reviewed, true) {
                        Ok(value) => {
                            assert!(value.enabled());
                            1
                        }
                        Err(TimeDisplayRefusal::Stale) => 0,
                        Err(error) => panic!("unexpected refusal: {error:?}"),
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .sum::<usize>()
    });
    assert_eq!(successes, 1);
    assert!(repo.time_display_preference().unwrap().enabled());
    assert_eq!(fs::read_to_string(&path).unwrap(), enabled(OPTIONS));
}

#[cfg(unix)]
#[test]
fn existing_no_op_does_not_replace_the_file() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let (_dir, path, repo) = profile();
    let unchanged = r#"{"other":0,"valuePresentation":{"version":1,"renderers":{}}}"#;
    fs::write(&path, unchanged).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    let off = repo.time_display_preference().unwrap();
    let before = fs::metadata(&path).unwrap();
    assert!(!repo
        .compare_and_set_time_display(&off, false)
        .unwrap()
        .enabled());
    let after = fs::metadata(&path).unwrap();
    assert_eq!((before.dev(), before.ino()), (after.dev(), after.ino()));
    assert_eq!(fs::read_to_string(&path).unwrap(), unchanged);
    assert!(repo
        .compare_and_set_time_display(&off, true)
        .unwrap()
        .enabled());
    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o640);
}

#[test]
fn fifo_and_hardlink_cannot_become_settings_content() {
    use rustix::fs::{mkfifoat, Mode, CWD};
    let (dir, path, repo) = profile();
    let reviewed = repo.time_display_preference().unwrap();
    mkfifoat(CWD, &path, Mode::RUSR | Mode::WUSR).unwrap();
    assert_eq!(
        repo.time_display_preference().err(),
        Some(TimeDisplayRefusal::Unavailable)
    );
    assert_eq!(
        repo.compare_and_set_time_display(&reviewed, true).err(),
        Some(TimeDisplayRefusal::Unavailable)
    );
    fs::remove_file(&path).unwrap();
    let aliased = dir.path().join("unowned-name");
    fs::write(&aliased, "{}").unwrap();
    fs::hard_link(&aliased, &path).unwrap();
    assert_eq!(
        repo.time_display_preference().err(),
        Some(TimeDisplayRefusal::Unavailable)
    );
    assert_eq!(
        repo.compare_and_set_time_display(&reviewed, true).err(),
        Some(TimeDisplayRefusal::Unavailable)
    );
    assert_eq!(fs::read_to_string(&aliased).unwrap(), "{}");
}

#[test]
fn same_path_replacement_profile_does_not_inherit_the_review_or_receive_a_write() {
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("profile");
    let moved = root.path().join("replaced");
    fs::create_dir(&first).unwrap();
    let path = first.join("settings.json");
    let repo = FileSettingsRepository::open(&path);
    fs::write(&path, enabled(OPTIONS)).unwrap();
    let reviewed = repo.time_display_preference().unwrap();
    let pinned = Profile::open(&path).unwrap();
    let observed = pinned.read().unwrap();

    fs::rename(&first, &moved).unwrap();
    fs::create_dir(&first).unwrap();
    fs::write(&path, enabled(OPTIONS)).unwrap();
    assert_eq!(
        repo.compare_and_set_time_display(&reviewed, false).err(),
        Some(TimeDisplayRefusal::Stale)
    );
    assert_eq!(
        pinned.publish(&observed, "{}"),
        Err(TimeDisplayRefusal::Stale)
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), enabled(OPTIONS));
    assert_eq!(
        fs::read_to_string(moved.join("settings.json")).unwrap(),
        enabled(OPTIONS)
    );
}

#[test]
fn final_recheck_refuses_replacement_leaf_even_if_bytes_match() {
    let (dir, path, _repo) = profile();
    let profile = Profile::open(&path).unwrap();
    fs::write(&path, "{}").unwrap();
    let observed = profile.read().unwrap();
    let replacement = dir.path().join("independent-writer-stage");
    fs::write(&replacement, "{}").unwrap();
    let outcome = profile.publish_with_race(&observed, &enabled(OPTIONS), || {
        fs::rename(&replacement, &path).unwrap();
    });
    assert_eq!(outcome, Err(TimeDisplayRefusal::Stale));
    assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn committed_epoch_retires_on_off_invalid_profile_or_effective_options_change() {
    let (_dir, path, repo) = profile();
    let off = repo.time_display_preference().unwrap();
    let mut epoch = TimeDisplayEpoch::default();
    epoch.observe(Ok(&off));
    assert!(epoch.lease().is_none());

    let first = repo.compare_and_set_time_display(&off, true).unwrap();
    epoch.observe(Ok(&first));
    let old = epoch.lease().unwrap();
    let noop = repo.compare_and_set_time_display(&first, true).unwrap();
    epoch.observe(Ok(&noop));
    assert!(epoch.owns(&old));

    let off = repo.compare_and_set_time_display(&noop, false).unwrap();
    epoch.observe(Ok(&off));
    assert!(!epoch.owns(&old));
    let second = repo.compare_and_set_time_display(&off, true).unwrap();
    assert_eq!(first.entry, second.entry);
    epoch.observe(Ok(&second));
    assert!(!epoch.owns(&old));
    let live = epoch.lease().unwrap();

    fs::write(&path, "not JSON").unwrap();
    let invalid = repo.time_display_preference();
    epoch.observe(invalid.as_ref().map_err(|error| *error));
    assert!(epoch.lease().is_none());
    fs::write(&path, enabled(OPTIONS)).unwrap();
    let restored = repo.time_display_preference().unwrap();
    epoch.observe(Ok(&restored));
    assert!(!epoch.owns(&live));

    let (_other_dir, other_path, other) = profile();
    fs::write(&other_path, enabled(OPTIONS)).unwrap();
    let restored_lease = epoch.lease().unwrap();
    epoch.observe(
        other
            .time_display_preference()
            .as_ref()
            .map_err(|error| *error),
    );
    assert!(!epoch.owns(&restored_lease));
    let current = epoch.lease().unwrap();
    fs::write(&other_path, enabled(&OPTIONS.replace("local", "utc"))).unwrap();
    epoch.observe(
        other
            .time_display_preference()
            .as_ref()
            .map_err(|error| *error),
    );
    assert!(!epoch.owns(&current));
}

#[test]
fn rejects_linked_ancestors_and_does_not_redirect_a_prepared_stage() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("profile");
    let moved = root.path().join("replaced");
    let replacement = root.path().join("other");
    fs::create_dir(&first).unwrap();
    fs::create_dir(&replacement).unwrap();
    let path = first.join("settings.json");
    fs::write(&path, "{}").unwrap();
    fs::write(replacement.join("settings.json"), r#"{"kept":1}"#).unwrap();
    let pinned = Profile::open(&path).unwrap();
    let observed = pinned.read().unwrap();
    let outcome = pinned.publish_with_race(&observed, &enabled(OPTIONS), || {
        fs::rename(&first, &moved).unwrap();
        symlink(&replacement, &first).unwrap();
    });
    assert_eq!(outcome, Err(TimeDisplayRefusal::Stale));
    assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"kept":1}"#);
    assert_eq!(
        fs::read_to_string(moved.join("settings.json")).unwrap(),
        "{}"
    );
    assert_eq!(fs::read_dir(&moved).unwrap().count(), 1);
    let repo = FileSettingsRepository::open(&path);
    assert_eq!(
        repo.time_display_preference().err(),
        Some(TimeDisplayRefusal::Unavailable)
    );
}
