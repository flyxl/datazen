//! History purge decisions for the shared settings contract.
//! The mounted native cleanup uses reviewed requests in behavior_live.

pub use crate::commands::history::HistoryPurgeScope;
use crate::hooks::confirm_dialog::{ConfirmDialogState, ConfirmOptionsVm};
use crate::i18n::t;
use crate::ui::confirm_dialog::ConfirmKind;
use rune::TextEdit;

/// React `RETENTION_PRESETS`.
pub const RETENTION_PRESETS: [u32; 3] = [7, 30, 90];

/// React `RetentionMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RetentionMode {
    #[default]
    Preset,
    Custom,
    ClearAll,
}

/// The result line (React `message`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CleanupMessage {
    Success { count: u32 },
    Error { text: String },
}

/// What `handleRun` decided (the state machine's two-phase run).
#[derive(Clone, Debug, PartialEq)]
pub enum CleanupRunDecision {
    /// No scope is checked: the noScope error line, nothing runs.
    NoScope,
    /// The purge to run, with its confirm message — the host shows the
    /// confirm (the T038 host), and on OK calls
    /// [`DataCleanupSectionState::begin_purge`] then delivers the
    /// result through [`DataCleanupSectionState::note_purge_result`].
    Confirm {
        scope: HistoryPurgeScope,
        retain_days: Option<u32>,
        message: String,
    },
}

/// The section's state (React's useState fields, owned).
#[derive(Clone, Default)]
pub struct DataCleanupSectionState {
    pub scope_query: bool,
    pub scope_workflow: bool,
    pub retention_mode: RetentionMode,
    pub preset_days: u32,
    /// The custom field's edit (the number input).
    pub custom_days: TextEdit,
    pub busy: bool,
    pub message: Option<CleanupMessage>,
    /// The warning confirm (`useConfirmDialog`'s instance).
    pub confirm: ConfirmDialogState,
}

impl DataCleanupSectionState {
    /// React's initial state (the derived Default is all-zero; this is
    /// the hook's mount values).
    pub fn new() -> Self {
        Self {
            scope_query: true,
            scope_workflow: true,
            retention_mode: RetentionMode::Preset,
            preset_days: 30,
            custom_days: TextEdit::new("30".to_owned()),
            busy: false,
            message: None,
            confirm: ConfirmDialogState::default(),
        }
    }

    /// `resolveScope`: both → all; one → its own; none → no scope.
    pub fn resolve_scope(&self) -> Option<HistoryPurgeScope> {
        match (self.scope_query, self.scope_workflow) {
            (true, true) => Some(HistoryPurgeScope::All),
            (true, false) => Some(HistoryPurgeScope::Query),
            (false, true) => Some(HistoryPurgeScope::Workflow),
            (false, false) => None,
        }
    }

    /// The custom days, parsed and clamped (`Math.min(365, Math.max(1,
    /// customDays))`; `Number(...) || 1` — unparsable/zero reads 1).
    pub fn custom_days_value(&self) -> u32 {
        let parsed: f64 = self.custom_days.text.trim().parse().unwrap_or(1.0);
        parsed.clamp(1.0, 365.0) as u32
    }

    /// The custom field's edit (the mode flips to custom, React's
    /// onChange half).
    pub fn set_custom_days(&mut self, raw: &str) {
        self.retention_mode = RetentionMode::Custom;
        self.custom_days = TextEdit::new(raw.to_owned());
    }

    /// Focusing the custom field flips the mode (`onFocus`).
    pub fn focus_custom(&mut self) {
        self.retention_mode = RetentionMode::Custom;
    }

    /// A preset press: the mode flips to preset with that day count.
    pub fn select_preset(&mut self, days: u32) {
        self.retention_mode = RetentionMode::Preset;
        self.preset_days = days;
    }

    /// The clear-all radio press.
    pub fn select_clear_all(&mut self) {
        self.retention_mode = RetentionMode::ClearAll;
    }

    /// `handleRun`'s decision half: the scope guard, the resolved
    /// retain days, and the confirm message (the armed request).
    pub fn begin_run(&mut self) -> CleanupRunDecision {
        let Some(scope) = self.resolve_scope() else {
            self.message = Some(CleanupMessage::Error {
                text: t("settings.dataCleanup.noScope").to_owned(),
            });
            return CleanupRunDecision::NoScope;
        };
        let retain_days = match self.retention_mode {
            RetentionMode::ClearAll => None,
            RetentionMode::Custom => Some(self.custom_days_value()),
            RetentionMode::Preset => Some(self.preset_days),
        };
        let message = match retain_days {
            None => t("settings.dataCleanup.confirmClearAll").to_owned(),
            Some(days) => {
                t("settings.dataCleanup.confirmMessage").replace("{days}", &days.to_string())
            }
        };
        let id = self.confirm.open(ConfirmOptionsVm {
            title: t("settings.dataCleanup.confirmTitle").to_owned(),
            message,
            kind: ConfirmKind::Warning,
            ..ConfirmOptionsVm::default()
        });
        let _ = id;
        CleanupRunDecision::Confirm {
            scope,
            retain_days,
            message: t("settings.dataCleanup.confirmTitle").to_owned(),
        }
    }

    /// The confirm answered OK: enter busy, clear the message (the
    /// purge's scope/retainDays are the host's to execute).
    pub fn begin_purge(&mut self) {
        self.busy = true;
        self.message = None;
    }

    /// The purge settled: the count on success (the success line's
    /// `{count}`), the generic error on failure — busy clears either
    /// way (`finally`).
    pub fn note_purge_result(&mut self, result: Option<u32>) {
        self.busy = false;
        self.message = Some(match result {
            Some(count) => CleanupMessage::Success { count },
            None => CleanupMessage::Error {
                text: t("settings.dataCleanup.error").to_owned(),
            },
        });
    }

    /// The confirm's resolution hook (the T038 pattern): OK proceeds.
    pub fn resolve_confirm(&mut self, result: bool) -> bool {
        matches!(self.confirm.answer_pending(result), Some(true))
    }
}
