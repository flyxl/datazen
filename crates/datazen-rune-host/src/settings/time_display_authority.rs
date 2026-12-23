//! Private Linux settings port. Only a verified, already-open default
//! profile may supply this authority. No environment lookup, UI route, worker
//! thread, or automatic startup read/write is started here.

pub(crate) use super::TimeDisplayLease;
use super::{
    next_revision, FileSettingsRepository, Profile, TimeDisplayEpoch, TimeDisplayPreference,
    TimeDisplayRefusal,
};
use crate::startup_diagnostics_consent::ProfileAnchor;
use std::num::NonZeroU64;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

const REVIEW_LIMIT: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AuthorityFailure {
    Busy,
    Refused,
    Stale,
    Persistence,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ReviewedSettings {
    pub(crate) revision: NonZeroU64,
    pub(crate) enabled: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SaveOutcome {
    Saved { enabled: bool },
    Unchanged { enabled: bool },
}

struct Review {
    revision: NonZeroU64,
    issued: Instant,
    observed: TimeDisplayPreference,
}

#[derive(Default)]
struct State {
    checking: bool,
    committed: Option<TimeDisplayPreference>,
    review: Option<Review>,
    epoch: TimeDisplayEpoch,
}

pub(crate) struct TimeDisplayAuthority {
    launch: ProfileAnchor,
    profile: Arc<Profile>,
    repository: FileSettingsRepository,
    operations: Mutex<()>,
    state: Mutex<State>,
}

impl TimeDisplayAuthority {
    /// Caller must attach this only to the real Native file adapter that
    /// already approved this persisted default profile's connection store.
    pub(crate) fn from_approved_profile(owner: &ProfileAnchor, data_dir: &Path) -> Option<Self> {
        if !owner.app_root_matches(data_dir) {
            return None;
        }
        let launch = owner.try_clone_current()?;
        let path = crate::settings::settings_path(data_dir);
        let profile =
            Arc::new(Profile::from_pinned_root(data_dir, launch.try_clone_current_root()?).ok()?);
        if !launch.is_current() {
            return None;
        }
        Some(Self {
            launch,
            profile,
            repository: FileSettingsRepository::open(&path),
            operations: Mutex::new(()),
            state: Mutex::new(State::default()),
        })
    }

    pub(crate) fn cached_settings(&self) -> Result<bool, AuthorityFailure> {
        let state = self.try_state()?;
        state
            .committed
            .as_ref()
            .map(TimeDisplayPreference::enabled)
            .ok_or(AuthorityFailure::Refused)
    }

    pub(crate) fn try_current(&self) -> Option<TimeDisplayLease> {
        self.try_state().ok()?.epoch.lease()
    }

    pub(crate) fn try_owns(&self, lease: &TimeDisplayLease) -> bool {
        self.with_owned(lease, || ()).is_some()
    }

    /// Hold only the in-memory lease guard for short, synchronous result
    /// publication. The callback must not perform I/O, await, or re-enter
    /// preference authority. Receipt and consumer-specific checks remain
    /// the caller's responsibility.
    pub(crate) fn with_owned<T>(
        &self,
        lease: &TimeDisplayLease,
        f: impl FnOnce() -> T,
    ) -> Option<T> {
        let state = self.try_state().ok()?;
        state.epoch.owns(lease).then(f)
    }

    /// Worker path: verify current persisted preference before starting
    /// presentation-aware work and before accepting its result. This
    /// cannot be used as an I/O operation in the render loop.
    pub(crate) fn refresh(&self) -> Result<Option<TimeDisplayLease>, AuthorityFailure> {
        let mut operation = self.begin()?;
        let observed = self.read_current();
        let state = operation.finish(&observed)?;
        observed.map(|_| state.epoch.lease()).map_err(read_failure)
    }

    /// Explicit editor review, never passive paint. At most one outstanding
    /// token is retained; re-review replaces it and an error clears it.
    pub(crate) fn begin_review(&self) -> Result<ReviewedSettings, AuthorityFailure> {
        let mut operation = self.begin()?;
        self.state_lock()?.review = None;
        let observed = self.read_current();
        let mut state = operation.finish(&observed)?;
        let observed = observed.map_err(read_failure)?;
        let revision = next_revision().ok_or(AuthorityFailure::Refused)?;
        let enabled = observed.enabled();
        state.review = Some(Review {
            revision,
            issued: Instant::now(),
            observed,
        });
        Ok(ReviewedSettings { revision, enabled })
    }

    pub(crate) fn retire_review(&self, expected: NonZeroU64) {
        if let Ok(mut state) = self.state_lock() {
            if state
                .review
                .as_ref()
                .is_some_and(|review| review.revision == expected)
            {
                state.review = None;
            }
        }
    }

    /// Explicit editor Save. Consume the exact matching token before I/O.
    /// A busy operation did not accept a Save; other outcomes are final for
    /// the matched token. A replay or unrelated token cannot consume a
    /// different genuine review.
    pub(crate) fn save(
        &self,
        expected: NonZeroU64,
        enabled: bool,
    ) -> Result<SaveOutcome, AuthorityFailure> {
        let mut operation = self.begin()?;
        let review = {
            let mut state = self.state_lock()?;
            if state.review.as_ref().map(|review| review.revision) != Some(expected) {
                return Err(AuthorityFailure::Stale);
            }
            state.review.take().ok_or(AuthorityFailure::Stale)?
        };
        if review.issued.elapsed() > REVIEW_LIMIT {
            return Err(AuthorityFailure::Stale);
        }

        let prior = review.observed.enabled();
        // The anchor may be renewed for an ordinary connections update, but
        // neither this authority nor its repository adopts a replacement root.
        let saved = self.approved_action(|checked| {
            self.repository.save_pinned_time_display(
                &self.profile,
                &review.observed,
                enabled,
                || require_current(checked),
            )
        });
        match saved {
            Ok(preference) => {
                drop(operation.finish(&Ok(preference))?);
                Ok(if prior == enabled {
                    SaveOutcome::Unchanged { enabled }
                } else {
                    SaveOutcome::Saved { enabled }
                })
            }
            Err(error) => {
                // Reconcile an external/stale change before making another
                // presentation claim. If anything is unverified, stay raw.
                // In particular, a failed Save may already have observed an
                // invalid document. Even if it is repaired on the reconcile
                // read, never revive the epoch that preceded this refusal.
                self.state_lock()?.epoch.retire();
                let observed = self.read_current();
                drop(operation.finish(&observed)?);
                Err(write_failure(error))
            }
        }
    }

    fn approved_action<T>(
        &self,
        f: impl FnOnce(&ProfileAnchor) -> Result<T, TimeDisplayRefusal>,
    ) -> Result<T, TimeDisplayRefusal> {
        let checked = self
            .launch
            .renew_existing()
            .ok_or(TimeDisplayRefusal::Stale)?;
        require_current(&checked)?;
        f(&checked)
    }

    fn read_current(&self) -> Result<TimeDisplayPreference, TimeDisplayRefusal> {
        self.approved_action(|checked| {
            let observed = self.repository.read_pinned_time_display(&self.profile)?;
            require_current(checked)?;
            Ok(observed)
        })
    }

    fn try_state(&self) -> Result<MutexGuard<'_, State>, AuthorityFailure> {
        let state = self.state.try_lock().map_err(lock_failure)?;
        if state.checking {
            return Err(AuthorityFailure::Busy);
        }
        Ok(state)
    }

    fn state_lock(&self) -> Result<MutexGuard<'_, State>, AuthorityFailure> {
        self.state.lock().map_err(|_| AuthorityFailure::Refused)
    }

    fn begin(&self) -> Result<Operation<'_>, AuthorityFailure> {
        let exclusive = self.operations.try_lock().map_err(lock_failure)?;
        self.state_lock()?.checking = true;
        Ok(Operation {
            owner: self,
            _exclusive: exclusive,
            finished: false,
        })
    }
}

struct Operation<'a> {
    owner: &'a TimeDisplayAuthority,
    _exclusive: MutexGuard<'a, ()>,
    finished: bool,
}

impl Operation<'_> {
    fn finish(
        &mut self,
        observed: &Result<TimeDisplayPreference, TimeDisplayRefusal>,
    ) -> Result<MutexGuard<'_, State>, AuthorityFailure> {
        let mut state = self.owner.state_lock()?;
        if let (Some(previous), Ok(next)) = (&state.committed, observed) {
            if !previous.same_leaf(next) {
                state.review = None;
            }
        }
        state
            .epoch
            .observe(observed.as_ref().map_err(|error| *error));
        state.committed = observed.as_ref().ok().cloned();
        if state.committed.is_none() {
            state.review = None;
        }
        state.checking = false;
        self.finished = true;
        Ok(state)
    }
}

impl Drop for Operation<'_> {
    fn drop(&mut self) {
        if !self.finished {
            if let Ok(mut state) = self.owner.state.lock() {
                state.checking = false;
            }
        }
    }
}

fn require_current(checked: &ProfileAnchor) -> Result<(), TimeDisplayRefusal> {
    checked
        .is_current()
        .then_some(())
        .ok_or(TimeDisplayRefusal::Stale)
}

fn lock_failure<T>(error: TryLockError<T>) -> AuthorityFailure {
    match error {
        TryLockError::WouldBlock => AuthorityFailure::Busy,
        TryLockError::Poisoned(_) => AuthorityFailure::Refused,
    }
}

fn read_failure(error: TimeDisplayRefusal) -> AuthorityFailure {
    match error {
        TimeDisplayRefusal::Stale => AuthorityFailure::Stale,
        _ => AuthorityFailure::Refused,
    }
}

fn write_failure(error: TimeDisplayRefusal) -> AuthorityFailure {
    match error {
        TimeDisplayRefusal::Stale => AuthorityFailure::Stale,
        TimeDisplayRefusal::Unavailable => AuthorityFailure::Persistence,
        _ => AuthorityFailure::Refused,
    }
}

#[cfg(test)]
#[path = "time_display_authority_tests.rs"]
mod tests;
