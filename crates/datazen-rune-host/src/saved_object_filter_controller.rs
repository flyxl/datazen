//! Saved-profile object filter review on the connection worker's FIFO.
use std::sync::Arc;

use datazen_ui_api::native_saved_object_filter::{
    BoundedPrefs, Outcome, Owner, Request, Session, Target,
};
use datazen_ui_api::native_sql_close::Owner as DeleteOwner;

use crate::{
    store::saved_delete::{SavedDeleteTicket, SavedObjectFilterOutcome},
    FileConnectionRepository,
};

pub(crate) type OpenedProfile = Option<(DeleteOwner, Arc<SavedDeleteTicket>)>;

struct Draft {
    owner: Owner,
    target: Target,
    before: SavedDeleteTicket,
}

#[derive(Default)]
pub(crate) struct Controller {
    generation: u64,
    draft: Option<Draft>,
}

impl Controller {
    pub(crate) fn deliver(
        &mut self,
        owner: Owner,
        target: &Target,
        reply: std::sync::mpsc::Sender<Outcome>,
        outcome: Outcome,
    ) {
        let loaded = matches!(&outcome, Outcome::Loaded(_));
        if reply.send(outcome).is_err()
            && loaded
            && self
                .draft
                .as_ref()
                .is_some_and(|draft| draft.owner == owner && &draft.target == target)
        {
            self.draft = None;
        }
    }

    pub(crate) fn retire_if_changed(&mut self, session: Option<&Session>) {
        if self.draft.as_ref().is_some_and(|draft| {
            draft
                .target
                .session
                .as_ref()
                .is_some_and(|expected| Some(expected) != session)
        }) {
            self.draft = None;
        }
    }

    pub(crate) fn run(
        &mut self,
        repo: &FileConnectionRepository,
        opened_delete: &mut OpenedProfile,
        session: Option<&Session>,
        request: Request,
    ) -> Outcome {
        self.retire_if_changed(session);
        let (_, target) = request.scope();
        // A profile can be edited from a disconnected window while a driver
        // handle from an earlier visit is still being retained by the host.
        if target
            .session
            .as_ref()
            .is_some_and(|expected| Some(expected) != session)
        {
            return Outcome::Stale;
        }
        let scope = crate::host_connection_scope();
        match request {
            Request::Load { owner, target } => {
                if owner.generation() <= self.generation {
                    return Outcome::Stale;
                }
                if self
                    .draft
                    .as_ref()
                    .is_some_and(|draft| !owner.supersedes(draft.owner))
                {
                    return Outcome::Busy;
                }
                let ticket = match repo.prepare_saved_delete(&scope, &target.id) {
                    Ok(Some(ticket)) if ticket.name() == target.name => ticket,
                    Ok(_) => return Outcome::Stale,
                    Err(_) => return Outcome::Failed,
                };
                let Some(prefs) = ticket
                    .saved_object_filter_prefs()
                    .and_then(BoundedPrefs::new)
                else {
                    return Outcome::Unavailable;
                };
                self.generation = owner.generation();
                self.draft = Some(Draft {
                    owner,
                    target,
                    before: ticket,
                });
                Outcome::Loaded(prefs)
            }
            Request::Save {
                owner,
                target,
                prefs,
            } => {
                let Some(draft) = self.take_draft(owner, &target) else {
                    return Outcome::Stale;
                };
                let matching_delete = opened_delete.as_mut().filter(|(bound, ticket)| {
                    target.session.as_ref().is_some_and(|active| {
                        active.connection_id == target.id
                            && active.connection_id == bound.connection_id
                            && active.generation == bound.session_generation
                    }) && ticket.same_revision(&draft.before).unwrap_or(false)
                });
                match repo.commit_saved_object_filter(&scope, &draft.before, prefs.prefs()) {
                    Ok(SavedObjectFilterOutcome::Saved(postimage)) => {
                        if let Some((_, ticket)) = matching_delete {
                            *ticket = Arc::new(postimage);
                        }
                        Outcome::Saved(prefs)
                    }
                    Ok(SavedObjectFilterOutcome::Unchanged) => Outcome::Saved(prefs),
                    Ok(SavedObjectFilterOutcome::Stale) => Outcome::Stale,
                    Ok(SavedObjectFilterOutcome::UnsupportedShape) => Outcome::Unavailable,
                    Err(_) => {
                        // An unsuccessful persistence attempt has no postimage.
                        // A retry must still compare against the reviewed row.
                        self.draft = Some(draft);
                        Outcome::Failed
                    }
                }
            }
            Request::Cancel { owner, target } => {
                if self.take_draft(owner, &target).is_some() {
                    Outcome::Cancelled
                } else {
                    Outcome::Stale
                }
            }
        }
    }

    fn take_draft(&mut self, owner: Owner, target: &Target) -> Option<Draft> {
        if self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.owner == owner && &draft.target == target)
        {
            self.draft.take()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests;
