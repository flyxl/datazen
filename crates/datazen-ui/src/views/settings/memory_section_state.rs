

use std::collections::BTreeSet;

use datazen_ui_api::{
    AiMemoryCloudPolicy, AiMemoryEntry, AiMemoryKind, AiMemoryListParams, AiMemorySettings,
    AiMemoryStats, AiMemoryStatus, AiMemoryUpdateInput,
};
use rune::TextEdit;

pub const MEMORY_KINDS: [AiMemoryKind; 8] = [
    AiMemoryKind::Preference,
    AiMemoryKind::Glossary,
    AiMemoryKind::Relationship,
    AiMemoryKind::Pattern,
    AiMemoryKind::Correction,
    AiMemoryKind::Environment,
    AiMemoryKind::Negative,
    AiMemoryKind::SchemaNote,
];

pub const MEMORY_STATUSES: [AiMemoryStatus; 5] = [
    AiMemoryStatus::Candidate,
    AiMemoryStatus::Active,
    AiMemoryStatus::Rejected,
    AiMemoryStatus::Archived,
    AiMemoryStatus::Stale,
];

pub const MEMORY_CLOUD_POLICIES: [AiMemoryCloudPolicy; 3] = [
    AiMemoryCloudPolicy::NormalOnly,
    AiMemoryCloudPolicy::AllowInternal,
    AiMemoryCloudPolicy::DisableCloud,
];

pub const MEMORY_EXTRACTION_TOKEN_ESTIMATE: u64 = 320;

pub const MEMORY_PAGE_LIMIT: u64 = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct MemoryRowEdit {
    pub id: String,
    pub subject: TextEdit,
    pub content: TextEdit,
}

crate::ui::select::select_slot! {
    pub enum MemorySelect {
        CloudPolicy,
        Connection,
        Kind,
        Status,
    }
    on MemorySectionState;
}

pub use datazen_ui_api::ExportFormat as MemoryExportFormat;

#[derive(Clone, Default, PartialEq)]
pub struct MemorySectionState {
    pub memory: AiMemorySettings,
    pub pending_enable: bool,
    pub entries: Vec<AiMemoryEntry>,
    pub organization_entries: Vec<AiMemoryEntry>,
    pub stats: AiMemoryStats,
    pub loading: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub search: TextEdit,
    pub connection_filter: String,
    pub kind_filter: String,
    pub status_filter: String,
    pub selected: BTreeSet<String>,
    pub editing: Option<MemoryRowEdit>,
    pub deleted_ids: BTreeSet<String>,
    pub open_select: Option<MemorySelect>,
}

impl MemorySectionState {
    pub fn new(memory: AiMemorySettings) -> Self {
        Self {
            memory,
            ..Default::default()
        }
    }

    pub fn resync_memory(&mut self, memory: &AiMemorySettings) {
        self.memory = memory.clone();
    }


    pub fn selected_status(&self) -> Option<AiMemoryStatus> {
        MEMORY_STATUSES
            .into_iter()
            .find(|status| status.as_str() == self.status_filter)
    }

    pub fn list_params(&self) -> AiMemoryListParams {
        let search = self.search.text.trim();
        AiMemoryListParams {
            status: self.selected_status(),
            kind: MEMORY_KINDS
                .into_iter()
                .find(|kind| kind.as_str() == self.kind_filter),
            connection_id: (!self.connection_filter.is_empty())
                .then(|| self.connection_filter.clone()),
            query: (!search.is_empty()).then(|| search.to_owned()),
            limit: Some(MEMORY_PAGE_LIMIT),
            ..AiMemoryListParams::default()
        }
    }

    pub fn begin_load(&mut self) {
        self.loading = true;
        self.error = None;
    }

    pub fn apply_loaded(&mut self, page_entries: Vec<AiMemoryEntry>, search_mode: bool) {
        let mut next: Vec<AiMemoryEntry> = page_entries
            .into_iter()
            .filter(|entry| !self.deleted_ids.contains(&entry.id))
            .collect();
        if search_mode {
            if !self.connection_filter.is_empty() {
                next.retain(|entry| {
                    entry.connection_id.as_deref() == Some(self.connection_filter.as_str())
                });
            }
            if !self.kind_filter.is_empty() {
                next.retain(|entry| entry.kind.as_str() == self.kind_filter);
            }
        }
        self.selected
            .retain(|id| next.iter().any(|entry| &entry.id == id));
        self.entries = next;
    }

    pub fn deliver_stats(&mut self, stats: Option<AiMemoryStats>) {
        self.stats = stats.unwrap_or_default();
    }

    pub fn load_finished(&mut self) {
        self.loading = false;
    }

    pub fn deliver_load_error(&mut self, message: String) {
        self.error = Some(message);
        self.loading = false;
    }

    pub fn deliver_org(&mut self, entries: Vec<AiMemoryEntry>) {
        self.organization_entries = entries;
    }


    pub fn note_persist_result(&mut self, next: &AiMemorySettings, ok: bool) {
        if ok {
            self.memory = next.clone();
        }
    }

    pub fn toggle_enabled(&mut self, enabled: bool) -> bool {
        if enabled && !self.memory.privacy_acknowledged {
            self.pending_enable = true;
            return false;
        }
        true
    }

    pub fn confirm_enable(&mut self) -> AiMemorySettings {
        self.pending_enable = false;
        AiMemorySettings {
            enabled: true,
            privacy_acknowledged: true,
            ..self.memory
        }
    }

    pub fn cancel_enable(&mut self) {
        self.pending_enable = false;
    }

    pub fn set_cloud_policy(&mut self, policy: AiMemoryCloudPolicy) -> AiMemorySettings {
        AiMemorySettings {
            cloud_policy: policy,
            ..self.memory
        }
    }


    pub fn candidate_entries(&self) -> Vec<&AiMemoryEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.status == AiMemoryStatus::Candidate)
            .collect()
    }

    pub fn candidate_count(&self) -> u64 {
        self.stats.by_status.get("candidate").copied().unwrap_or(0)
    }

    pub fn selected_candidates(&self) -> Vec<&AiMemoryEntry> {
        self.candidate_entries()
            .into_iter()
            .filter(|entry| self.selected.contains(&entry.id))
            .collect()
    }

    pub fn all_selected(&self) -> bool {
        !self.entries.is_empty()
            && self
                .entries
                .iter()
                .all(|entry| self.selected.contains(&entry.id))
    }

    pub fn toggle_selected(&mut self, id: &str) {
        if !self.selected.remove(id) {
            self.selected.insert(id.to_owned());
        }
    }

    pub fn toggle_all(&mut self) {
        if self.all_selected() {
            self.selected.clear();
        } else {
            self.selected = self.entries.iter().map(|entry| entry.id.clone()).collect();
        }
    }

    pub fn connection_options(&self, connections: &[(String, String)]) -> Vec<(String, String)> {
        let mut known: Vec<(String, String)> = connections.to_vec();
        for entry in &self.entries {
            if let Some(id) = &entry.connection_id {
                if !known.iter().any(|(known_id, _)| known_id == id) {
                    known.push((id.clone(), id.clone()));
                }
            }
        }
        known
    }


    pub fn note_deleted(&mut self, ids: &[String]) {
        for id in ids {
            self.deleted_ids.insert(id.clone());
            self.selected.remove(id);
        }
        self.entries.retain(|entry| !ids.contains(&entry.id));
    }

    pub fn merge_request(&self) -> Option<(Vec<String>, AiMemoryUpdateInput)> {
        let chosen = self.selected_candidates();
        if chosen.len() < 2 {
            return None;
        }
        let mut seen = std::collections::HashSet::new();
        let contents = chosen
            .iter()
            .map(|entry| entry.content.trim())
            .filter(|text| !text.is_empty() && seen.insert(*text))
            .collect::<Vec<_>>();
        let confidence = chosen
            .iter()
            .map(|entry| entry.confidence)
            .fold(0.0, f64::max);
        Some((
            chosen.iter().map(|entry| entry.id.clone()).collect(),
            AiMemoryUpdateInput {
                content: Some(contents.join("\n\n")),
                confidence: Some(confidence),
                status: Some(AiMemoryStatus::Active),
                ..AiMemoryUpdateInput::default()
            },
        ))
    }

    pub fn note_export_ready(&mut self) {
        self.notice = Some("settings.ai.memory.exportNotice".to_owned());
    }


    pub fn begin_edit(&mut self, id: &str) {
        if let Some(entry) = self.entries.iter().find(|entry| entry.id == id) {
            self.editing = Some(MemoryRowEdit {
                id: entry.id.clone(),
                subject: TextEdit::new(entry.subject.clone()),
                content: TextEdit::new(entry.content.clone()),
            });
        }
    }

    pub fn cancel_edit(&mut self) {
        self.editing = None;
    }
}
