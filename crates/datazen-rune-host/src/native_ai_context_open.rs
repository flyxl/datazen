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
        let ticket = Ticket {
            epoch: self.epoch,
            owner,
        };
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
    let owner = Owner {
        window: 1,
        profile_revision: 2,
    };
    let old = state.begin(owner).unwrap();
    assert!(state.begin(owner).is_none());
    assert_eq!(state.retire(), Some(old));
    let next = state.begin(owner).unwrap();
    assert_eq!(state.complete(old, owner, 0), None);
    assert_eq!(
        state.complete(
            next,
            Owner {
                profile_revision: 3,
                ..owner
            },
            0
        ),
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
        native_ai_context_selected_dir::SelectedDirectory,
        startup_diagnostics_consent::ProfileAnchor,
    };
    use tokio::sync::oneshot;

    type Request = (Ticket, oneshot::Sender<()>, oneshot::Receiver<Outcome>);

    #[derive(Default)]
    pub(crate) struct ContextOpen {
        state: PendingOpen,
        request: Option<Request>,
        draft: Option<(Owner, SelectedDirectory)>,
        approved: Option<(Owner, SelectedDirectory)>,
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
            #[cfg(feature = "native-ai-context-durable")]
            let directory =
                match crate::native_ai_context_approval::ContextApproval(anchor).acquire() {
                    Ok(Some(approved)) => approved.into_file(),
                    Ok(None) => prepare_for_explicit_open(anchor).ok_or(Outcome::Unavailable)?,
                    Err(_) => return Err(Outcome::Unavailable),
                };
            #[cfg(not(feature = "native-ai-context-durable"))]
            let directory = if let Some((_, selected)) =
                self.approved.as_ref().filter(|(id, _)| *id == owner)
            {
                anchor
                    .try_clone_current_root()
                    .ok_or(Outcome::Unavailable)?;
                selected.revalidate().ok_or(Outcome::Unavailable)?
            } else {
                prepare_for_explicit_open(anchor).ok_or(Outcome::Unavailable)?
            };
            let ticket = self.state.begin(owner).ok_or(Outcome::Failed)?;
            let (cancel, cancelled) = oneshot::channel();
            let (reply, result) = oneshot::channel();
            if std::thread::Builder::new()
                .name("ai-context-open".into())
                .spawn(move || {
                    let outcome = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_or(Outcome::Failed, |runtime| {
                            runtime.block_on(native_ai_context_portal::open(
                                directory,
                                &parent_window,
                                cancelled,
                            ))
                        });
                    let _ = reply.send(outcome);
                })
                .is_err()
            {
                self.state.retire();
                return Err(Outcome::Failed);
            }
            self.request = Some((ticket, cancel, result));
            Ok(())
        }

        pub(crate) fn stage_directory(&mut self, owner: Owner, path: std::path::PathBuf) -> bool {
            let Some(directory) = SelectedDirectory::capture(path) else {
                self.draft = None;
                return false;
            };
            self.draft = Some((owner, directory));
            true
        }

        pub(crate) fn approve_directory(&mut self, owner: Owner) -> bool {
            if !self
                .draft
                .as_ref()
                .is_some_and(|(id, dir)| *id == owner && dir.revalidate().is_some())
            {
                return false;
            }
            self.approved = self.draft.take();
            true
        }

        #[cfg(feature = "native-ai-context-durable")]
        pub(crate) fn save_directory(&mut self, anchor: &ProfileAnchor, owner: Owner) -> bool {
            let Some((_, draft)) = self.draft.as_ref().filter(|(id, _)| *id == owner) else {
                return false;
            };
            if self.request.is_some()
                || crate::native_ai_context_approval::ContextApproval(anchor)
                    .approve(draft)
                    .is_err()
            {
                return false;
            }
            self.draft = None;
            true
        }

        #[cfg(feature = "native-ai-context-durable")]
        pub(crate) fn revoke_directory(&self, anchor: &ProfileAnchor) -> bool {
            self.request.is_none()
                && crate::native_ai_context_approval::ContextApproval(anchor)
                    .revoke()
                    .is_ok()
        }

        pub(crate) fn retire_directories(&mut self, owner: Owner) {
            if self.draft.as_ref().is_some_and(|(id, _)| *id == owner) {
                self.draft = None;
            }
            if self.approved.as_ref().is_some_and(|(id, _)| *id == owner) {
                self.approved = None;
            }
        }

        pub(crate) fn owned_by(&self, owner: Owner) -> bool {
            self.request
                .as_ref()
                .is_some_and(|(ticket, _, _)| ticket.owner == owner)
        }

        /// Called only by the owner thread with its current mount/profile.
        pub(crate) fn poll(&mut self, anchor: &ProfileAnchor, owner: Owner) -> Option<Outcome> {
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
    #[test]
    fn native_ai_context_selected_dir_approval_is_mount_scoped() {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        let fixture = tempfile::tempdir().unwrap();
        let path = fixture.path().canonicalize().unwrap();
        let a = path.join("a");
        let b = path.join("b");
        for dir in [&a, &b] {
            std::fs::DirBuilder::new().mode(0o700).create(dir).unwrap();
        }
        let owner = Owner {
            window: 1,
            profile_revision: 1,
        };
        let future = Owner { window: 2, ..owner };
        let mut service = ContextOpen::default();
        assert!(service.stage_directory(owner, a.clone()));
        assert!(!service.approve_directory(future));
        assert!(service.approve_directory(owner));
        assert!(service.stage_directory(owner, b.clone()));
        let (_, current) = service.approved.as_ref().unwrap();
        assert_eq!(
            current.revalidate().unwrap().metadata().unwrap().ino(),
            a.metadata().unwrap().ino()
        );
        assert!(service.approve_directory(owner));
        let (_, current) = service.approved.as_ref().unwrap();
        assert_eq!(
            current.revalidate().unwrap().metadata().unwrap().ino(),
            b.metadata().unwrap().ino()
        );
        service.retire_directories(future);
        assert!(service.approved.is_some());
        service.retire_directories(owner);
        assert!(service.approved.is_none());
        assert!(!service.approve_directory(owner));
    }
}
