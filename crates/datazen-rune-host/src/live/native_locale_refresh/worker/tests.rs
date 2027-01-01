use super::super::tests::{identity, Fixture};
use super::*;
use datazen_ui_api::{ports::LocalizationPort, DesktopAdapter};
use std::{fs, sync::mpsc, time::Duration};

const TIMEOUT: Duration = Duration::from_secs(10);

fn wait_take(worker: &GeneralLocaleWorker, request: &GeneralRequest) -> GeneralDelivery {
    let state = worker.mailbox.state.lock().unwrap();
    let (state, result) = worker
        .mailbox
        .changed
        .wait_timeout_while(state, TIMEOUT, |state| {
            state
                .latest
                .as_ref()
                .is_some_and(|latest| latest.same(request))
                && state.reply.is_none()
        })
        .unwrap();
    assert!(
        !result.timed_out(),
        "latest locale observation did not return"
    );
    drop(state);
    worker
        .take(request)
        .expect("one delivery for the still-mounted request")
}

#[test]
fn native_general_locale_worker_coalesces_and_retires_a_real_profile_without_rebinding() {
    let fixture = Fixture::new();
    // Two real adapters: the writer only mutates the synthetic profile;
    // the reader's old stock cache remains untouched by the worker.
    let a = fixture.adapter();
    let mut b = fixture.adapter();
    b.select_native_custom_language(Some("ja")).unwrap();
    let anchor = fixture.anchor();
    let (seen, observations) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let mut first = true;
    let mut worker = GeneralLocaleWorker::launch_inner(&a, &anchor, move |request| {
        seen.send(request.serial).unwrap();
        if first {
            first = false;
            wait.recv_timeout(TIMEOUT).unwrap();
        }
    })
    .unwrap();
    let owner = GeneralOwner::new();
    let older = worker.request(&owner).unwrap();
    assert_eq!(observations.recv_timeout(TIMEOUT).unwrap(), older.serial);
    // Old pack has already been observed by the blocked worker. Replace
    // only the test bytes without changing the code and display label.
    let bits = fixture.profile.join("language-packs/ja/core.json");
    fixture.replace(&bits, br#"{"common.ok":"other"}"#);

    let superseded = worker.request(&owner).unwrap();
    let reentered = GeneralOwner::new();
    let current = worker.request(&reentered).unwrap();
    worker.leave(&owner); // Old unmount cannot cancel the new General owner.
    assert!(worker.take(&older).is_none());
    assert!(worker.take(&superseded).is_none());

    release.send(()).unwrap();
    assert_eq!(observations.recv_timeout(TIMEOUT).unwrap(), current.serial);
    let GeneralDelivery::Snapshot {
        builtin: BuiltinLanguage::English,
        custom: Some(pack),
    } = wait_take(&worker, &current)
    else {
        panic!("latest verified snapshot required");
    };
    assert_eq!(pack.messages["common.ok"], "other");
    assert!(worker.take(&current).is_none());
    assert!(worker.take(&older).is_none());
    assert!(a.native_active_custom_language().is_none());

    // An ordinary same-bytes atomic connection-store edit replaces the
    // approved named inode. Refuse it without touching the new file.
    let store = fixture.profile.join("connections.json");
    fixture.replace(&store, &fs::read(&store).unwrap());
    let settings = fixture.profile.join("settings.json");
    let before = [identity(&store), identity(&settings), identity(&bits)];
    worker.leave(&reentered);
    assert!(worker.take(&current).is_none());
    let retired = worker.request(&GeneralOwner::new()).unwrap();
    assert_eq!(observations.recv_timeout(TIMEOUT).unwrap(), retired.serial);
    assert!(matches!(
        wait_take(&worker, &retired),
        GeneralDelivery::Retired {
            builtin: BuiltinLanguage::English
        }
    ));
    assert!(worker.request(&GeneralOwner::new()).is_none());
    assert!(GeneralLocaleWorker::launch(&a, &anchor).is_none());
    assert_eq!(
        [identity(&store), identity(&settings), identity(&bits)],
        before
    );
    assert!(observations.try_recv().is_err());
}

#[cfg(feature = "native-settings-locale-entry-witness")]
fn ready(adapter: &LiveAdapter) {
    let worker = adapter.general_locale_worker.as_ref().unwrap();
    let (_, _, request) = adapter.general_locale_request.as_ref().unwrap();
    let state = worker.mailbox.state.lock().unwrap();
    let (_state, elapsed) = worker
        .mailbox
        .changed
        .wait_timeout_while(state, TIMEOUT, |state| {
            state
                .latest
                .as_ref()
                .is_some_and(|latest| latest.same(request))
                && state.reply.is_none()
        })
        .unwrap();
    assert!(!elapsed.timed_out());
}

#[cfg(feature = "native-settings-locale-entry-witness")]
#[test]
fn native_general_locale_entry_port_binds_only_accepted_profile_and_routes_generation() {
    let fixture = Fixture::new();
    let mut writer = fixture.adapter();
    writer.select_native_custom_language(Some("ja")).unwrap();
    let mut reader = fixture.adapter();
    // Onboarding/override/demo-like callers have not been handed a
    // launch-approved anchor, so this port remains unavailable.
    assert!(!reader.begin_native_general_locale_entry(40));
    assert!(reader.poll_native_general_locale_entry().is_none());
    reader = reader.with_startup_diagnostics(fixture.anchor());
    assert!(reader.begin_native_general_locale_entry(41));
    assert!(reader.begin_native_general_locale_entry(42));
    reader.leave_native_general_locale_entry(41);
    ready(&reader);
    let result = reader.poll_native_general_locale_entry().unwrap();
    assert_eq!(result.generation, 42);
    assert_eq!(result.builtin, BuiltinLanguage::English);
    assert_eq!(result.custom.unwrap().messages["common.ok"], "first");
    assert!(reader.poll_native_general_locale_entry().is_none());
    reader.leave_native_general_locale_entry(42);

    let store = fixture.profile.join("connections.json");
    fixture.replace(&store, &fs::read(&store).unwrap());
    assert!(reader.begin_native_general_locale_entry(43));
    ready(&reader);
    let retired = reader.poll_native_general_locale_entry().unwrap();
    assert_eq!(retired.generation, 43);
    assert_eq!(retired.builtin, BuiltinLanguage::English);
    assert!(retired.custom.is_none());
    assert!(!reader.begin_native_general_locale_entry(44));
}

#[cfg(feature = "native-settings-locale-entry-witness")]
#[test]
fn native_general_locale_entry_port_discards_old_delivery_on_invalid_reattachment() {
    for foreign in [false, true] {
        let fixture = Fixture::new();
        let other = Fixture::new();
        let mut writer = fixture.adapter();
        writer.select_native_custom_language(Some("ja")).unwrap();
        let mut reader = fixture.adapter().with_startup_diagnostics(fixture.anchor());
        assert!(reader.begin_native_general_locale_entry(51));
        // First binding demonstrably has a reply; don't consume it.
        ready(&reader);
        let rejected = if foreign {
            other.anchor()
        } else {
            let expired = fixture.anchor();
            let store = fixture.profile.join("connections.json");
            fixture.replace(&store, &fs::read(&store).unwrap());
            expired
        };
        reader = reader.with_startup_diagnostics(rejected);
        assert!(reader.general_locale_request.is_none());
        assert!(reader.general_locale_worker.is_none());
        assert!(
            reader.poll_native_general_locale_entry().is_none(),
            "old ready result was retired"
        );
        assert!(
            !reader.begin_native_general_locale_entry(52),
            "no new ticket on rejected anchor"
        );
    }
}
