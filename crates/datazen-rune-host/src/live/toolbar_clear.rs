//! Worker-owned toolbar Clear review tickets. Never a path-based API.
use datazen_ui_api::toolbar_query_history_clear::{
    ToolbarHistoryClearRequestedScope as Scope, ToolbarHistoryClearTicket as Nonce,
};

pub(super) enum Action {
    Review(Scope),
    Confirm(Nonce),
    Cancel(Option<Nonce>),
}

#[cfg(unix)]
mod unix {
    use super::{Action, Nonce, Scope};
    use crate::history::{
        FileQueryHistory, ToolbarHistoryClearCommitError, ToolbarHistoryClearReview,
        ToolbarHistoryClearScope,
    };
    use crate::live::{navigator_objects, LiveSession, QueuedSqlAdmission, QueuedSqlOwner};
    use datazen_ui_api::toolbar_query_history_clear::{
        ToolbarHistoryClearError as Error, ToolbarHistoryClearOutcome as Outcome,
        ToolbarHistoryClearOwner as Owner,
    };
    use std::{
        path::Path,
        sync::Mutex,
        time::{Duration, Instant},
    };

    const LIFETIME: Duration = Duration::from_secs(120);
    const MAX_IDENTITY_BYTES: usize = 512;

    #[derive(Default)]
    pub(in crate::live) struct Controller {
        ticket: Option<Ticket>,
    }

    struct Ticket {
        owner: Owner,
        session: QueuedSqlOwner,
        scope: Scope,
        nonce: Nonce,
        created: Instant,
        review: ToolbarHistoryClearReview,
    }

    fn identity(raw: &str) -> bool {
        !raw.is_empty() && raw.len() <= MAX_IDENTITY_BYTES && !raw.chars().any(char::is_control)
    }

    fn validate_owner(owner: &Owner) -> Result<(), Error> {
        if owner.epoch == 0
            || !identity(&owner.connection_id)
            || owner.attachment_token.len() != 64
            || !owner
                .attachment_token
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(Error::SessionChanged);
        }
        Ok(())
    }

    fn validate_scope(scope: &Scope, session: &LiveSession, owner: &Owner) -> Result<(), Error> {
        if let Scope::CurrentExactDb { database } = scope {
            if !identity(database)
                || database.trim() != database.as_str()
                || Path::new(database).is_absolute()
                || database.contains('\\')
                || session.database.as_deref() != Some(database.as_str())
                || session.query_database_owner.as_ref().is_some_and(|query_owner| {
                    query_owner.connection_id != owner.connection_id
                        || query_owner.database.as_str() != database.as_str()
                })
            {
                return Err(Error::InvalidScope);
            }
        }
        Ok(())
    }

    fn validate_session(
        session: &LiveSession,
        owner: &Owner,
        expected: &QueuedSqlOwner,
        scope: &Scope,
    ) -> Result<(), Error> {
        if expected.connection != owner.connection_id
            || expected.generation != owner.session_generation
            || QueuedSqlAdmission::snapshot(session).as_ref() != Some(expected)
        {
            return Err(Error::SessionChanged);
        }
        validate_scope(scope, session, owner)
    }

    fn capture(
        live: &Mutex<LiveSession>,
        owner: &Owner,
        scope: &Scope,
    ) -> Result<QueuedSqlOwner, Error> {
        validate_owner(owner)?;
        let session = live.lock().map_err(|_| Error::SessionChanged)?;
        let expected = QueuedSqlAdmission::snapshot(&session).ok_or(Error::SessionChanged)?;
        validate_session(&session, owner, &expected, scope)?;
        let attachment = navigator_objects::attachment(&session).ok_or(Error::SessionChanged)?;
        if attachment.connection != owner.connection_id
            || attachment.attachment_token != owner.attachment_token
            || attachment.generation != owner.session_generation
        {
            return Err(Error::SessionChanged);
        }
        Ok(expected)
    }

    fn checked_scope(scope: &Scope) -> ToolbarHistoryClearScope {
        match scope {
            Scope::CurrentExactDb { database } => {
                ToolbarHistoryClearScope::CurrentExactDb(database.clone())
            }
            Scope::AllForConnection => ToolbarHistoryClearScope::AllForConnection,
        }
    }

    fn review_error(error: datazen::history::HistoryError) -> Error {
        match error.message.as_str() {
            "The requested query history scope is unavailable." => Error::InvalidScope,
            "Query history changed before commit." => Error::Stale,
            _ => Error::Unavailable,
        }
    }

    fn commit_error(error: ToolbarHistoryClearCommitError) -> Error {
        match error {
            ToolbarHistoryClearCommitError::NothingToClear => Error::NothingToClear,
            ToolbarHistoryClearCommitError::Stale => Error::Stale,
            ToolbarHistoryClearCommitError::Busy => Error::Busy,
            ToolbarHistoryClearCommitError::Unauthorized => Error::SessionChanged,
            ToolbarHistoryClearCommitError::Unavailable => Error::Unavailable,
        }
    }

    impl Controller {
        pub(in crate::live) fn handle(
            &mut self,
            history: &FileQueryHistory,
            live: &Mutex<LiveSession>,
            owner: Owner,
            action: Action,
        ) -> Result<Outcome, Error> {
            if self
                .ticket
                .as_ref()
                .is_some_and(|ticket| ticket.created.elapsed() >= LIFETIME)
            {
                self.ticket = None;
            }
            match action {
                Action::Review(scope) => {
                    let session = capture(live, &owner, &scope)?;
                    if self
                        .ticket
                        .as_ref()
                        .is_some_and(|ticket| ticket.session != session)
                    {
                        // The old attachment is gone; its proof can never be used.
                        self.ticket = None;
                    }
                    if self.ticket.is_some() {
                        return Err(Error::Busy);
                    }
                    let review = history
                        .preview_toolbar_history_clear(&owner.connection_id, checked_scope(&scope));
                    // Recheck even after a read error, without holding the session
                    // lock while the review examines the disk document.
                    {
                        let current = live.lock().map_err(|_| Error::SessionChanged)?;
                        validate_session(&current, &owner, &session, &scope)?;
                    }
                    let review = review.map_err(review_error)?;
                    let count = review.count();
                    let ticket = if count == 0 {
                        None
                    } else {
                        let nonce = Nonce::from_host_bytes(*uuid::Uuid::new_v4().as_bytes());
                        self.ticket = Some(Ticket {
                            owner,
                            session,
                            scope,
                            nonce: nonce.clone(),
                            created: Instant::now(),
                            review,
                        });
                        Some(nonce)
                    };
                    Ok(Outcome::Reviewed { count, ticket })
                }
                Action::Confirm(nonce) => {
                    if !self.matches(&owner, Some(&nonce)) {
                        return Err(Error::Stale);
                    }
                    let Ticket {
                        session,
                        scope,
                        created,
                        review,
                        ..
                    } = self.ticket.take().ok_or(Error::Stale)?;
                    // Exact confirmation is single-use even on failure.
                    {
                        let current = live.lock().map_err(|_| Error::SessionChanged)?;
                        validate_session(&current, &owner, &session, &scope)?;
                    }
                    let count = history
                        .commit_toolbar_history_clear(review, || {
                            // The core holds its cache and disk sidecar here. Never
                            // block taking the session lock in the opposite order.
                            // The returned guard stays alive through atomic rename.
                            if created.elapsed() >= LIFETIME {
                                return None;
                            }
                            let current = live.try_lock().ok()?;
                            validate_session(&current, &owner, &session, &scope).ok()?;
                            Some(current)
                        })
                        .map_err(commit_error)?;
                    Ok(Outcome::Committed { count })
                }
                Action::Cancel(nonce) => {
                    // Retire only the exact epoch, even if its attachment is gone.
                    // An earlier UI dismissal cannot touch a newer ticket.
                    if !self.matches(&owner, nonce.as_ref()) {
                        return Err(Error::Stale);
                    }
                    self.ticket = None;
                    Ok(Outcome::Canceled)
                }
            }
        }

        fn matches(&self, owner: &Owner, nonce: Option<&Nonce>) -> bool {
            self.ticket.as_ref().is_some_and(|ticket| {
                &ticket.owner == owner && nonce.is_none_or(|nonce| &ticket.nonce == nonce)
            })
        }
    }
}

#[cfg(unix)]
pub(super) use unix::Controller;
