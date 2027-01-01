use super::*;

fn saved_edit(
    password: NativeTunnelPassword,
    passphrase: NativeTunnelPassword,
) -> NativeSshEdit {
    NativeSshEdit {
        name: "SSH fixture".into(),
        target: NativeSshLegEdit {
            host: "127.0.0.1".into(),
            port: 22,
            username: "target".into(),
            auth: SshAuthMethod::Password,
            key_path: None,
            password,
            passphrase: NativeTunnelPassword::Clear,
        },
        jump: Some(NativeSshLegEdit {
            host: "localhost".into(),
            port: 2202,
            username: "jump".into(),
            auth: SshAuthMethod::PrivateKey,
            key_path: Some("/fixture/key".into()),
            password: NativeTunnelPassword::Clear,
            passphrase,
        }),
    }
}

#[test]
fn saved_ssh_password_and_jump_passphrase_are_encrypted_preserved_and_removed_explicitly() {
    let dir = tempfile::tempdir().unwrap();
    let store = super::super::tests::store(dir.path());
    let password = "fixture-target-credential";
    let passphrase = "fixture-jump-credential";
    let mut invalid = saved_edit(
        NativeTunnelPassword::Replace(password.into()),
        NativeTunnelPassword::Replace(passphrase.into()),
    );
    invalid.target.port = 0;
    assert_eq!(
        store.save_ssh(None, invalid, || panic!(
            "validation must precede key admission"
        )),
        Err(Error::InvalidDefinition),
    );
    assert!(!store.path.exists());
    store
        .save_ssh(
            None,
            saved_edit(
                NativeTunnelPassword::Replace(password.into()),
                NativeTunnelPassword::Replace(passphrase.into()),
            ),
            || true,
        )
        .unwrap();
    let id = store.summaries().unwrap().remove(0).id;
    let review = store.saved_ssh(&id).unwrap();
    assert!(review.target.password_configured);
    assert!(review.jump.as_ref().unwrap().passphrase_configured);
    let original = fs::read_to_string(&store.path).unwrap();
    assert!(!original.contains(password));
    assert!(!original.contains(passphrase));
    let rows: Vec<Value> = serde_json::from_str(&original).unwrap();
    let key = crate::secrets::load_master_key(dir.path(), store.keys, false).unwrap();
    let target = rows[0]["ssh"]["password"].as_str().unwrap();
    let jump = rows[0]["ssh"]["jump"]["passphrase"].as_str().unwrap();
    assert_eq!(decrypt_field(target, &key).unwrap(), password);
    assert_eq!(decrypt_field(jump, &key).unwrap(), passphrase);

    let mut edit = saved_edit(NativeTunnelPassword::Keep, NativeTunnelPassword::Keep);
    edit.target.port = 2222;
    store.save_ssh(Some(&review), edit, || false).unwrap();
    let current = fs::read(&store.path).unwrap();
    let rows: Vec<Value> = serde_json::from_slice(&current).unwrap();
    assert_eq!(rows[0]["ssh"]["password"], target);
    assert_eq!(rows[0]["ssh"]["jump"]["passphrase"], jump);
    assert!(store
        .save_ssh(
            Some(&review),
            saved_edit(NativeTunnelPassword::Keep, NativeTunnelPassword::Clear,),
            || false
        )
        .is_err());
    assert_eq!(fs::read(&store.path).unwrap(), current);

    let updated = store.saved_ssh(&id).unwrap();
    store
        .save_ssh(
            Some(&updated),
            saved_edit(NativeTunnelPassword::Keep, NativeTunnelPassword::Clear),
            || false,
        )
        .unwrap();
    assert!(
        !store
            .saved_ssh(&id)
            .unwrap()
            .jump
            .unwrap()
            .passphrase_configured
    );
}

#[test]
fn agent_tunnel_survives_reopen_and_rejects_stale_edits_and_other_auth() {
    let dir = tempfile::tempdir().unwrap();
    let store = super::super::tests::store(dir.path());
    let fields = NativeSshAgentFields {
        name: "First".into(),
        host: "localhost".into(),
        port: 22,
        username: "fixture".into(),
    };
    store.save_ssh_agent(None, fields.clone()).unwrap();
    let id = store.summaries().unwrap().remove(0).id;
    let reopened = super::super::tests::store(dir.path());
    let saved = reopened.ssh_agent(&id).unwrap();
    assert_eq!(saved.fields, fields);
    let edited = NativeSshAgentFields {
        name: "Updated".into(),
        ..fields.clone()
    };
    reopened
        .save_ssh_agent(Some(&saved), edited.clone())
        .unwrap();
    let snapshot = fs::read(&store.path).unwrap();
    assert!(store.save_ssh_agent(Some(&saved), fields).is_err());
    assert_eq!(fs::read(&store.path).unwrap(), snapshot);
    assert_eq!(store.ssh_agent(&id).unwrap().fields, edited);
    let mut rows: Vec<Value> = serde_json::from_slice(&snapshot).unwrap();
    rows[0]["ssh"]["authMethod"] = "password".into();
    fs::write(&store.path, serde_json::to_vec(&rows).unwrap()).unwrap();
    assert!(store.ssh_agent(&id).is_err());
}
