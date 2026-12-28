//! Language pack inventory and fallback ordering. Native previews live in installed_language_packs_live.

use crate::commands::language_packs::{
    list_language_packs_request, LanguagePackRequest, LanguagePackSummary,
};

/// The confirm dialog's subject (React `PendingRemoval`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRemoval {
    /// The pack code awaiting removal.
    pub code: String,
    pub label: String,
    /// Whether the pack is the active language.
    pub is_active: bool,
}

/// What the host executes for a confirmed removal — the ordering IS
/// the contract (the active pack's English fallback persists FIRST).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemovalPlan {
    /// `!pendingRemoval || removing`: nothing happens.
    Refused,
    /// The active pack: persist `language: 'en'` first (the UI
    /// switches before the dictionary drops), then remove the pack,
    /// then unload it from the runtime.
    SwitchToEnglishThenRemove { code: String },
    /// An inactive pack: remove, then unload.
    Remove { code: String },
}

/// The card's state (React's `useState` fields plus the store's
/// delivered projections).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LanguagePacksCardState {
    /// `packs` (the store's list, host-delivered).
    pub packs: Vec<LanguagePackSummary>,
    /// `loaded` (the store's first-fetch flag).
    pub loaded: bool,
    /// `storeError` (the store's own error — shown when the card has
    /// no fresher one).
    pub store_error: Option<String>,
    /// `installOpen`.
    pub install_open: bool,
    /// `pendingRemoval`.
    pub pending_removal: Option<PendingRemoval>,
    /// `removing`.
    pub removing: bool,
    /// `error` (the removal flow's own error).
    pub error: Option<String>,
    /// `settings?.language ?? 'en'` — the host keeps it current.
    pub active_language: String,
}

impl LanguagePacksCardState {
    /// React's start: English, nothing fetched, nothing pending.
    pub fn new() -> Self {
        Self {
            active_language: "en".to_owned(),
            ..Default::default()
        }
    }

    /// The mount effect: the fetch request the host runs (settings can
    /// be opened after a pack was installed in another window — the
    /// list must never be a stale snapshot).
    pub fn on_mount(&self) -> LanguagePackRequest {
        list_language_packs_request()
    }

    /// The store's fetch answer.
    pub fn on_packs(&mut self, packs: Vec<LanguagePackSummary>) {
        self.packs = packs;
        self.loaded = true;
    }

    /// The store's fetch error.
    pub fn on_packs_error(&mut self, message: String) {
        self.store_error = Some(message);
        self.loaded = true;
    }

    /// `requestRemoval(code, label)`: the confirm dialog's subject,
    /// with the active-language answer decided now (the dialog's
    /// description reads it).
    pub fn request_removal(&mut self, code: &str, label: &str) {
        self.error = None;
        self.pending_removal = Some(PendingRemoval {
            code: code.to_owned(),
            label: label.to_owned(),
            is_active: code == self.active_language,
        });
    }

    /// `handleRemove`'s begin: the gate, then the plan. The `removing`
    /// flag is armed for every accepted plan; the host reports back
    /// through `note_remove_ok` / `note_remove_error`.
    pub fn begin_remove(&mut self) -> RemovalPlan {
        let Some(pending) = self.pending_removal.clone() else {
            return RemovalPlan::Refused;
        };
        if self.removing {
            return RemovalPlan::Refused;
        }
        self.removing = true;
        self.error = None;
        if pending.is_active {
            // The English fallback persists FIRST: the settingsStore
            // change drives `startLocaleSync` → `setLocale('en')`, so
            // the UI switches before the dictionary is dropped.
            RemovalPlan::SwitchToEnglishThenRemove { code: pending.code }
        } else {
            RemovalPlan::Remove { code: pending.code }
        }
    }

    /// The removal succeeded: the subject clears (the `removing` flag
    /// ends on both paths — React's `finally`).
    pub fn note_remove_ok(&mut self) {
        self.pending_removal = None;
        self.removing = false;
    }

    /// The removal failed: the message surfaces inline (the dialog
    /// stays open with the subject — a retry is a fresh confirm).
    pub fn note_remove_error(&mut self, message: String) {
        self.error = Some(message);
        self.removing = false;
    }

    /// The dialog's cancel / onClose (gated by `removing` in React:
    /// `onClose={() => (removing ? undefined : setPendingRemoval(null))}`).
    pub fn cancel_removal(&mut self) {
        if !self.removing {
            self.pending_removal = None;
        }
    }

    /// The card's error display: the flow's own error first, the
    /// store's second (`error ?? storeError`).
    pub fn error_display(&self) -> Option<&str> {
        self.error.as_deref().or(self.store_error.as_deref())
    }

    /// The install dialog's open flag.
    pub fn open_install(&mut self) {
        self.install_open = true;
    }

    /// `onClose` of the install dialog.
    pub fn close_install(&mut self) {
        self.install_open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::use_i18n::UseI18n;

    fn pack(code: &str, label: &str, author: Option<&str>) -> LanguagePackSummary {
        LanguagePackSummary {
            code: code.to_owned(),
            label: label.to_owned(),
            version: "1.2.0".to_owned(),
            author: author.map(str::to_owned),
            description: None,
            message_count: 3800,
            file_name: code.to_owned(),
        }
    }

    fn state() -> LanguagePacksCardState {
        LanguagePacksCardState::new()
    }

    #[test]
    fn the_initial_state_is_the_react_initials() {
        let state = state();
        assert_eq!(state.active_language, "en", "settings?.language ?? 'en'");
        assert!(state.packs.is_empty());
        assert!(!state.loaded);
        assert!(state.store_error.is_none());
        assert!(!state.install_open);
        assert!(state.pending_removal.is_none());
        assert!(!state.removing);
        assert!(state.error.is_none());
    }

    #[test]
    fn the_mount_fetch_is_the_list_request() {
        let request = state().on_mount();
        assert_eq!(request.command, "list_language_packs");
        assert_eq!(request.value, serde_json::json!({}));
    }

    #[test]
    fn the_fetch_answer_marks_loaded() {
        let mut state = state();
        state.on_packs(vec![pack("zh-CN", "简体中文", None)]);
        assert!(state.loaded);
        assert_eq!(state.packs.len(), 1);
        let mut state = LanguagePacksCardState::new();
        state.on_packs_error("boom".to_owned());
        assert!(state.loaded, "a failed fetch still answers the flag");
        assert_eq!(state.store_error.as_deref(), Some("boom"));
    }

    #[test]
    fn a_removal_request_decides_active_now() {
        let mut state = state();
        state.active_language = "zh-CN".to_owned();
        state.request_removal("zh-CN", "简体中文");
        assert_eq!(
            state.pending_removal,
            Some(PendingRemoval {
                code: "zh-CN".to_owned(),
                label: "简体中文".to_owned(),
                is_active: true,
            })
        );
        state.request_removal("ja", "日本語");
        assert_eq!(
            state.pending_removal.as_ref().map(|p| p.is_active),
            Some(false)
        );
    }

    #[test]
    fn the_removal_plan_persists_english_first_for_the_active_pack() {
        let mut state = state();
        assert_eq!(
            state.begin_remove(),
            RemovalPlan::Refused,
            "nothing pending"
        );
        state.active_language = "zh-CN".to_owned();
        state.request_removal("zh-CN", "简体中文");
        // A second confirm while removing refuses (React's gate).
        state.removing = true;
        assert_eq!(state.begin_remove(), RemovalPlan::Refused);
        state.removing = false;

        assert_eq!(
            state.begin_remove(),
            RemovalPlan::SwitchToEnglishThenRemove {
                code: "zh-CN".to_owned()
            },
            "the active pack switches the UI to English BEFORE the dictionary drops"
        );
        assert!(state.removing);
        assert!(state.error.is_none(), "the begin clears a stale error");

        // The inactive pack: no language write.
        state.note_remove_ok();
        assert!(state.pending_removal.is_none());
        assert!(!state.removing);
        state.request_removal("ja", "日本語");
        assert_eq!(
            state.begin_remove(),
            RemovalPlan::Remove {
                code: "ja".to_owned()
            }
        );
    }

    #[test]
    fn the_removal_finish_adopts_both_outcomes() {
        let mut state = state();
        state.request_removal("ja", "日本語");
        let _ = state.begin_remove();
        state.note_remove_error("boom".to_owned());
        assert_eq!(state.error.as_deref(), Some("boom"));
        assert!(!state.removing, "the finally ends the flag");
        assert!(
            state.pending_removal.is_some(),
            "the subject stays for a retry"
        );
        state.note_remove_ok();
        assert!(state.pending_removal.is_none());
    }

    #[test]
    fn the_cancel_is_gated_by_removing() {
        let mut state = state();
        state.request_removal("ja", "日本語");
        state.cancel_removal();
        assert!(state.pending_removal.is_none());
        state.request_removal("ja", "日本語");
        state.removing = true;
        state.cancel_removal();
        assert!(state.pending_removal.is_some(), "no dismiss while removing");
    }

    #[test]
    fn the_error_display_prefers_the_flow_error() {
        let mut state = state();
        assert!(state.error_display().is_none());
        state.on_packs_error("store".to_owned());
        assert_eq!(state.error_display(), Some("store"));
        state.error = Some("flow".to_owned());
        assert_eq!(state.error_display(), Some("flow"), "error ?? storeError");
    }

    #[test]
    fn the_install_dialog_flags() {
        let mut state = state();
        state.open_install();
        assert!(state.install_open);
        state.close_install();
        assert!(!state.install_open);
    }

    #[test]
    fn the_i18n_keys_are_the_react_literals() {
        for key in [
            "settings.languagePacks.title",
            "settings.languagePacks.subtitle",
            "settings.languagePacks.installed",
            "settings.languagePacks.emptyHint",
            "settings.languagePacks.install.button",
            "settings.languagePacks.inUse",
            "settings.languagePacks.messageCount",
            "settings.languagePacks.remove",
            "settings.languagePacks.removeTitle",
            "settings.languagePacks.removeHint",
            "settings.languagePacks.removeActiveDescription",
            "settings.languagePacks.removeDescription",
            "settings.languagePacks.removing",
        ] {
            assert!(crate::i18n::has(key), "{key} must exist in the zh-CN packs");
        }
        // The `{count}` / `{label}` tokens interpolate.
        let i18n = UseI18n::new();
        let count = i18n.t_with_params("settings.languagePacks.messageCount", &[("count", "3800")]);
        assert!(count.contains("3800"), "the count token rides: {count}");
        let described = i18n.t_with_params(
            "settings.languagePacks.removeDescription",
            &[("label", "简体中文")],
        );
        assert!(
            described.contains("简体中文"),
            "the label token rides: {described}"
        );
    }
}
