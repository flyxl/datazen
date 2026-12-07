//! Request ownership for a future Linux portal adapter. A portal request handle
//! means only that submission succeeded, never that the directory opened.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Owner {
    pub(crate) window: u64,
    pub(crate) profile_revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ticket {
    epoch: u64,
    owner: Owner,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Opened,
    Cancelled,
    Failed,
}

#[derive(Default)]
struct PendingOpen {
    epoch: u64,
    pending: Option<Ticket>,
}

impl PendingOpen {
    fn begin(&mut self, owner: Owner) -> Option<Ticket> {
        if self.pending.is_some() {
            return None;
        }
        self.epoch = self.epoch.checked_add(1)?;
        let ticket = Ticket { epoch: self.epoch, owner };
        self.pending = Some(ticket);
        Some(ticket)
    }

    // The caller must close the portal Request if it has its handle.
    fn retire(&mut self) -> Option<Ticket> {
        self.pending.take()
    }

    fn complete(&mut self, ticket: Ticket, owner: Owner, response: u32) -> Option<Outcome> {
        if self.pending != Some(ticket) {
            return None;
        }
        self.pending = None;
        if ticket.owner != owner {
            return None;
        }
        Some(match response {
            0 => Outcome::Opened,
            1 => Outcome::Cancelled,
            _ => Outcome::Failed,
        })
    }
}

#[test]
fn ignores_old_or_foreign_completion_without_consuming_new_request() {
    let mut state = PendingOpen::default();
    let owner = Owner { window: 1, profile_revision: 2 };
    let old = state.begin(owner).unwrap();
    assert!(state.begin(owner).is_none());
    assert_eq!(state.retire(), Some(old));
    let next = state.begin(owner).unwrap();
    assert_eq!(state.complete(old, owner, 0), None);
    assert_eq!(
        state.complete(next, Owner { profile_revision: 3, ..owner }, 0),
        None
    );
    let fresh = state.begin(owner).unwrap();
    assert_eq!(state.complete(fresh, owner, 1), Some(Outcome::Cancelled));
    assert_eq!(state.complete(fresh, owner, 0), None);
}

#[cfg(feature = "native-ai-context-portal")]
pub(crate) use service::ContextOpen;

#[cfg(feature = "native-ai-context-portal")]
mod service {
    use super::{Owner, PendingOpen, Ticket};
    use crate::{
        native_ai_context_directory::prepare_for_explicit_open,
        native_ai_context_portal::{self, Outcome},
        startup_diagnostics_consent::ProfileAnchor,
    };
    use tokio::sync::oneshot;

    type Request = (Ticket, oneshot::Sender<()>, oneshot::Receiver<Outcome>);

    #[derive(Default)]
    pub(crate) struct ContextOpen {
        state: PendingOpen,
        request: Option<Request>,
    }

    impl ContextOpen {
        /// Only call in response to a click owned by the active Settings mount.
        pub(crate) fn begin(
            &mut self,
            anchor: &ProfileAnchor,
            owner: Owner,
            parent_window: String,
        ) -> Result<(), Outcome> {
            if self.request.is_some() {
                return Err(Outcome::Failed);
            }
            let directory =
                prepare_for_explicit_open(anchor).ok_or(Outcome::Unavailable)?;
            let ticket = self.state.begin(owner).ok_or(Outcome::Failed)?;
            let (cancel, cancelled) = oneshot::channel();
            let (reply, result) = oneshot::channel();
            if std::thread::Builder::new().name("ai-context-open".into()).spawn(move || {
                let outcome = tokio::runtime::Builder::new_current_thread().enable_all().build()
                    .map_or(Outcome::Failed, |runtime| runtime.block_on(
                        native_ai_context_portal::open(directory, &parent_window, cancelled)));
                let _ = reply.send(outcome);
            }).is_err() {
                self.state.retire();
                return Err(Outcome::Failed);
            }
            self.request = Some((ticket, cancel, result));
            Ok(())
        }

        pub(crate) fn owned_by(&self, owner: Owner) -> bool {
            self.request.as_ref().is_some_and(|(ticket, _, _)| ticket.owner == owner)
        }

        /// Called only by the owner thread with its current mount/profile.
        pub(crate) fn poll(
            &mut self,
            anchor: &ProfileAnchor,
            owner: Owner,
        ) -> Option<Outcome> {
            use oneshot::error::TryRecvError;
            let (ticket, _, reply) = self.request.as_mut()?;
            if ticket.owner != owner || anchor.try_clone_current_root().is_none() {
                self.retire();
                return None;
            }
            let outcome = match reply.try_recv() {
                Ok(outcome) => outcome,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Closed) => Outcome::Failed,
            };
            self.retire();
            Some(outcome)
        }

        /// Dropping the sender retires the queued operation and asks the
        /// transport to close any outstanding portal request.
        pub(crate) fn retire(&mut self) {
            self.state.retire();
            self.request = None;
        }
    }
}
