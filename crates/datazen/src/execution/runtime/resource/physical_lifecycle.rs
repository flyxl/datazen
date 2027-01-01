//! The real physical lease's lifecycle, shared by pooled and non-pooled hosts.
//! It contains no driver handle, pool key, budget counter, or additional ledger.

use super::{LeaseState, ResourceError};
use std::time::{Duration, Instant};

const VERIFY_INTERVAL: Duration = Duration::from_secs(300);

enum Verification {
    Unscheduled,
    Scheduled(Instant),
    InFlight,
}

pub struct PhysicalLeaseLifecycle {
    state: LeaseState,
    verification: Verification,
}

impl Default for PhysicalLeaseLifecycle {
    fn default() -> Self {
        Self {
            state: LeaseState::Acquired,
            verification: Verification::Unscheduled,
        }
    }
}

impl PhysicalLeaseLifecycle {
    pub const fn state(&self) -> LeaseState {
        self.state
    }

    pub const fn can_borrow(&self) -> bool {
        matches!(self.state, LeaseState::Acquired | LeaseState::InUse)
    }

    pub(super) fn transition(&mut self, next: LeaseState) -> Result<(), ResourceError> {
        self.state = self.state.transition(next)?;
        Ok(())
    }

    pub fn mark_in_use(&mut self) -> Result<(), ResourceError> {
        match self.state {
            LeaseState::Acquired => self.transition(LeaseState::InUse),
            LeaseState::InUse => Ok(()),
            _ => Err(ResourceError::TransportRefused("lease cannot execute")),
        }
    }

    /// Claim the initial close once; no subsequent use or second close may
    /// race it. A quarantined row is only available to close verification.
    pub fn claim_close(&mut self) -> Result<bool, ResourceError> {
        if !self.can_borrow() {
            return Ok(false);
        }
        self.transition(LeaseState::Closing)?;
        Ok(true)
    }

    /// Protocol/transaction conditions ruled out a physical close attempt.
    /// Preserve the row without scheduling an automatic close.
    pub fn quarantine_without_close(&mut self) -> Result<(), ResourceError> {
        if self.state != LeaseState::Quarantined {
            self.transition(LeaseState::Quarantined)?;
        }
        self.verification = Verification::Unscheduled;
        Ok(())
    }

    /// Record a confirmed close, or a real obligation still to be verified.
    /// Unpublished abandoned acquisitions with no user execution also have a
    /// safe close-only obligation; callers must never fabricate confirmation.
    pub fn record_close(&mut self, confirmed: bool, now: Instant) -> Result<(), ResourceError> {
        let next = if confirmed {
            LeaseState::Closed
        } else {
            LeaseState::Quarantined
        };
        if self.state != next {
            self.transition(next)?;
        }
        self.verification = if confirmed {
            Verification::Unscheduled
        } else {
            Verification::Scheduled(now + VERIFY_INTERVAL)
        };
        Ok(())
    }

    /// Claim verification once even if the close takes longer than an entire
    /// interval. The caller records completion (or an abandoned attempt) to
    /// release the in-flight claim; no elapsed time can reissue the resource.
    pub fn claim_close_verification(&mut self, now: Instant) -> bool {
        if self.state != LeaseState::Quarantined
            || !matches!(self.verification, Verification::Scheduled(at) if at <= now)
        {
            return false;
        }
        self.verification = Verification::InFlight;
        true
    }
}

#[cfg(test)]
mod tests;
