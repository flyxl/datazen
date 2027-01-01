use super::*;

fn temp_dir(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("datazen-rune-secrets-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_backend_mapping_is_the_desktops_ladder() {
    assert_eq!(backend_from_env_value(Some("file")), KeyBackend::File);
    assert_eq!(backend_from_env_value(Some("keyring")), KeyBackend::Keyring);
    assert_eq!(backend_from_env_value(None), KeyBackend::Keyring);
    assert_eq!(
        backend_from_env_value(Some("nonsense")),
        KeyBackend::Keyring
    );
}

#[test]
fn the_file_backend_round_trips_and_restricts_the_file() {
    let dir = temp_dir("file-backend");
    let key = load_or_create_master_key(&dir, KeyBackend::File).unwrap();
    assert_eq!(key.len(), 32);
    // The same key comes back on the next load.
    assert!(load_or_create_master_key(&dir, KeyBackend::File).unwrap() == key);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(key_file_path(&dir))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "the key file is owner-only");
    }
}

#[test]
fn an_empty_keychain_cannot_silently_replace_a_missing_key_or_opt_in_to_a_file() {
    use keyring::v1::Error;
    let dir = tempfile::tempdir().unwrap();
    let missing = resolve_keyring_key(dir.path(), Err(Error::NoEntry), false, |_| {
        panic!("an existing protected store must not create a key")
    });
    assert!(missing.is_err());
    let unwritable = resolve_keyring_key(dir.path(), Err(Error::NoEntry), true, |_| {
        Err(Error::NoDefaultStore)
    });
    assert!(unwritable.is_err());
    assert!(!key_file_path(dir.path()).exists());

    // An actual rescue file survives a failed keychain write or a conflicting key.
    let original = load_from_file(dir.path(), true).unwrap();
    let rescued = resolve_keyring_key(dir.path(), Err(Error::NoEntry), false, |_| {
        Err(Error::NoDefaultStore)
    })
    .unwrap();
    assert!(rescued == original);
    let different = generate_key();
    let loaded = resolve_keyring_key(dir.path(), Ok(encode_key_b64(&different)), false, |_| {
        panic!("the keychain already has a key")
    })
    .unwrap();
    assert!(loaded == different);
    assert!(read_key_file(dir.path()).unwrap() == Some(original));
}

#[test]
fn a_keyring_that_cannot_be_reached_fails_closed_without_a_legacy_key() {
    let dir = temp_dir("keyring-closed");
    let error = unavailable_keyring(&dir, false)
        .err()
        .expect("missing key must be reported");
    assert!(
        error.contains("DATAZEN_NATIVE_KEYRING=file"),
        "the sentence names the escape hatch: {error}"
    );
    assert!(!key_file_path(&dir).exists(), "no key file appeared");

    // The legacy .key file is the escape hatch: with one, the keyring
    // backend loads it.
    let key = load_or_create_master_key(&dir, KeyBackend::File).unwrap();
    let rescued = unavailable_keyring(&dir, false).unwrap();
    assert!(
        rescued == key,
        "the legacy key file answers when the keyring cannot"
    );
}
