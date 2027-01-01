//! The MemorySection state machine (the state half of
//! `windows/settings/MemorySection.tsx`'s port, T360 — split out of
//! [`super::memory_section`] for the file-size rule, the
//! `model_profile_form` precedent). The mapping table lives in the
//! section module's header.
//!
//! Carried note: React seeds its state with `normalizeMemorySettings`
//! (`lib/aiMemorySettings.ts`) — the JSON-level partial filler for
//! configs written before Memory settings existed. The Rust side's
//! [`AiMemorySettings`] is a total struct and the api crate's ruling
//! is that the HOST normalizes before delivery (`ai_types/memory.rs`'s
//! own note), so the seed/resync is the delivered value verbatim; the
//! rule degenerates for well-typed configs (the typed enum cannot hold
//! the invalid `cloudPolicy` the filler guarded) — documented, not
//! silently dropped.

// The Native Settings → AI view owns this state and wires it to the encrypted
// host store; the audit target covers the migrated component interactions.

use std::collections::BTreeSet;

use datazen_ui_api::{
    AiMemoryCloudPolicy, AiMemoryEntry, AiMemoryKind, AiMemoryListParams, AiMemorySettings,
    AiMemoryStats, AiMemoryStatus, AiMemoryUpdateInput,
};
use rune::TextEdit;

/// `KINDS` — the kind filter's closed list (the enum's table order).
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

/// `STATUSES` — the status filter's closed list.
pub const MEMORY_STATUSES: [AiMemoryStatus; 5] = [
    AiMemoryStatus::Candidate,
    AiMemoryStatus::Active,
    AiMemoryStatus::Rejected,
    AiMemoryStatus::Archived,
    AiMemoryStatus::Stale,
];

/// `CLOUD_POLICIES` — the select's closed list.
pub const MEMORY_CLOUD_POLICIES: [AiMemoryCloudPolicy; 3] = [
    AiMemoryCloudPolicy::NormalOnly,
    AiMemoryCloudPolicy::AllowInternal,
    AiMemoryCloudPolicy::DisableCloud,
];

/// `MEMORY_EXTRACTION_TOKEN_ESTIMATE`: conservative pre-flight
/// estimate for one automatic extraction pass.
pub const MEMORY_EXTRACTION_TOKEN_ESTIMATE: u64 = 320;

/// The load effect's fixed page (`limit: 200`).
pub const MEMORY_PAGE_LIMIT: u64 = 200;

/// The in-flight edit (`{ id, subject, content }`).
#[derive(Clone, Debug, PartialEq)]
pub struct MemoryRowEdit {
    pub id: String,
    pub subject: TextEdit,
    pub content: TextEdit,
}

crate::ui::select::select_slot! {
    /// Which of the section's four selects holds its listbox open (the
    /// kit's select takes the open flag from state; one at a time, the
    /// widget-editor-drawer convention).
    pub enum MemorySelect {
        CloudPolicy,
        Connection,
        Kind,
        Status,
    }
    on MemorySectionState;
}

pub use datazen_ui_api::ExportFormat as MemoryExportFormat;

/// The section's state: the settings draft plus React's `useState`
/// fields and the `deletedIds` ref.
#[derive(Clone, Default, PartialEq)]
pub struct MemorySectionState {
    /// `memory` (the normalized settings draft; the host delivers
    /// `config.memory` and the resync replaces).
    pub memory: AiMemorySettings,
    /// `pendingEnable` — the first-use privacy card.
    pub pending_enable: bool,
    /// `entries` (the personal list).
    pub entries: Vec<AiMemoryEntry>,
    /// `organizationEntries` (the read-only org list; a local-only
    /// host answers empty).
    pub organization_entries: Vec<AiMemoryEntry>,
    /// `stats`.
    pub stats: AiMemoryStats,
    /// `loading`.
    pub loading: bool,
    /// `error`.
    pub error: Option<String>,
    /// `notice` (the export's transient line).
    pub notice: Option<String>,
    /// `search`.
    pub search: TextEdit,
    /// `connectionFilter` (`''` = all).
    pub connection_filter: String,
    /// `kindFilter` (`''` = all).
    pub kind_filter: String,
    /// `statusFilter` (`''` = all).
    pub status_filter: String,
    /// `selected`.
    pub selected: BTreeSet<String>,
    /// `editing`.
    pub editing: Option<MemoryRowEdit>,
    /// `deletedIds` (the ref): a deleted row must never flash back if
    /// a host refresh races the delete or a stale list response is
    /// still in flight.
    pub deleted_ids: BTreeSet<String>,
    /// The one open select (the kit's open flag; `None` = all closed).
    pub open_select: Option<MemorySelect>,
}

impl MemorySectionState {
    /// React's `useState(() => normalizeMemorySettings(config.memory))`
    /// — the delivered value (the host normalized; see the header).
    pub fn new(memory: AiMemorySettings) -> Self {
        Self {
            memory,
            ..Default::default()
        }
    }

    /// The `[config.memory]` resync effect: a changed delivered config
    /// replaces the draft (the host calls it on every delivery).
    pub fn resync_memory(&mut self, memory: &AiMemorySettings) {
        self.memory = memory.clone();
    }

    // ---- the load walk ----

    /// The same closed filters drive the list, search and export host calls.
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

    /// The load begins (`setLoading(true); setError(null)`).
    pub fn begin_load(&mut self) {
        self.loading = true;
        self.error = None;
    }

    /// The page landed: the deleted-ids guard, the search-mode
    /// client-side connection/kind filters (T12's search predates
    /// them), the entries replace, and `selected` prunes to the
    /// visible rows.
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

    /// The stats answer (a failed stats read is the empty stats —
    /// `(await aiCommands.memoryStats()) ?? EMPTY_STATS`).
    pub fn deliver_stats(&mut self, stats: Option<AiMemoryStats>) {
        self.stats = stats.unwrap_or_default();
    }

    /// The load's `finally`.
    pub fn load_finished(&mut self) {
        self.loading = false;
    }

    /// The load threw.
    pub fn deliver_load_error(&mut self, message: String) {
        self.error = Some(message);
        self.loading = false;
    }

    /// The org list's answer (a local-only host shows the empty
    /// read-only list — the catch's `[]`).
    pub fn deliver_org(&mut self, entries: Vec<AiMemoryEntry>) {
        self.organization_entries = entries;
    }

    // ---- the settings draft ----

    /// `persist`: the optimistic write with the revert on failure —
    /// the HOST runs `saveSettingsConfig({...config, memory: next})`
    /// and answers; `false` restores the previous draft.
    pub fn note_persist_result(&mut self, next: &AiMemorySettings, ok: bool) {
        if ok {
            self.memory = next.clone();
        }
        // A failed write leaves the previous draft in place (the
        // caller applied nothing).
    }

    /// `toggleEnabled`: enabling without the privacy acknowledgement
    /// opens the first-use card instead of writing.
    pub fn toggle_enabled(&mut self, enabled: bool) -> bool {
        if enabled && !self.memory.privacy_acknowledged {
            self.pending_enable = true;
            return false;
        }
        true // the host persists {...memory, enabled}
    }

    /// `confirmEnable`: the card closes and the write lands with the
    /// acknowledgement set.
    pub fn confirm_enable(&mut self) -> AiMemorySettings {
        self.pending_enable = false;
        AiMemorySettings {
            enabled: true,
            privacy_acknowledged: true,
            ..self.memory
        }
    }

    /// The card's cancel.
    pub fn cancel_enable(&mut self) {
        self.pending_enable = false;
    }

    /// `setCloudPolicy`: only a member of the closed list writes (the
    /// typed enum makes the guard total; the shape stays).
    pub fn set_cloud_policy(&mut self, policy: AiMemoryCloudPolicy) -> AiMemorySettings {
        AiMemorySettings {
            cloud_policy: policy,
            ..self.memory
        }
    }

    // ---- the projections ----

    /// `candidateEntries`.
    pub fn candidate_entries(&self) -> Vec<&AiMemoryEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.status == AiMemoryStatus::Candidate)
            .collect()
    }

    /// `candidateCount` (`stats.byStatus.candidate ?? 0`).
    pub fn candidate_count(&self) -> u64 {
        self.stats.by_status.get("candidate").copied().unwrap_or(0)
    }

    /// `selectedCandidates`.
    pub fn selected_candidates(&self) -> Vec<&AiMemoryEntry> {
        self.candidate_entries()
            .into_iter()
            .filter(|entry| self.selected.contains(&entry.id))
            .collect()
    }

    /// `allSelected`.
    pub fn all_selected(&self) -> bool {
        !self.entries.is_empty()
            && self
                .entries
                .iter()
                .all(|entry| self.selected.contains(&entry.id))
    }

    /// `toggleSelected`.
    pub fn toggle_selected(&mut self, id: &str) {
        if !self.selected.remove(id) {
            self.selected.insert(id.to_owned());
        }
    }

    /// `toggleAll`.
    pub fn toggle_all(&mut self) {
        if self.all_selected() {
            self.selected.clear();
        } else {
            self.selected = self.entries.iter().map(|entry| entry.id.clone()).collect();
        }
    }

    /// `connectionOptions`: the known connections, plus any
    /// connectionId the entries carry that the store does not know
    /// (the id doubles as the label).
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

    // ---- the row actions (plans the host runs) ----

    /// The delete landed: the tombstone guards the refresh race, the
    /// row and its selection drop before the real host reload.
    pub fn note_deleted(&mut self, ids: &[String]) {
        for id in ids {
            self.deleted_ids.insert(id.clone());
            self.selected.remove(id);
        }
        self.entries.retain(|entry| !ids.contains(&entry.id));
    }

    /// Update the first visible candidate, preserving its subject; only after
    /// the host accepts this typed patch may it delete the remaining IDs.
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

    /// Show the export notice after the real host produces the export contents.
    pub fn note_export_ready(&mut self) {
        self.notice = Some("settings.ai.memory.exportNotice".to_owned());
    }

    // ---- the edit form ----

    /// The pencil press: copy only the fields needed by the transient draft.
    pub fn begin_edit(&mut self, id: &str) {
        if let Some(entry) = self.entries.iter().find(|entry| entry.id == id) {
            self.editing = Some(MemoryRowEdit {
                id: entry.id.clone(),
                subject: TextEdit::new(entry.subject.clone()),
                content: TextEdit::new(entry.content.clone()),
            });
        }
    }

    /// The form's cancel.
    pub fn cancel_edit(&mut self) {
        self.editing = None;
    }
}
