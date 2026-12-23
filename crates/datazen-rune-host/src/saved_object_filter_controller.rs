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
mod tests {
    use super::*;
    use crate::store::test_support::sqlite_config;
    use serde_json::json;
    use std::fs;

    fn profile(
        dir: &std::path::Path,
        engine: &str,
    ) -> (std::path::PathBuf, Target, FileConnectionRepository) {
        let path = dir.join("connections.json");
        let mut row = serde_json::to_value(sqlite_config("owner", None)).unwrap();
        row["databaseType"] = json!(engine);
        row["password"] = json!("opaque synthetic sealed token");
        row["passwordFormat"] = json!("aes-256-gcm-v1");
        let mut peer = row.clone();
        peer["id"] = json!("same-name-peer");
        let target = Target {
            id: "owner".into(),
            name: row["name"].as_str().unwrap().into(),
            session: None,
        };
        fs::write(
            &path,
            serde_json::to_vec(&json!({"connections": [row, peer]})).unwrap(),
        )
        .unwrap();
        let repo = FileConnectionRepository::open(&path).unwrap();
        (path, target, repo)
    }

    #[test]
    fn disconnected_review_is_exact_and_never_needs_to_reveal_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let (path, target, repo) = profile(dir.path(), "postgresql");
        let before: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let old = Owner::next(1).unwrap();
        let newer = Owner::next(1).unwrap();
        let other_window = Owner::next(2).unwrap();
        let mut controller = Controller::default();
        let mut run = |request| controller.run(&repo, &mut None, None, request);
        let load = |owner| Request::Load {
            owner,
            target: target.clone(),
        };
        let save = |owner| Request::Save {
            owner,
            target: target.clone(),
            prefs: BoundedPrefs::new(datazen_ui_api::ObjectFilterPrefs {
                table_name_include: Some("app_*".into()),
                ..Default::default()
            })
            .unwrap(),
        };
        assert!(matches!(run(load(old)), Outcome::Loaded(_)));
        assert!(matches!(run(load(other_window)), Outcome::Busy));
        assert!(matches!(run(load(newer)), Outcome::Loaded(_)));
        assert!(matches!(run(save(old)), Outcome::Stale));
        assert!(matches!(run(save(newer)), Outcome::Saved(_)));
        assert!(matches!(run(save(newer)), Outcome::Stale));
        let actual: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let mut expected = before;
        expected["connections"][0]["options"] =
            json!({"objectFilter": {"tableNameInclude":"app_*"}});
        assert_eq!(actual, expected);
    }

    #[test]
    fn saved_attachment_changes_are_rejected_and_matching_delete_revision_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let (path, mut target, repo) = profile(dir.path(), "sqlite");
        let scope = crate::host_connection_scope();
        let ticket = Arc::new(
            repo.prepare_saved_delete(&scope, &target.id)
                .unwrap()
                .unwrap(),
        );
        let session = Session {
            connection_id: target.id.clone(),
            generation: 1,
        };
        target.session = Some(session.clone());
        let close = DeleteOwner {
            connection_id: target.id.clone(),
            session_generation: 1,
            host_token: "opaque-test".into(),
        };
        let mut opened = Some((close, Arc::clone(&ticket)));
        let mut controller = Controller::default();
        let first = Owner::next(1).unwrap();
        let second = Owner::next(1).unwrap();
        let third = Owner::next(1).unwrap();
        let load = |owner| Request::Load {
            owner,
            target: target.clone(),
        };
        let save = |owner| Request::Save {
            owner,
            target: target.clone(),
            prefs: BoundedPrefs::new(datazen_ui_api::ObjectFilterPrefs {
                table_name_exclude: Some("*_old".into()),
                ..Default::default()
            })
            .unwrap(),
        };
        let before = fs::read(&path).unwrap();
        assert!(matches!(
            controller.run(&repo, &mut opened, Some(&session), load(first)),
            Outcome::Loaded(_)
        ));
        let replacement = Session {
            generation: 2,
            ..session.clone()
        };
        assert!(matches!(
            controller.run(&repo, &mut opened, Some(&replacement), save(first)),
            Outcome::Stale
        ));
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(matches!(
            controller.run(&repo, &mut opened, Some(&session), load(second)),
            Outcome::Loaded(_)
        ));
        assert!(matches!(
            controller.run(&repo, &mut opened, Some(&session), save(second)),
            Outcome::Saved(_)
        ));
        let current = &opened.as_ref().unwrap().1;
        assert!(!Arc::ptr_eq(current, &ticket));
        assert!(repo.saved_delete_ticket_current(&scope, current).unwrap());
        assert!(matches!(
            controller.run(&repo, &mut opened, Some(&session), load(third)),
            Outcome::Loaded(_)
        ));
        let after = fs::read(&path).unwrap();
        let next = dir.path().join("replacement.json");
        fs::write(&next, &after).unwrap();
        fs::rename(next, &path).unwrap();
        assert!(matches!(
            controller.run(&repo, &mut opened, Some(&session), save(third)),
            Outcome::Stale
        ));
        assert_eq!(fs::read(&path).unwrap(), after);
    }
}
