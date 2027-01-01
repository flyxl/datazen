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
mod tests;
