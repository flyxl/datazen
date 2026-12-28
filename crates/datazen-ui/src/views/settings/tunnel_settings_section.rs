//! Saved tunnel usage and copy state. The native list lives in tunnels_live.

use std::collections::HashMap;

use crate::commands::tunnel::{SavedTunnelSummary, TunnelUsage};
use crate::i18n::t;
use crate::views::settings::tunnel_draft::copy_tunnel_name;

/// The section's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TunnelSettingsSectionState {
    /// The store's secret-free summaries.
    pub summaries: Vec<SavedTunnelSummary>,
    /// The store's loaded face (a finished load, successful or not).
    pub loaded: bool,
    /// The store's loading face.
    pub loading: bool,
    /// The store's error sentence.
    pub store_error: Option<String>,
    /// The usage batch's answers, by tunnel id.
    pub usage_by_id: HashMap<String, TunnelUsage>,
    /// The usage batch in flight.
    pub usage_pending: bool,
    /// The action error sentence (the copy's own).
    pub action_error: Option<String>,
    /// The busy row (the copy in flight; `None` = idle).
    pub busy_id: Option<String>,
    /// The edit dialog's target (`None` = closed).
    pub edit_target: Option<Option<String>>,
    /// The delete dialog's target.
    pub delete_target: Option<SavedTunnelSummary>,
    /// The test dialog's target (T459's slot).
    pub test_target: Option<SavedTunnelSummary>,
}

impl TunnelSettingsSectionState {
    /// The store's faces (the mount's `load()` reports through it).
    pub fn note_store(
        &mut self,
        summaries: Vec<SavedTunnelSummary>,
        loaded: bool,
        loading: bool,
        store_error: Option<String>,
    ) {
        self.summaries = summaries;
        self.loaded = loaded;
        self.loading = loading;
        self.store_error = store_error;
    }

    /// The usage batch's arm: an empty summary list clears the map
    /// and the pending face without a read; otherwise the batch
    /// arms. Answers the ids to fetch.
    pub fn usage_batch_due(&mut self) -> Option<Vec<String>> {
        if self.summaries.is_empty() {
            self.usage_by_id.clear();
            self.usage_pending = false;
            return None;
        }
        self.usage_pending = true;
        Some(self.summaries.iter().map(|s| s.id.clone()).collect())
    }

    /// The batch's answer (the fulfilled map; a rejected probe is
    /// simply absent — `allSettled` keeps one failure from hiding
    /// the others).
    pub fn note_usage_batch(&mut self, usage_by_id: HashMap<String, TunnelUsage>) {
        self.usage_by_id = usage_by_id;
        self.usage_pending = false;
    }

    /// `handleCopy`'s head: busy arms, the action error clears.
    pub fn begin_copy(&mut self, id: &str) {
        self.busy_id = Some(id.to_owned());
        self.action_error = None;
    }

    /// The copy's missing entity: the copyFailed error + the reload.
    pub fn note_copy_missing(&mut self) {
        self.action_error = Some(t("settings.tunnels.copyFailed").to_owned());
        self.busy_id = None;
    }

    /// The copy's success (the reload lands through `note_store`).
    pub fn note_copy_ok(&mut self) {
        self.busy_id = None;
    }

    /// The copy's failure.
    pub fn note_copy_error(&mut self, message: &str) {
        self.action_error = Some(if message.is_empty() {
            t("settings.tunnels.copyFailed").to_owned()
        } else {
            message.to_owned()
        });
        self.busy_id = None;
    }

    /// The copy's build: `copyTunnelName(entity.name, t(copySuffix))`
    /// + the minted id.
    pub fn copy_name(name: &str) -> String {
        copy_tunnel_name(name, t("settings.tunnels.copySuffix"))
    }

    /// `usageText` — the row's usage sentence.
    pub fn usage_text(&self, id: &str) -> String {
        match self.usage_by_id.get(id) {
            None => t(if self.usage_pending {
                "settings.tunnels.usagePending"
            } else {
                "settings.tunnels.usageNone"
            })
            .to_owned(),
            Some(usage) if usage.connection_names.is_empty() => {
                t("settings.tunnels.usageNone").to_owned()
            }
            Some(usage) => t("settings.tunnels.usageCount")
                .replace("{count}", &usage.connection_names.len().to_string()),
        }
    }

    /// `usageTitle` — the joined names (`None` when there are none).
    pub fn usage_title(&self, id: &str) -> Option<String> {
        let names = self.usage_by_id.get(id)?.connection_names.as_slice();
        if names.is_empty() {
            None
        } else {
            Some(names.join(", "))
        }
    }

    /// `showEmpty` — a finished load with no tunnels.
    pub fn show_empty(&self) -> bool {
        self.loaded && self.summaries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::SavedTunnelKind;

    fn summary(id: &str, name: &str) -> SavedTunnelSummary {
        SavedTunnelSummary {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: SavedTunnelKind::Ssh,
        }
    }

    fn usage(names: &[&str]) -> TunnelUsage {
        TunnelUsage {
            connection_ids: names.iter().map(|n| format!("c-{n}")).collect(),
            connection_names: names.iter().map(|n| n.to_string()).collect(),
        }
    }

    #[test]
    fn the_usage_batch_clears_on_an_empty_list() {
        let mut state = TunnelSettingsSectionState::default();
        state.usage_by_id.insert("t-1".into(), usage(&["A"]));
        state.usage_pending = true;
        assert!(state.usage_batch_due().is_none(), "no read");
        assert!(state.usage_by_id.is_empty(), "the map clears");
        assert!(!state.usage_pending);
        // A populated list arms the batch with every id.
        state.note_store(
            vec![summary("t-1", "A"), summary("t-2", "B")],
            true,
            false,
            None,
        );
        assert_eq!(
            state.usage_batch_due(),
            Some(vec!["t-1".to_owned(), "t-2".to_owned()])
        );
        assert!(state.usage_pending);
        // The batch answers; a rejected probe is simply absent.
        let mut batch = HashMap::new();
        batch.insert("t-1".to_owned(), usage(&["Alpha", "Beta"]));
        state.note_usage_batch(batch);
        assert!(!state.usage_pending);
        assert!(state.usage_by_id.contains_key("t-1"));
        assert!(
            !state.usage_by_id.contains_key("t-2"),
            "the failed probe is absent"
        );
    }

    #[test]
    fn the_usage_text_moves_through_its_three_faces() {
        let mut state = TunnelSettingsSectionState::default();
        state.note_store(vec![summary("t-1", "A")], true, false, None);
        // No answer yet: pending or none by the pending flag.
        state.usage_pending = true;
        assert_eq!(state.usage_text("t-1"), t("settings.tunnels.usagePending"));
        state.usage_pending = false;
        assert_eq!(state.usage_text("t-1"), t("settings.tunnels.usageNone"));
        // An empty answer is the none sentence.
        state.usage_by_id.insert("t-1".into(), usage(&[]));
        assert_eq!(state.usage_text("t-1"), t("settings.tunnels.usageNone"));
        assert_eq!(state.usage_title("t-1"), None);
        // A populated answer formats the count.
        state
            .usage_by_id
            .insert("t-1".into(), usage(&["Alpha", "Beta"]));
        assert_eq!(
            state.usage_text("t-1"),
            t("settings.tunnels.usageCount").replace("{count}", "2")
        );
        assert_eq!(state.usage_title("t-1"), Some("Alpha, Beta".to_owned()));
    }

    #[test]
    fn the_copy_flow_and_its_missing_entity() {
        let mut state = TunnelSettingsSectionState::default();
        state.begin_copy("t-1");
        assert_eq!(state.busy_id.as_deref(), Some("t-1"));
        assert!(state.action_error.is_none());
        // A missing entity: the copyFailed error + busy clears.
        state.note_copy_missing();
        assert_eq!(
            state.action_error.as_deref(),
            Some(t("settings.tunnels.copyFailed"))
        );
        assert_eq!(state.busy_id, None);
        // A failure with a message keeps it; an empty one falls back.
        state.begin_copy("t-1");
        state.note_copy_error("ipc exploded");
        assert_eq!(state.action_error.as_deref(), Some("ipc exploded"));
        state.begin_copy("t-1");
        state.note_copy_error("");
        assert_eq!(
            state.action_error.as_deref(),
            Some(t("settings.tunnels.copyFailed"))
        );
        // A success clears busy.
        state.begin_copy("t-1");
        state.note_copy_ok();
        assert_eq!(state.busy_id, None);
        // The name carries the locale suffix.
        assert_eq!(
            TunnelSettingsSectionState::copy_name("Bastion"),
            format!("Bastion{}", t("settings.tunnels.copySuffix"))
        );
    }

    #[test]
    fn the_faces_answer_their_predicates() {
        let mut state = TunnelSettingsSectionState::default();
        assert!(!state.show_empty(), "not loaded yet");
        state.note_store(Vec::new(), true, false, None);
        assert!(state.show_empty(), "loaded with no tunnels");
        state.note_store(vec![summary("t-1", "A")], true, false, None);
        assert!(!state.show_empty());
        // The loading line only before the first load.
        state.note_store(Vec::new(), false, true, None);
        assert!(!state.show_empty());
        // The store error rides its own face.
        state.note_store(Vec::new(), true, false, Some("cannot read".to_owned()));
        assert_eq!(state.store_error.as_deref(), Some("cannot read"));
    }
}
