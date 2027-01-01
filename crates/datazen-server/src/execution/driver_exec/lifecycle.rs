//! Physical ownership and close/reclaimer duties of the existing Server
//! resource table. No pool, parallel recovery map, or budget ledger is minted.
use super::*;
use std::sync::{MutexGuard, RwLockReadGuard, RwLockWriteGuard};

pub(super) fn read_rows<T>(map: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    map.read().unwrap_or_else(|error| error.into_inner())
}
pub(super) fn write_rows<T>(map: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    map.write().unwrap_or_else(|error| error.into_inner())
}

fn lifecycle_error(
    error: datazen::execution::runtime::resource::ResourceError,
) -> rc::ProviderError {
    rc::ProviderError::CleanupFailed(error.to_string())
}

impl Resource {
    fn lifecycle(&self) -> MutexGuard<'_, PhysicalLeaseLifecycle> {
        self.lifecycle
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    pub(super) fn available(&self) -> bool {
        self.binding.is_some() && self.lifecycle().can_borrow() && !self.handle.is_closed()
    }

    pub(super) fn mark_in_use(&self) -> Result<(), rc::ProviderError> {
        self.lifecycle().mark_in_use().map_err(lifecycle_error)
    }

    pub(super) fn claim_close(&self) -> Result<bool, rc::ProviderError> {
        self.lifecycle().claim_close().map_err(lifecycle_error)
    }

    pub(super) fn quarantine_without_close(&self) -> Result<(), rc::ProviderError> {
        self.lifecycle()
            .quarantine_without_close()
            .map_err(lifecycle_error)
    }
}

/// A dropped future retains, rather than forgets, the real close obligation.
/// Only an unexposed acquire or an actual attempted close may be automatically
/// verified later; an unresolved transaction/protocol refusal may not.
pub(super) struct CloseObligation<'a> {
    resource: &'a Resource,
    verify_if_abandoned: bool,
    settled: bool,
}

impl<'a> CloseObligation<'a> {
    pub(super) fn new(resource: &'a Resource, verify_if_abandoned: bool) -> Self {
        Self {
            resource,
            verify_if_abandoned,
            settled: false,
        }
    }

    pub(super) fn settled(mut self) {
        self.settled = true;
    }
}

impl Drop for CloseObligation<'_> {
    fn drop(&mut self) {
        if self.settled {
            return;
        }
        let mut lifecycle = self.resource.lifecycle();
        if lifecycle.state().is_terminal() {
            return;
        }
        let result = if self.verify_if_abandoned {
            lifecycle.record_close(false, Instant::now())
        } else {
            lifecycle.quarantine_without_close()
        };
        if result.is_err() {
            tracing::error!("abandoned physical close obligation could not be recorded");
        }
    }
}

impl ServerDriverExecBackend {
    pub(super) fn register_resource(&self, resource: Arc<Resource>) -> String {
        let mut rows = write_rows(&self.resources);
        loop {
            let id = uuid::Uuid::new_v4().to_string();
            if let std::collections::hash_map::Entry::Vacant(slot) = rows.entry(id.clone()) {
                slot.insert(resource);
                return id;
            }
        }
    }

    pub(super) fn raw_resource(&self, id: &str) -> Result<Arc<Resource>, rc::ProviderError> {
        read_rows(&self.resources).get(id).cloned().ok_or_else(|| {
            rc::ProviderError::SessionLost("physical resource no longer exists".into())
        })
    }

    pub(super) fn resource(&self, id: &str) -> Result<Arc<Resource>, rc::ProviderError> {
        let resource = self.raw_resource(id)?;
        if !resource.available() {
            return Err(rc::ProviderError::SessionLost(
                "physical resource is closing or quarantined".into(),
            ));
        }
        Ok(resource)
    }

    pub(super) fn unbind_by_resource(&self, resource_id: &str) {
        write_rows(&self.by_session).retain(|_, bound| bound != resource_id);
    }

    /// Only callers that already own the initial close or a verification
    /// claim enter here. Provider closure and its budget acknowledgement
    /// remain the sole proof; an absent handle is not a success receipt.
    pub(super) async fn close_physical(
        &self,
        id: &str,
        mut obligation: CloseObligation<'_>,
    ) -> Result<CloseResourceOutcome, rc::ProviderError> {
        obligation.verify_if_abandoned = true;
        let resource = obligation.resource;
        let confirmed = matches!(
            resource.provider.close_resource(&resource.handle).await,
            Ok(ds::CloseDisposition::Closed)
        ) && resource.handle.is_closed();
        resource
            .lifecycle()
            .record_close(confirmed, Instant::now())
            .map_err(lifecycle_error)?;
        obligation.settled();
        if confirmed {
            let mut rows = write_rows(&self.resources);
            if rows
                .get(id)
                .is_some_and(|row| std::ptr::eq(row.as_ref(), resource))
            {
                rows.remove(id);
            }
            Ok(CloseResourceOutcome::Closed)
        } else {
            tracing::warn!("driver close unconfirmed; retaining resource and budget obligation");
            Ok(CloseResourceOutcome::Undecidable {
                reason: "driver close unconfirmed",
            })
        }
    }

    pub(in crate::execution) async fn reclaim_resources_due(&self, now: Instant) {
        // Snapshot the actual owners without holding a map lock across a
        // lifecycle lock or any driver await. The existing row arbitrates the claim.
        let rows: Vec<_> = read_rows(&self.resources)
            .iter()
            .filter(|(_, row)| {
                row.lifecycle().state()
                    == datazen::execution::runtime::resource::LeaseState::Quarantined
            })
            .map(|(id, row)| (id.clone(), row.clone()))
            .collect();
        for (id, row) in rows {
            if !row.lifecycle().claim_close_verification(now) {
                continue;
            }
            if self
                .close_physical(&id, CloseObligation::new(&row, true))
                .await
                .is_err()
            {
                tracing::warn!("physical close verification failed");
            }
        }
    }
}
