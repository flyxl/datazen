//! SQL attachment authority shared by admission and the live worker.

use super::LiveSession;
use std::sync::Mutex;

/// Snapshot the SQL session at host dispatch. Include the driver handle
/// identity as well as generation so a same-ID successor is not conflated
/// with the original pool.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct QueuedSqlOwner {
    pub(super) connection: String,
    pub(super) generation: u32,
    pub(super) handle_id: String,
    pub(super) pool_id: String,
}

/// Same four fields as the owned queue token, but comparison never needs to
/// duplicate connection/handle/pool strings under the current session lock.
#[derive(PartialEq, Eq)]
struct Attachment<'a> {
    connection: &'a str,
    generation: u32,
    handle_id: &'a str,
    pool_id: &'a str,
}

impl<'a> Attachment<'a> {
    fn from_session(session: &'a LiveSession) -> Option<Self> {
        if session.kv_epoch.is_some()
            || session.driver.as_ref()?.driver_category() != datazen_driver_api::DriverCategory::Sql
        {
            return None;
        }
        let handle = session.handle.as_ref()?;
        Some(Self {
            connection: session.connection.as_deref()?,
            generation: session.generation,
            handle_id: &handle.id,
            pool_id: &handle.pool_id,
        })
    }
}

impl QueuedSqlOwner {
    fn attachment(&self) -> Attachment<'_> {
        Attachment {
            connection: &self.connection,
            generation: self.generation,
            handle_id: &self.handle_id,
            pool_id: &self.pool_id,
        }
    }

    pub(super) fn matches(&self, current: &LiveSession) -> bool {
        Attachment::from_session(current) == Some(self.attachment())
    }
}

pub(super) enum QueuedSqlAdmission {
    Legacy,
    ExactSql(Option<QueuedSqlOwner>),
    ExactAsk {
        owner: QueuedSqlOwner,
        default_database: String,
    },
    Unavailable,
}

impl QueuedSqlAdmission {
    pub(super) fn snapshot(session: &LiveSession) -> Option<QueuedSqlOwner> {
        let current = Attachment::from_session(session)?;
        Some(QueuedSqlOwner {
            connection: current.connection.to_owned(),
            generation: current.generation,
            handle_id: current.handle_id.to_owned(),
            pool_id: current.pool_id.to_owned(),
        })
    }

    pub(super) fn capture(live: &Mutex<LiveSession>) -> Self {
        match live.lock() {
            Ok(session) => Self::ExactSql(Self::snapshot(&session)),
            Err(_) => Self::Unavailable,
        }
    }

    pub(super) fn attachment_digest(&self, domain: &[u8]) -> Option<String> {
        use sha2::{Digest, Sha256};

        let Self::ExactSql(Some(owner)) = self else {
            return None;
        };
        let mut digest = Sha256::new();
        digest.update(domain);
        digest.update(owner.generation.to_be_bytes());
        for field in [&owner.connection, &owner.handle_id, &owner.pool_id] {
            digest.update((field.len() as u64).to_be_bytes());
            digest.update(field.as_bytes());
        }
        Some(format!("{:x}", digest.finalize()))
    }

    pub(super) fn edit_review_prefix(&self) -> Result<String, String> {
        // No profile, handle, or pool name leaves the worker. The existing
        // opaque fingerprint carries only its digest and the plan digest.
        self.attachment_digest(b"datazen-native-cell-edit-review-owner-v1")
            .map(|digest| format!("native-review-v1:{digest}:"))
            .ok_or_else(|| "Open the SQL connection and preview the changes again.".into())
    }

    pub(super) fn allows(&self, live: &Mutex<LiveSession>) -> bool {
        match self {
            Self::Legacy => true,
            Self::Unavailable => false,
            _ => live
                .lock()
                .is_ok_and(|session| self.matches_session(&session)),
        }
    }

    /// Check the already locked session. Callers must not release the lock
    /// between this check and obtaining the driver handle for that session.
    pub(super) fn matches_session(&self, session: &LiveSession) -> bool {
        match self {
            Self::Legacy => true,
            Self::Unavailable => false,
            Self::ExactSql(expected) => {
                Attachment::from_session(session)
                    == expected.as_ref().map(QueuedSqlOwner::attachment)
            }
            Self::ExactAsk {
                owner,
                default_database,
            } => owner.matches(session) && session.database.as_ref() == Some(default_database),
        }
    }
}

#[cfg(test)]
mod tests;
