use super::*;

fn t(key: &str, _: &[(&str, String)]) -> String {
    format!("T:{key}")
}

#[test]
fn endpoints_literals_are_pinned() {
    assert_eq!(PATH_TEST_ID, "data-sync-path");
    assert_eq!(EXPERIMENTAL_HINT_KEY, "common.experimentalPairHint");
    assert_eq!(EXPERIMENTAL_PAIR_KEY, "common.experimentalPair");
    assert_eq!(PATH_DIRECT_KEY, "sync.pathDirect");
    assert_eq!(PATH_IR_KEY, "sync.pathIr");
    assert_eq!(USE_TRANSFER_HINT_KEY, "sync.useTransferHint");
    assert_eq!(SyncPairingPath::Direct.as_str(), "direct");
    assert_eq!(SyncPairingPath::Ir.as_str(), "ir");
    assert_eq!(SyncPairingPath::Unsupported.as_str(), "unsupported");
}

#[test]
fn no_active_pairing_produces_no_note() {
    assert_eq!(resolve_action_note(None, false, &t), None);
    assert_eq!(resolve_action_note(None, true, &t), None);
}

#[test]
fn supported_pairings_choose_direct_or_ir_labels() {
    let direct = ActivePairing {
        supported: true,
        path: SyncPairingPath::Direct,
    };
    let note = match resolve_action_note(Some(&direct), false, &t) {
        Some(value) => value,
        None => panic!("direct pairing must produce a note"),
    };
    assert_eq!(note.test_id, "data-sync-path");
    assert_eq!(note.title, None);
    assert_eq!(note.text, "T:sync.pathDirect");
    assert_eq!(note.class, SUPPORTED_CLASS);

    let ir = ActivePairing {
        supported: true,
        path: SyncPairingPath::Ir,
    };
    let note = match resolve_action_note(Some(&ir), false, &t) {
        Some(value) => value,
        None => panic!("ir pairing must produce a note"),
    };
    assert_eq!(note.text, "T:sync.pathIr");
}

#[test]
fn the_experimental_flag_overrides_the_note_and_adds_a_title() {
    let direct = ActivePairing {
        supported: true,
        path: SyncPairingPath::Direct,
    };
    let note = match resolve_action_note(Some(&direct), true, &t) {
        Some(value) => value,
        None => panic!("experimental pairing must produce a note"),
    };
    assert_eq!(note.text, "T:common.experimentalPair");
    assert_eq!(note.title.as_deref(), Some("T:common.experimentalPairHint"));
    assert_eq!(note.class, SUPPORTED_CLASS);

    let unsupported = ActivePairing {
        supported: false,
        path: SyncPairingPath::Ir,
    };
    let note = match resolve_action_note(Some(&unsupported), true, &t) {
        Some(value) => value,
        None => panic!("unsupported pairing must produce a note"),
    };
    assert_eq!(note.text, "T:sync.useTransferHint");
    assert_eq!(note.title.as_deref(), Some("T:common.experimentalPairHint"));
    assert_eq!(note.class, UNSUPPORTED_CLASS);
}

#[test]
fn real_endpoint_note_keeps_the_existing_root_shape() {
    let active = crate::ActivePairing {
        supported: true,
        path: crate::SyncPairingPath::Direct,
    };
    let note: crate::ActionNote = crate::resolve_action_note(Some(&active), false, &t).unwrap();
    assert_eq!(note.test_id, crate::PATH_TEST_ID);
    assert_eq!(note.class, crate::SUPPORTED_CLASS);
    assert_eq!(note.text, "T:sync.pathDirect");
    assert_eq!(note.title, None);
}
