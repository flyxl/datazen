use super::*;

#[test]
fn verified_native_language_inventory_uses_only_isolated_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let packs = tmp.path().join("language-packs");
    assert_eq!(list(tmp.path()), Ok(Vec::new()));
    assert!(!packs.exists());
    let ja = packs.join("ja");
    fs::create_dir_all(&ja).unwrap();
    let manifest = br#"{"packVersion":1,"code":"ja","label":"Japanese","version":"1.2.3","author":"Fixture Author"}"#;
    let core = br#"{"common.ok":"OK"}"#;
    fs::write(ja.join("manifest.json"), manifest).unwrap();
    fs::write(ja.join("core.json"), core).unwrap();
    fs::write(ja.join("connection.json"), br#"{"common.ok":"Also OK"}"#).unwrap();
    assert_eq!(
        list(tmp.path()).unwrap(),
        vec![NativeInstalledLanguagePack {
            code: "ja".into(),
            label: "Japanese".into(),
            version: "1.2.3".into(),
            message_count: 2,
            author: Some("Fixture Author".into()),
            removal_revision: removal_revision(&ja, &fs::symlink_metadata(&ja).unwrap())
                .unwrap(),
        }]
    );
    assert_eq!(
        fs::read(ja.join("manifest.json")).unwrap(),
        manifest.to_vec()
    );
    assert_eq!(fs::read(ja.join("core.json")).unwrap(), core.to_vec());
    fs::write(ja.join("core.json"), br#"{"common.ok":[]}"#).unwrap();
    assert_eq!(list(tmp.path()), Err(Error::InvalidInstalledPack));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn reviewed_removal_rejects_replaced_content_and_keeps_other_packs() {
    let profile = tempfile::tempdir().unwrap();
    let catalog = profile.path().join("language-packs");
    let write =
        |code: &str| {
            let pack = catalog.join(code);
            fs::create_dir_all(&pack).unwrap();
            fs::write(pack.join("manifest.json"), format!(
            r#"{{"packVersion":1,"code":"{code}","label":"Fixture","version":"1.2.3"}}"#,
        )).unwrap();
            fs::write(pack.join("core.json"), br#"{"common.ok":"Old"}"#).unwrap();
            pack
        };
    let target = write("ja");
    let other = write("ko");
    let original = list(profile.path()).unwrap().remove(0);
    let moved = profile.path().join("previous.json");
    fs::rename(target.join("core.json"), &moved).unwrap();
    fs::write(target.join("core.json"), br#"{"common.ok":"New"}"#).unwrap();
    assert_eq!(
        remove(profile.path(), &original, || panic!(
            "stale review must not change settings"
        )),
        Err(RemoveError::StaleReview)
    );
    assert_eq!(
        fs::read(target.join("core.json")).unwrap(),
        br#"{"common.ok":"New"}"#
    );
    let current = list(profile.path()).unwrap().remove(0);
    assert_eq!(
        remove(profile.path(), &current, || Err(
            RemoveError::SettingsUnavailable
        )),
        Err(RemoveError::SettingsUnavailable)
    );
    assert!(target.is_dir());
    assert_eq!(remove(profile.path(), &current, || Ok(())), Ok(()));
    assert!(!target.exists());
    assert_eq!(
        fs::read(other.join("core.json")).unwrap(),
        br#"{"common.ok":"Old"}"#
    );
}
