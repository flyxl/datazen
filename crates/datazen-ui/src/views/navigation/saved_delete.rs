//! Saved-row Delete interaction state; never owns a repository or performs I/O.
use datazen_ui_api::{
    native_saved_delete::{Outcome, Owner, Request},
    DesktopAdapter,
};

#[derive(Default)]
pub(crate) struct SavedDelete {
    phase: Option<Phase>,
}

enum Phase {
    Preparing(Owner, String, String),
    Prompt(Owner, String, String),
    Committing(Owner, String),
}

pub(crate) enum Settlement {
    Removed(String),
    Failed(String),
}

impl SavedDelete {
    pub(crate) fn begin(
        &mut self,
        adapter: &mut dyn DesktopAdapter,
        window: u64,
        id: &str,
        visible_name: &str,
    ) -> Result<(), String> {
        if self.phase.is_some() || id.is_empty() || !adapter.supports_native_saved_delete() {
            return Err(message(Outcome::Unavailable));
        }
        let owner = Owner::next(window).ok_or_else(|| message(Outcome::Unavailable))?;
        adapter.begin_native_saved_delete(Request::Prepare {
            owner,
            id: id.into(),
            expected_name: visible_name.into(),
        }).map_err(message)?;
        self.phase = Some(Phase::Preparing(owner, id.into(), visible_name.into()));
        Ok(())
    }

    pub(crate) fn prompt(&self) -> Option<(Owner, &str, &str)> {
        match self.phase.as_ref()? {
            Phase::Prompt(owner, id, name) => Some((*owner, id, name)),
            _ => None,
        }
    }

    pub(crate) fn cancel(&mut self, adapter: &mut dyn DesktopAdapter, owner: Owner) {
        if matches!(self.phase, Some(Phase::Preparing(current, ..) | Phase::Prompt(current, ..)) if current == owner) {
            adapter.cancel_native_saved_delete(owner);
            self.phase = None;
        }
    }

    pub(crate) fn cancel_unconfirmed(&mut self, adapter: &mut dyn DesktopAdapter) {
        if let Some(Phase::Preparing(owner, ..) | Phase::Prompt(owner, ..)) = self.phase {
            self.cancel(adapter, owner);
        }
    }

    /// Called only from the actual destructive confirmation button. The
    /// caller must validate that the same inactive row is still current.
    pub(crate) fn confirm(
        &mut self, adapter: &mut dyn DesktopAdapter, owner: Owner, id: &str, still_current: bool,
    ) -> Result<(), String> {
        let Some((current, current_id, _)) = self.prompt() else {
            return Err(message(Outcome::Stale));
        };
        if owner != current || id != current_id {
            return Err(message(Outcome::Stale));
        }
        if !still_current {
            self.cancel(adapter, owner);
            return Err(message(Outcome::Stale));
        }
        if let Err(error) = adapter.begin_native_saved_delete(Request::Confirm { owner, id: id.into() }) {
            self.cancel(adapter, owner);
            return Err(message(error));
        }
        self.phase = Some(Phase::Committing(owner, id.into()));
        Ok(())
    }

    pub(crate) fn poll(&mut self, adapter: &mut dyn DesktopAdapter) -> Option<Settlement> {
        let delivery = adapter.poll_native_saved_delete()?;
        let active = match self.phase.as_ref()? {
            Phase::Preparing(owner, ..) | Phase::Prompt(owner, ..) | Phase::Committing(owner, ..) => *owner,
        };
        if active != delivery.owner {
            return None;
        }
        let phase = self.phase.take()?;
        match (phase, delivery.outcome) {
            (Phase::Preparing(owner, target, visible_name), Outcome::Prompt { id, name })
                if target == id && visible_name == name =>
            {
                self.phase = Some(Phase::Prompt(owner, id, name));
                None
            }
            (Phase::Committing(_, target), Outcome::Removed { id }) if target == id =>
                Some(Settlement::Removed(id)),
            (_, error) => {
                adapter.cancel_native_saved_delete(active);
                Some(Settlement::Failed(message(error)))
            }
        }
    }
}

fn message(outcome: Outcome) -> String {
    match outcome {
        Outcome::Active => "Close the connection before deleting its saved profile.".into(),
        Outcome::Unavailable => "Saved connection deletion is unavailable.".into(),
        Outcome::Failed(message) => message,
        Outcome::Stale | Outcome::Prompt { .. } | Outcome::Removed { .. } =>
            "The saved connection confirmation is no longer current.".into(),
    }
}
