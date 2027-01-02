//! Startup consent review and native context-opening authority.
use std::sync::Mutex;

#[cfg(target_os = "linux")]
pub(super) struct StartupDiagnosticsPort {
    // Hold the launch-approved root, never a user-supplied path or env value.
    pub(super) profile: crate::startup_diagnostics_consent::ProfileAnchor,
    review: Mutex<Option<StartupDiagnosticsReview>>,
    #[cfg(feature = "native-ai-context-portal")]
    pub(super) context_open: crate::native_ai_context_open::ContextOpen,
}

#[cfg(target_os = "linux")]
struct StartupDiagnosticsReview {
    token: String,
    revision: crate::startup_diagnostics_consent::ConsentRevision,
    enable: bool,
}

#[cfg(target_os = "linux")]
impl StartupDiagnosticsPort {
    pub(super) fn new(profile: crate::startup_diagnostics_consent::ProfileAnchor) -> Self {
        Self {
            profile,
            review: Mutex::new(None),
            #[cfg(feature = "native-ai-context-portal")]
            context_open: Default::default(),
        }
    }

    pub(super) fn read(&self) -> datazen_ui_api::NativeStartupDiagnosticsStatus {
        use crate::startup_diagnostics_consent::ConsentState as State;
        use datazen_ui_api::NativeStartupDiagnosticsStatus as Status;
        use std::sync::TryLockError;

        let mut slot = match self.review.try_lock() {
            Ok(slot) => slot,
            Err(TryLockError::WouldBlock) => return Status::Busy,
            Err(TryLockError::Poisoned(_)) => return Status::Unavailable,
        };
        // A new read replaces this adapter's only review. Even a failed or
        // passive reread revokes the previously displayed action.
        *slot = None;
        let Some(profile) = self.profile.renew_existing() else {
            return Status::Unavailable;
        };
        let mut issue_token = |revision, enable| {
            use rand::{rngs::OsRng, RngCore};
            let mut bytes = [0; 16];
            OsRng.try_fill_bytes(&mut bytes).ok()?;
            let token = uuid::Uuid::from_bytes(bytes).to_string();
            *slot = Some(StartupDiagnosticsReview {
                token: token.clone(),
                revision,
                enable,
            });
            Some(token)
        };
        match profile.read_consent() {
            State::NotConfigured(revision) => Status::NotConfigured {
                enable_token: issue_token(revision, true),
            },
            State::Disabled(revision) => Status::Disabled {
                enable_token: issue_token(revision, true),
            },
            State::Enabled(revision) => Status::Enabled {
                disable_token: issue_token(revision, false),
            },
            State::Busy => Status::Busy,
            State::Unavailable => Status::Unavailable,
        }
    }

    pub(super) fn save(
        &mut self,
        token: &str,
        enable: bool,
    ) -> datazen_ui_api::NativeStartupDiagnosticsWrite {
        use crate::startup_diagnostics_consent::ConsentPersistence as Persistence;
        use datazen_ui_api::NativeStartupDiagnosticsWrite as Outcome;

        let Ok(slot) = self.review.get_mut() else {
            return Outcome::Unavailable;
        };
        // Consume once, before any disk operation. A route dismissal, cross-
        // adapter token, stale review, or opposite action has no authority.
        let Some(review) = slot
            .take()
            .filter(|review| review.token == token && review.enable == enable)
        else {
            return Outcome::Stale;
        };
        let Some(profile) = self.profile.renew_existing() else {
            return Outcome::Unavailable;
        };
        match profile.persist_consent(&review.revision, enable) {
            Persistence::Saved => Outcome::Saved,
            Persistence::SavedDurabilityUnknown => Outcome::SavedDurabilityUnknown,
            Persistence::Unchanged => Outcome::Unchanged,
            Persistence::Stale => Outcome::Stale,
            Persistence::Busy => Outcome::Busy,
            Persistence::Unavailable => Outcome::Unavailable,
        }
    }

    pub(super) fn invalidate(&mut self) {
        if let Ok(slot) = self.review.get_mut() {
            *slot = None;
        }
    }
}
