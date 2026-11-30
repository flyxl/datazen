//! Linux SQLite attachment-local draft, run only by the owning host FIFO.
use std::sync::Arc;

use datazen_ui_api::native_saved_object_filter::{Attachment, BoundedPrefs, Outcome, Owner, Request};
use datazen_ui_api::native_sql_close::Owner as LiveOwner;

use crate::{FileConnectionRepository, store::saved_delete::{SavedDeleteTicket, SavedObjectFilterOutcome}};

pub(crate) type OpenedProfile = Option<(LiveOwner, Arc<SavedDeleteTicket>)>;

struct Draft {
    owner: Owner,
    live: LiveOwner,
    before: Arc<SavedDeleteTicket>,
}

#[derive(Default)]
pub(crate) struct Controller {
    generation: u64,
    draft: Option<Draft>,
}

pub(crate) fn attachment(opened: &OpenedProfile) -> Option<Attachment> {
    let (live, ticket) = opened.as_ref()?;
    Some(Attachment {
        live: live.clone(),
        prefs: BoundedPrefs::new(ticket.saved_object_filter_prefs()?)?,
    })
}

impl Controller {
    pub(crate) fn deliver(
        &mut self, owner: Owner, live: &LiveOwner,
        reply: std::sync::mpsc::Sender<Outcome>, outcome: Outcome,
    ) {
        let loaded = matches!(&outcome, Outcome::Loaded(_));
        if reply.send(outcome).is_err() && loaded
            && self.draft.as_ref().is_some_and(|draft| draft.owner == owner && &draft.live == live)
        {
            self.draft = None;
        }
    }

    pub(crate) fn retire_if_changed(&mut self, live: Option<&LiveOwner>) {
        if self.draft.as_ref().is_some_and(|draft| Some(&draft.live) != live) {
            self.draft = None;
        }
    }

    pub(crate) fn run(
        &mut self,
        repo: &FileConnectionRepository,
        opened: &mut OpenedProfile,
        current: Option<&LiveOwner>,
        request: Request,
        publish: impl FnOnce(Attachment),
    ) -> Outcome {
        self.retire_if_changed(current);
        let (owner, exact) = request.scope();
        if matches!(&request, Request::Cancel { .. }) {
            if self.draft.as_ref().is_some_and(|draft| draft.owner == owner && &draft.live == exact) {
                self.draft = None;
                return Outcome::Cancelled;
            }
            return Outcome::Stale;
        }
        let Some((bound, ticket)) = opened.as_mut() else { return Outcome::Stale; };
        if Some(exact) != current || exact != &*bound { return Outcome::Stale; }
        let scope = crate::host_connection_scope();

        match request {
            Request::Load { live, .. } => {
                if owner.generation() <= self.generation { return Outcome::Stale; }
                // An abandoned review must not wedge the same window forever.
                // This FIFO arm can replace only an uncommitted draft. Any
                // previously admitted Save has already run before this Load.
                if self.draft.as_ref().is_some_and(|draft| draft.live != live
                    || !owner.supersedes(draft.owner)) {
                    return Outcome::Busy;
                }
                let Some(prefs) = ticket.saved_object_filter_prefs().and_then(BoundedPrefs::new)
                    else { return Outcome::Unavailable; };
                match repo.saved_delete_ticket_current(&scope, ticket) {
                    Ok(true) => {
                        self.generation = owner.generation();
                        self.draft = Some(Draft { owner, live, before: Arc::clone(ticket) });
                        Outcome::Loaded(prefs)
                    }
                    Ok(false) => Outcome::Stale,
                    Err(_) => Outcome::Failed,
                }
            }
            Request::Save { live, prefs, .. } => {
                if !self.draft.as_ref().is_some_and(|draft| draft.owner == owner
                    && draft.live == live && Arc::ptr_eq(&draft.before, ticket)) {
                    return Outcome::Stale;
                }
                self.draft = None;
                match repo.commit_saved_object_filter(&scope, ticket, prefs.prefs()) {
                    Ok(SavedObjectFilterOutcome::Saved(postimage)) => {
                        // Preserve the same exact live owner and replace the Delete
                        // revision with the descriptor of this commit before success.
                        *ticket = Arc::new(postimage);
                        publish(Attachment { live, prefs: prefs.clone() });
                        Outcome::Saved(prefs)
                    }
                    Ok(SavedObjectFilterOutcome::Unchanged) => Outcome::Saved(prefs),
                    Ok(SavedObjectFilterOutcome::Stale) => Outcome::Stale,
                    Ok(SavedObjectFilterOutcome::UnsupportedShape) => Outcome::Unavailable,
                    Err(_) => Outcome::Failed,
                }
            }
            Request::Cancel { .. } => unreachable!("handled without touching the store above"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::test_support::sqlite_config;
    use serde_json::json;
    use std::fs;

    #[test]
    fn abandoned_load_can_only_be_superseded_by_newer_same_window_and_attachment() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.json");
        fs::write(&path, serde_json::to_vec(&json!({
            "connections": [sqlite_config("owner", None)],
        })).unwrap()).unwrap();
        let repository = FileConnectionRepository::open(&path).unwrap();
        let scope = crate::host_connection_scope();
        let ticket = Arc::new(repository.prepare_saved_delete(&scope, "owner").unwrap().unwrap());
        let live = LiveOwner { connection_id: "owner".into(), session_generation: 1, host_token: "opaque-test-a".into() };
        let mut opened = Some((live.clone(), Arc::clone(&ticket)));
        let mut controller = Controller::default();
        let old = Owner::next(1).unwrap();
        let newer = Owner::next(1).unwrap();
        let other_window = Owner::next(2).unwrap();
        let next_attachment = Owner::next(1).unwrap();
        let untouched = fs::read(&path).unwrap();
        let prefs = BoundedPrefs::new(Default::default()).unwrap();

        let mut run = |request| controller.run(&repository, &mut opened, Some(&live),
            request, |_| panic!("none of these requests can publish"));
        // A successfully sent but abandoned Loaded reply leaves a review.
        // Cross-window/old retries cannot retire it; a fresh exact owner can.
        assert!(matches!(run(Request::Load { owner: old, live: live.clone() }), Outcome::Loaded(_)));
        assert!(matches!(run(Request::Load { owner: other_window, live: live.clone() }), Outcome::Busy));
        let loaded = run(Request::Load { owner: newer, live: live.clone() });
        assert!(matches!(&loaded, Outcome::Loaded(_)));
        assert!(matches!(run(Request::Save { owner: old, live: live.clone(), prefs: prefs.clone() }), Outcome::Stale));
        assert!(matches!(run(Request::Cancel { owner: old, live: live.clone() }), Outcome::Stale));

        // An actual failed Loaded send only retires its own review. The same
        // token is never replayable, while the previously refused newer
        // window can now load because it has no competing draft.
        let (reply, abandoned) = std::sync::mpsc::channel();
        drop(abandoned);
        controller.deliver(newer, &live, reply, loaded);
        let mut run = |request| controller.run(&repository, &mut opened, Some(&live),
            request, |_| panic!("none of these requests can publish"));
        assert!(matches!(run(Request::Load { owner: newer, live: live.clone() }), Outcome::Stale));
        assert!(matches!(run(Request::Load { owner: other_window, live: live.clone() }), Outcome::Loaded(_)));

        // Same saved ID/generation, different physical owner: old Save cannot
        // run; the new owned attachment may start a fresh review.
        let replacement = LiveOwner { host_token: "opaque-test-b".into(), ..live.clone() };
        opened = Some((replacement.clone(), ticket));
        let mut run = |request| controller.run(&repository, &mut opened, Some(&replacement),
            request, |_| panic!("none of these requests can publish"));
        assert!(matches!(run(Request::Save { owner: other_window, live: live.clone(), prefs }), Outcome::Stale));
        assert!(matches!(run(Request::Load { owner: next_attachment, live: replacement.clone() }), Outcome::Loaded(_)));
        assert_eq!(fs::read(&path).unwrap(), untouched);
    }

    #[test]
    fn only_current_fifo_draft_can_replace_the_opened_delete_revision_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.json");
        let config = sqlite_config("owner", None);
        fs::write(&path, serde_json::to_vec(&json!({"connections": [config]})).unwrap()).unwrap();
        let repository = FileConnectionRepository::open(&path).unwrap();
        let scope = crate::host_connection_scope();
        let ticket = repository.prepare_saved_delete(&scope, "owner").unwrap().unwrap();
        let live = LiveOwner { connection_id: "owner".into(), session_generation: 1, host_token: "opaque-test-a".into() };
        let mut opened = Some((live.clone(), Arc::new(ticket)));
        let old = Arc::clone(&opened.as_ref().unwrap().1);
        let mut controller = Controller::default();
        let first = Owner::next(1).unwrap();
        let second = Owner::next(2).unwrap();
        let untouched = fs::read(&path).unwrap();
        let prefs = BoundedPrefs::new(datazen_ui_api::ObjectFilterPrefs {
            table_name_include: Some("app_*".into()), ..Default::default()
        }).unwrap();
        let mut run = |request| controller.run(
            &repository, &mut opened, Some(&live), request,
            |_| panic!("draft manipulation cannot publish a new projection"),
        );
        assert!(matches!(run(Request::Load { owner: first, live: live.clone() }), Outcome::Loaded(_)));
        assert!(matches!(run(Request::Cancel { owner: second, live: live.clone() }), Outcome::Stale));
        assert!(matches!(run(Request::Load { owner: second, live: live.clone() }), Outcome::Busy));
        assert!(matches!(run(Request::Cancel { owner: first, live: live.clone() }), Outcome::Cancelled));
        assert!(matches!(run(Request::Save { owner: first, live: live.clone(), prefs: prefs.clone() }), Outcome::Stale));
        assert!(matches!(run(Request::Load { owner: first, live: live.clone() }), Outcome::Stale));
        assert!(matches!(run(Request::Load { owner: second, live: live.clone() }), Outcome::Loaded(_)));
        assert_eq!(fs::read(&path).unwrap(), untouched);

        let mut advertised = None;
        let outcome = controller.run(&repository, &mut opened, Some(&live),
            Request::Save { owner: second, live: live.clone(), prefs: prefs.clone() },
            |value| advertised = Some(value));
        assert!(matches!(outcome, Outcome::Saved(ref value) if value == &prefs));
        assert!(advertised.is_some_and(|value| value.live == live && value.prefs == prefs));
        let current = &opened.as_ref().unwrap().1;
        assert!(!Arc::ptr_eq(current, &old));
        assert!(!repository.saved_delete_ticket_current(&scope, &old).unwrap());
        assert!(repository.saved_delete_ticket_current(&scope, current).unwrap());
        let revised = fs::read(&path).unwrap();
        assert!(matches!(controller.run(&repository, &mut opened, Some(&live),
            Request::Save { owner: second, live: live.clone(), prefs },
            |_| panic!("a consumed draft cannot update projection")), Outcome::Stale));
        assert_eq!(fs::read(&path).unwrap(), revised);
    }
}
