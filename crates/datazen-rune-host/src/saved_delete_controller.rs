//! Private worker-owned confirmation for saved connection removal.
//! Calls perform local file I/O and must run off the UI thread.
use crate::store::saved_delete::{SavedDeleteOutcome, SavedDeleteTicket};
use crate::FileConnectionRepository;
use std::sync::Arc;

use datazen_ui_api::native_saved_delete::{Outcome, Owner as DeleteOwner, Request};
use datazen_ui_api::native_sql_close::{Outcome as CloseOutcome, Owner as LiveOwner};

pub(crate) struct DeletePrompt {
    pub owner: DeleteOwner,
    pub id: String,
    pub name: String,
}

struct Pending {
    owner: DeleteOwner,
    id: String,
    ticket: SavedDeleteTicket,
    live: Option<LiveOwner>,
}

pub(crate) struct SavedDeleteController {
    repository: Arc<FileConnectionRepository>,
    pending: Option<Pending>,
    generation_high_water: u64,
}

impl SavedDeleteController {
    pub(crate) fn new(repository: Arc<FileConnectionRepository>) -> Self {
        Self {
            repository,
            pending: None,
            generation_high_water: 0,
        }
    }

    pub(crate) fn prepare(
        &mut self,
        owner: DeleteOwner,
        id: &str,
        expected_name: &str,
    ) -> Result<DeletePrompt, String> {
        if self.pending.is_some() || owner.generation() <= self.generation_high_water {
            return Err("The saved connection confirmation is no longer current.".into());
        }
        self.generation_high_water = owner.generation();
        let ticket = self
            .repository
            .prepare_saved_delete(&crate::host_connection_scope(), id)
            .map_err(|e| e.to_string())?
            .filter(|ticket| ticket.name() == expected_name)
            .ok_or("The saved connection changed. Select it again before deleting.")?;
        let prompt = DeletePrompt {
            owner,
            id: id.into(),
            name: ticket.name().into(),
        };
        self.pending = Some(Pending {
            owner,
            id: id.into(),
            ticket,
            live: None,
        });
        Ok(prompt)
    }

    pub(crate) fn run(
        &mut self,
        request: Request,
        can_remove: impl FnOnce(&str) -> bool,
    ) -> Outcome {
        match request {
            Request::Prepare {
                owner,
                id,
                expected_name,
            } => {
                if !can_remove(&id) {
                    return Outcome::Active;
                }
                match self.prepare(owner, &id, &expected_name) {
                    Ok(prompt) => Outcome::Prompt {
                        id: prompt.id,
                        name: prompt.name,
                    },
                    Err(message) => Outcome::Failed(message),
                }
            }
            Request::PrepareConnected { .. } | Request::ConfirmConnected { .. } => {
                Outcome::Unavailable
            }
            Request::Confirm { owner, id } => match self.confirm(owner, &id, can_remove) {
                Ok(SavedDeleteOutcome::Removed) => Outcome::Removed { id },
                Ok(SavedDeleteOutcome::Stale) => Outcome::Stale,
                Err(message) => Outcome::Failed(message),
            },
        }
    }

    pub(crate) fn prepare_connected(
        &mut self,
        owner: DeleteOwner,
        id: String,
        name: String,
        live: LiveOwner,
        opened: &SavedDeleteTicket,
    ) -> Outcome {
        if live.connection_id != id {
            return Outcome::Stale;
        }
        match self.prepare(owner, &id, &name) {
            Ok(prompt) => {
                let pending = self.pending.as_mut().expect("prepared ticket");
                if !opened.same_revision(&pending.ticket).unwrap_or(false) {
                    self.pending = None;
                    return Outcome::Failed("The current saved profile differs from the one opened. Close and reopen it before deleting.".into());
                }
                pending.live = Some(live);
                Outcome::Prompt {
                    id: prompt.id,
                    name: prompt.name,
                }
            }
            Err(error) => Outcome::Failed(error),
        }
    }

    pub(crate) async fn confirm_connected<F, Fut>(
        &mut self,
        owner: DeleteOwner,
        id: String,
        live: LiveOwner,
        close: F,
    ) -> Outcome
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = CloseOutcome>,
    {
        if !self.pending.as_ref().is_some_and(|p| {
            p.owner == owner
                && p.id == id
                && p.live.as_ref() == Some(&live)
                && live.connection_id == id
        }) {
            return Outcome::Stale;
        }
        let ticket = self
            .pending
            .take()
            .expect("matched confirmed ticket")
            .ticket;
        let scope = crate::host_connection_scope();
        match self.repository.saved_delete_ticket_current(&scope, &ticket) {
            Ok(true) => {}
            Ok(false) => return Outcome::Stale,
            Err(error) => return Outcome::Failed(error.to_string()),
        }
        let close = close().await;
        let removal = if close == CloseOutcome::Closed {
            match self.repository.commit_saved_delete(&scope, ticket) {
                Ok(SavedDeleteOutcome::Removed) => Ok(()),
                Ok(SavedDeleteOutcome::Stale) => {
                    Err("The saved profile changed before it could be deleted.".into())
                }
                Err(error) => Err(error.to_string()),
            }
        } else {
            Err("The saved profile was kept because closing the session was not confirmed.".into())
        };
        Outcome::ConnectedFinished {
            live,
            close,
            removal,
        }
    }

    pub(crate) fn cancel(&mut self, owner: DeleteOwner) {
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.owner == owner)
        {
            self.pending = None;
        }
    }

    pub(crate) fn confirm(
        &mut self,
        owner: DeleteOwner,
        id: &str,
        can_remove: impl FnOnce(&str) -> bool,
    ) -> Result<SavedDeleteOutcome, String> {
        if !self
            .pending
            .as_ref()
            .is_some_and(|p| p.owner == owner && p.id == id && p.live.is_none())
        {
            return Ok(SavedDeleteOutcome::Stale);
        }
        let pending = self
            .pending
            .take()
            .expect("matched current pending confirmation");
        if !can_remove(id) {
            return Err("Close the connection before deleting its saved profile.".into());
        }
        self.repository
            .commit_saved_delete(&crate::host_connection_scope(), pending.ticket)
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::test_support::sqlite_config;

    #[test]
    fn matching_explicit_owner_is_consumed_and_stale_or_active_cannot_delete() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.json");
        let config = sqlite_config("target", None);
        let name = config.name.clone();
        let original = serde_json::to_vec(&serde_json::json!({"connections": [config]})).unwrap();
        std::fs::write(&path, &original).unwrap();
        let mut controller =
            SavedDeleteController::new(Arc::new(FileConnectionRepository::open(&path).unwrap()));
        let first = DeleteOwner::next(1).unwrap();
        let second = DeleteOwner::next(2).unwrap();
        let third = DeleteOwner::next(1).unwrap();
        let prompt = controller.prepare(first, "target", &name).unwrap();
        assert!(prompt.owner == first && prompt.id == "target" && prompt.name == name);
        assert_eq!(
            controller
                .confirm(second, "target", |_| panic!("wrong owner"))
                .unwrap(),
            SavedDeleteOutcome::Stale
        );
        assert_eq!(
            controller
                .confirm(first, "other", |_| panic!("wrong target"))
                .unwrap(),
            SavedDeleteOutcome::Stale
        );
        controller.cancel(first);
        assert!(controller.prepare(first, "target", &name).is_err());
        assert_eq!(
            controller
                .confirm(first, "target", |_| panic!("cancelled"))
                .unwrap(),
            SavedDeleteOutcome::Stale
        );
        controller.prepare(second, "target", &name).unwrap();
        assert!(controller.confirm(second, "target", |_| false).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        controller.prepare(third, "target", &name).unwrap();
        assert_eq!(
            controller
                .confirm(third, "target", |id| id == "target")
                .unwrap(),
            SavedDeleteOutcome::Removed
        );
        assert_eq!(
            controller
                .confirm(third, "target", |_| panic!("consumed"))
                .unwrap(),
            SavedDeleteOutcome::Stale
        );
    }
}
