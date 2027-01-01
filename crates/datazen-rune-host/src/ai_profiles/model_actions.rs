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
mod tests;
