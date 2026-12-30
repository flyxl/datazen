//! Private explicit General-entry refresh mailbox. No caller is installed yet.
//! The worker owns one approved anchor; never a UI object, a new profile path,
//! a settings writer, or the legacy cached custom locale.

use super::{LiveAdapter, NativeLocaleObserver, ProfileAnchor};
use datazen_ui_api::{BuiltinLanguage, LanguagePackMessages};
use std::{
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
};

#[derive(Clone)]
pub(in crate::live) struct GeneralOwner(Arc<()>);

impl GeneralOwner {
    pub(in crate::live) fn new() -> Self {
        Self(Arc::new(()))
    }

    fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
pub(in crate::live) struct GeneralRequest {
    owner: GeneralOwner,
    binding: Arc<()>,
    serial: u64,
}

impl GeneralRequest {
    fn same(&self, other: &Self) -> bool {
        self.serial == other.serial
            && self.owner.same(&other.owner)
            && Arc::ptr_eq(&self.binding, &other.binding)
    }
}

pub(in crate::live) enum GeneralDelivery {
    Snapshot {
        builtin: BuiltinLanguage,
        custom: Option<Arc<LanguagePackMessages>>,
    },
    // Terminal until a fresh, independently approved owner is built.
    Retired {
        builtin: BuiltinLanguage,
    },
}

#[derive(Default)]
struct State {
    latest: Option<GeneralRequest>,
    pending: Option<GeneralRequest>,
    reply: Option<GeneralDelivery>,
    retired: bool,
    closed: bool,
}

#[derive(Default)]
struct Mailbox {
    state: Mutex<State>,
    changed: Condvar,
}

/// At most one in-flight observation, one replaceable pending generation,
/// and one unread result. Sending/polling only touches the in-memory mailbox.
pub(in crate::live) struct GeneralLocaleWorker {
    mailbox: Arc<Mailbox>,
    thread: JoinHandle<()>,
    binding: Arc<()>,
    serial: u64,
}

impl GeneralLocaleWorker {
    pub(in crate::live) fn launch(adapter: &LiveAdapter, anchor: &ProfileAnchor) -> Option<Self> {
        Self::launch_inner(adapter, anchor, |_| {})
    }

    fn launch_inner(
        adapter: &LiveAdapter,
        anchor: &ProfileAnchor,
        after_read: impl FnMut(&GeneralRequest) + Send + 'static,
    ) -> Option<Self> {
        let observer = NativeLocaleObserver::new(anchor.try_clone_current()?);
        if !observer.matches_adapter(adapter) {
            return None;
        }
        let mailbox = Arc::new(Mailbox::default());
        let owned = Arc::clone(&mailbox);
        let thread = thread::Builder::new()
            .name("native-general-locale".into())
            .spawn(move || run(owned, observer, after_read))
            .ok()?;
        Some(Self {
            mailbox,
            thread,
            binding: Arc::new(()),
            serial: 0,
        })
    }

    pub(in crate::live) fn request(&mut self, owner: &GeneralOwner) -> Option<GeneralRequest> {
        let mut state = self.mailbox.state.lock().ok()?;
        if state.retired || state.closed || self.thread.is_finished() {
            return None;
        }
        self.serial = self.serial.checked_add(1)?;
        let request = GeneralRequest {
            owner: owner.clone(),
            binding: Arc::clone(&self.binding),
            serial: self.serial,
        };
        state.latest = Some(request.clone());
        state.pending = Some(request.clone());
        state.reply = None;
        self.mailbox.changed.notify_one();
        Some(request)
    }

    pub(in crate::live) fn leave(&self, owner: &GeneralOwner) {
        if let Ok(mut state) = self.mailbox.state.lock() {
            if state
                .latest
                .as_ref()
                .is_some_and(|request| request.owner.same(owner))
            {
                state.latest = None;
                state.pending = None;
                state.reply = None;
                self.mailbox.changed.notify_all();
            }
        }
    }

    pub(in crate::live) fn take(&self, request: &GeneralRequest) -> Option<GeneralDelivery> {
        let mut state = self.mailbox.state.lock().ok()?;
        if !state
            .latest
            .as_ref()
            .is_some_and(|latest| latest.same(request))
        {
            return None;
        }
        state.reply.take()
    }
}

impl Drop for GeneralLocaleWorker {
    fn drop(&mut self) {
        if let Ok(mut state) = self.mailbox.state.lock() {
            state.closed = true;
            state.latest = None;
            state.pending = None;
            state.reply = None;
            self.mailbox.changed.notify_all();
        }
        // Do not block a window teardown on I/O. A read already in flight
        // owns only the old anchor and cannot deliver after closure.
    }
}

fn run(
    mailbox: Arc<Mailbox>,
    mut observer: NativeLocaleObserver,
    mut after_read: impl FnMut(&GeneralRequest),
) {
    loop {
        let request = {
            let Ok(state) = mailbox.state.lock() else {
                return;
            };
            let Ok(mut state) = mailbox.changed.wait_while(state, |state| {
                !state.closed && !state.retired && state.pending.is_none()
            }) else {
                return;
            };
            if state.closed || state.retired {
                return;
            }
            let Some(request) = state.pending.take() else {
                return;
            };
            request
        };
        let observed = observer.observe_bound();
        after_read(&request);
        let anchor_current = observed.is_ok() && observer.authority.is_current();
        let Ok(mut state) = mailbox.state.lock() else {
            return;
        };
        if state.closed {
            return;
        }
        if !anchor_current {
            // Even an abandoned in-flight request can discover that this
            // worker's launch authority is gone. Never re-pin on that thread.
            observer.adopt(None);
            state.retired = true;
            state.pending = None;
            let (builtin, _) = observer.snapshot();
            state.reply = state
                .latest
                .as_ref()
                .map(|_| GeneralDelivery::Retired { builtin });
            mailbox.changed.notify_all();
            return;
        }
        if state
            .latest
            .as_ref()
            .is_some_and(|latest| latest.same(&request))
        {
            observer.adopt(observed.ok().flatten());
            let (builtin, custom) = observer.snapshot();
            state.reply = Some(GeneralDelivery::Snapshot {
                builtin,
                custom: custom.cloned(),
            });
            mailbox.changed.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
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
}
