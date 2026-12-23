//! Explicit, per-dialog model-discovery actions. No automatic discovery or profile storage.

pub(super) const OLLAMA: &str = "http://127.0.0.1:11434/v1";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Fetch,
    Validate,
}

/// Mount is unique across form instances. Revision changes on *every* draft mutation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Owner {
    pub mount: u64,
    pub revision: u64,
}

pub(crate) struct Draft<'a> {
    pub is_ollama: bool,
    pub endpoint: Option<&'a str>,
    pub model: &'a str,
    /// True if the dialog uses a typed, redacted, or retained secret; never pass the secret here.
    pub uses_secret: bool,
    pub has_extra: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    Unsupported,
    InvalidModel,
    Busy,
    Unavailable,
    InvalidList,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ticket {
    owner: Owner,
    pub(super) action: Action,
    serial: u64,
}

/// Intentionally no Debug / Serialize. No password, API key, draft endpoint or profile id.
pub(crate) struct Job {
    pub ticket: Ticket,
    pub(super) model: Option<String>,
}

#[derive(PartialEq, Eq)]
pub(crate) enum Outcome {
    Models(Vec<String>),
    /// Equivalent to React's Ollama Validate: a nonempty draft model + a successful list call.
    /// Does not certify that this model is installed or that inference works.
    CatalogReachable,
}

#[derive(Default)]
pub(crate) struct ModelActions {
    pending: Option<Ticket>,
    serial: u64,
}

impl ModelActions {
    pub(crate) fn click(
        &mut self,
        owner: Owner,
        action: Action,
        draft: Draft<'_>,
    ) -> Result<Job, Refusal> {
        if self.pending.is_some_and(|t| t.owner == owner) {
            return Err(Refusal::Busy);
        }
        self.pending = None;
        let endpoint_ok = match (action, draft.endpoint) {
            (Action::Validate, None) => true, // Ollama's shared provider resolves this default.
            (_, Some(OLLAMA)) => true,
            _ => false, // Fetch in the React draft requires an explicit endpoint.
        };
        if !draft.is_ollama || !endpoint_ok || draft.uses_secret || draft.has_extra {
            return Err(Refusal::Unsupported);
        }
        let model = match action {
            Action::Fetch => None,
            Action::Validate => {
                if !valid_id(draft.model) {
                    return Err(Refusal::InvalidModel);
                }
                Some(draft.model.to_owned())
            }
        };
        self.serial = self.serial.checked_add(1).ok_or(Refusal::Unavailable)?;
        let ticket = Ticket {
            owner,
            action,
            serial: self.serial,
        };
        self.pending = Some(ticket);
        Ok(Job { ticket, model })
    }
    pub(crate) fn retire(&mut self) {
        self.pending = None;
    }
    pub(crate) fn finish(
        &mut self,
        current: Owner,
        ticket: Ticket,
        result: Result<Outcome, Refusal>,
    ) -> Option<Result<Outcome, Refusal>> {
        if self.pending != Some(ticket) {
            return None;
        }
        self.pending = None;
        if ticket.owner != current {
            return None;
        }
        Some(match (&ticket.action, &result) {
            (Action::Fetch, Ok(Outcome::CatalogReachable))
            | (Action::Validate, Ok(Outcome::Models(_))) => Err(Refusal::Unavailable),
            _ => result,
        })
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && id.trim() == id && id.chars().all(|ch| !ch.is_control())
}

pub(super) fn models(ids: impl IntoIterator<Item = String>) -> Result<Outcome, Refusal> {
    let mut rows = Vec::new();
    for id in ids {
        if rows.len() == 512 || !valid_id(&id) {
            return Err(Refusal::InvalidList);
        }
        if rows.contains(&id) {
            return Err(Refusal::InvalidList);
        }
        rows.push(id)
    }
    Ok(Outcome::Models(rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn owner(revision: u64) -> Owner {
        Owner { mount: 1, revision }
    }
    fn draft<'a>() -> Draft<'a> {
        Draft {
            is_ollama: true,
            endpoint: Some(OLLAMA),
            model: "test:local",
            uses_secret: false,
            has_extra: false,
        }
    }
    #[test]
    fn distinct_actions_require_explicit_supported_draft() {
        let mut s = ModelActions::default();
        assert!(s.pending.is_none());
        assert!(matches!(
            s.click(
                owner(1),
                Action::Fetch,
                Draft {
                    endpoint: None,
                    ..draft()
                }
            ),
            Err(Refusal::Unsupported)
        ));
        assert!(matches!(
            s.click(
                owner(1),
                Action::Validate,
                Draft {
                    endpoint: None,
                    model: "",
                    ..draft()
                }
            ),
            Err(Refusal::InvalidModel)
        ));
        for d in [
            Draft {
                uses_secret: true,
                ..draft()
            },
            Draft {
                endpoint: Some("http://localhost:11434/v1"),
                ..draft()
            },
            Draft {
                has_extra: true,
                ..draft()
            },
            Draft {
                is_ollama: false,
                ..draft()
            },
        ] {
            assert!(matches!(
                s.click(owner(1), Action::Fetch, d),
                Err(Refusal::Unsupported)
            ));
        }
        let job = s
            .click(
                owner(1),
                Action::Validate,
                Draft {
                    endpoint: None,
                    ..draft()
                },
            )
            .unwrap();
        assert_eq!(job.model.as_deref(), Some("test:local"));
        assert!(matches!(
            s.finish(owner(1), job.ticket, Ok(Outcome::CatalogReachable)),
            Some(Ok(Outcome::CatalogReachable))
        ));
    }
    #[test]
    fn stale_repeated_closed_and_cross_action_replies_never_apply() {
        let mut s = ModelActions::default();
        let old = s.click(owner(1), Action::Fetch, draft()).unwrap();
        assert!(old.model.is_none());
        assert!(matches!(
            s.click(owner(1), Action::Validate, draft()),
            Err(Refusal::Busy)
        ));
        let new = s.click(owner(2), Action::Validate, draft()).unwrap();
        assert!(s.finish(owner(2), old.ticket, models(vec![])).is_none());
        assert!(matches!(
            s.finish(owner(2), new.ticket, models(vec![])),
            Some(Err(Refusal::Unavailable))
        ));
        assert!(s
            .finish(owner(2), new.ticket, Ok(Outcome::CatalogReachable))
            .is_none());
        let third = s.click(owner(2), Action::Fetch, draft()).unwrap();
        assert!(s.finish(owner(3), third.ticket, models(vec![])).is_none());
        let last = s.click(owner(3), Action::Fetch, draft()).unwrap();
        s.retire();
        assert!(s.finish(owner(3), last.ticket, models(vec![])).is_none());
    }
    #[test]
    fn catalog_bounds_do_not_publish_partial_or_unsafe_options() {
        assert!(matches!(models(vec![]),Ok(Outcome::Models(rows)) if rows.is_empty()));
        assert!(
            matches!(models(vec!["本地:7b".into()]),Ok(Outcome::Models(rows)) if rows==["本地:7b"])
        );
        assert!(matches!(
            models(vec!["x".repeat(257)]),
            Err(Refusal::InvalidList)
        ));
        assert!(matches!(
            models(vec!["a\nb".into()]),
            Err(Refusal::InvalidList)
        ));
        assert!(matches!(
            models(vec!["x".into(), "x".into()]),
            Err(Refusal::InvalidList)
        ));
        assert!(matches!(
            models((0..513).map(|n| n.to_string())),
            Err(Refusal::InvalidList)
        ));
    }
}
