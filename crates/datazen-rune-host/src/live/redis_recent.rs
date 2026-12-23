//! Serialized foreground attachment and one-use Overview visit witness.
use super::{retained_redis, LiveSession};
use datazen_ui_api::native_kv::{
    KvDetail, KvOverviewRecentEntry, KvOverviewRecentOp, KvOverviewRecentReply, KvRead,
    RedisKeyType,
};
use std::sync::{Arc, Mutex};

#[cfg(unix)]
use crate::{
    store::redis_recent::{RecentGrant, RecentKey, RecentKind, RecentRowRevision},
    FileConnectionRepository,
};

#[derive(Default)]
pub(super) struct Recent {
    #[cfg(unix)]
    storage: Storage,
    pending: Option<Visit>,
}

#[cfg(unix)]
#[derive(Default)]
pub(super) enum Storage {
    #[default]
    SessionOnly,
    Unavailable,
    Opened {
        repo: Arc<FileConnectionRepository>,
        revision: RecentRowRevision,
    },
    Granted {
        repo: Arc<FileConnectionRepository>,
        grant: RecentGrant,
    },
}

struct Visit {
    connection: String,
    epoch: u32,
    activation: u32,
    request_id: u64,
    #[cfg(unix)]
    entry: RecentKey,
}

impl Recent {
    #[cfg(unix)]
    pub(super) fn activated(&mut self, storage: Storage) {
        self.pending = None;
        self.storage = storage;
    }

    #[cfg(unix)]
    pub(super) fn delete_ticket(
        &self,
    ) -> Option<Arc<crate::store::saved_delete::SavedDeleteTicket>> {
        match &self.storage {
            Storage::Granted { grant, .. } => grant.delete_ticket(),
            _ => None,
        }
    }

    pub(super) fn begin_detail(&mut self) {
        self.pending = None;
    }

    pub(super) fn observe(
        &mut self,
        live: &Arc<Mutex<LiveSession>>,
        request: &KvRead,
        activation: u32,
        key: &str,
        detail: &KvDetail,
    ) {
        #[cfg(unix)]
        {
            if matches!(&self.storage, Storage::SessionOnly | Storage::Unavailable)
                || detail.ttl == -2
                || key.len() > 4096
                || retained_redis::activation(
                    live,
                    &request.connection_id,
                    request.session_generation,
                ) != Some(activation)
            {
                return;
            }
            let Some(db) = request.db_index else {
                return;
            };
            let Ok(elapsed) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            else {
                return;
            };
            let Ok(visited_ms) = elapsed.as_millis().try_into() else {
                return;
            };
            let kind = match detail.key_type.as_str() {
                "string" => RecentKind::String,
                "hash" => RecentKind::Hash,
                "list" => RecentKind::List,
                "set" => RecentKind::Set,
                "zset" => RecentKind::Zset,
                "stream" => RecentKind::Stream,
                _ => RecentKind::Unknown,
            };
            self.pending = Some(Visit {
                connection: request.connection_id.clone(),
                epoch: request.session_generation,
                activation,
                request_id: request.request_id,
                entry: RecentKey {
                    db,
                    key: key.into(),
                    kind,
                    visited_ms,
                },
            });
        }
        #[cfg(not(unix))]
        let _ = (live, request, activation, key, detail);
    }

    pub(super) fn execute(
        &mut self,
        request: &KvRead,
        activation: u32,
        op: &KvOverviewRecentOp,
    ) -> KvOverviewRecentReply {
        use KvOverviewRecentReply::*;
        if request.db_index.is_some() {
            return Unavailable;
        }
        #[cfg(not(unix))]
        {
            let _ = (activation, op);
            SessionOnly
        }
        #[cfg(unix)]
        {
            if matches!(op, KvOverviewRecentOp::Clear) {
                self.pending = None;
            }
            let visit = match op {
                KvOverviewRecentOp::ConfirmVisit { detail_request_id } => {
                    Some(self.pending.take().filter(|visit| {
                        visit.connection == request.connection_id
                            && visit.epoch == request.session_generation
                            && visit.activation == activation
                            && visit.request_id == *detail_request_id
                    }))
                }
                _ => None,
            };
            if matches!(&self.storage, Storage::SessionOnly) {
                return SessionOnly;
            }
            if matches!(visit, Some(None)) {
                return Unavailable;
            }
            let storage = std::mem::replace(&mut self.storage, Storage::Unavailable);
            let (repo, grant, loaded) = match storage {
                Storage::Opened { repo, revision } => {
                    if !repo.redis_recent_default_eligible() {
                        return SessionOnly;
                    }
                    let Ok((grant, entries)) = repo.acquire_redis_recent(revision) else {
                        return Unavailable;
                    };
                    (repo, grant, Some(entries))
                }
                Storage::Granted { repo, grant } => (repo, grant, None),
                _ => return Unavailable,
            };
            if !repo.redis_recent_default_eligible() {
                return SessionOnly;
            }
            let (answer, grant) = match op {
                KvOverviewRecentOp::Load => {
                    let entries = match loaded {
                        Some(entries) => Ok(entries),
                        None => repo.load_redis_recent(&grant),
                    };
                    let Ok(entries) = entries else {
                        return Unavailable;
                    };
                    (Loaded(entries.into_iter().map(to_dto).collect()), grant)
                }
                KvOverviewRecentOp::Clear => {
                    let Ok(new_grant) = repo.clear_redis_recent(&grant) else {
                        return Unavailable;
                    };
                    (Cleared, new_grant)
                }
                KvOverviewRecentOp::ConfirmVisit { .. } => {
                    let Some(Some(visit)) = visit else {
                        return Unavailable;
                    };
                    if repo.record_redis_recent(&grant, visit.entry).is_err() {
                        return Unavailable;
                    }
                    (VisitSaved, grant)
                }
            };
            self.storage = Storage::Granted { repo, grant };
            answer
        }
    }
}

#[cfg(unix)]
fn to_dto(entry: RecentKey) -> KvOverviewRecentEntry {
    let kind = match entry.kind {
        RecentKind::String => RedisKeyType::String,
        RecentKind::Hash => RedisKeyType::Hash,
        RecentKind::List => RedisKeyType::List,
        RecentKind::Set => RedisKeyType::Set,
        RecentKind::Zset => RedisKeyType::SortedSet,
        RecentKind::Stream => RedisKeyType::Stream,
        RecentKind::Unknown => RedisKeyType::Any,
    };
    KvOverviewRecentEntry {
        db: entry.db,
        key: entry.key,
        kind,
        visited_ms: entry.visited_ms,
    }
}
