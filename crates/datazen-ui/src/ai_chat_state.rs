//! Host sync for the AI assistant panel — T009-S7, the `Section`
//! wiring for T009.
//!
//! React's `AiChatPanel` is a pure render + event router: its `useEffect`s
//! are the host's job. In immediate mode there is no effect runner, so
//! this `impl AppState` block is the runner — [`AppState::sync_ai_chat_panel`]
//! is called from [`crate::app_poll`] once per frame and performs the
//! effect table from `ai_chat_panel_state.rs`:
//!
//! | React effect | Host step here |
//! |---|---|
//! | session-key effect (197–201) | `ensure_session` after the connection id write |
//! | snapshot sync (130–157) | `sync_auto_context` from the live editor / result grid |
//! | draft bridge (221–249) | `handle_draft_request`, re-issued on the transitions below |
//! | unmount cancel (371–379) | `cancel_in_flight` once, on the mounted → unmounted transition |
//! | `loadConfig` (166–168) | read persisted model profiles for the Workflow tab on mount |
//!
//! Native chat consumes the send/cancel queues through the live adapter;
//! explicit Remember actions are drained once and sent to the encrypted
//! Native memory store. Stored chat history remains a separate capability.
//!
//! # Draft re-issue (tester S6 non-blocking #4)
//!
//! React's draft effect re-runs when `input` changes, so a draft that
//! parked as a conflict (non-empty input) prefills as soon as the input
//! clears. The VM's `handle_draft_request` is one-shot, so the host
//! re-issues it when the issue key `(request id, input-was-empty,
//! was-configured)` changes. Re-issuing on every poll would be wrong:
//! dismissing the conflict while the input stays non-empty must stick
//! (React does not re-run the effect then — its deps did not change),
//! and a re-issue after a stream ends is a VM no-op (the processed
//! mark blocks it), so streaming is not part of the key.
//!
//! # Memory seeding (tester S6 non-blocking #3)
//!
//! The panel VM defaults `memory_enabled` to `true` (effective
//! `'auto'`), but React's memory is opt-in:
//! `defaultAiMemorySettings.enabled: false`, so an unset config sends
//! `'off'`. The sync derives the switch from the persisted Native AI profile
//! and writes that host-owned value into the panel on every poll, so the
//! effective mode never depends on the VM default.

use datazen_ui_api::{
    AiMemoryCreateInput, AiMemoryKind, AiMemoryScopeKind, AiMemorySensitivity, AiMemorySource,
    AiMemoryStatus,
};
use rune::Tx;

use crate::components::ai::{
    has_snapshot_content, AiChatContextSnapshot, AiChatResultPreview, AiMemoryCreateRequest,
    AiPendingDraft,
};
use crate::sql_editor::SqlEditor;
use crate::{query_selected, Section};
use serde_json::Value;

/// React's auto-context caps (`ContentViewDrawers.tsx:186–224`):
/// 20 columns, 5 rows, 20 cells per row, 500 characters per cell.
const SNAPSHOT_MAX_COLUMNS: u32 = 20;
const SNAPSHOT_MAX_ROWS: u32 = 5;
const SNAPSHOT_MAX_CELL_CHARS: usize = 500;

impl crate::AppState {
    /// The toolbar toggle (`ContentToolbar.tsx:228–240`, testid
    /// `conn-toolbar-ai`, label `AI`, secondary variant while open).
    /// Opening resets the draft issue key so a still-pending draft is
    /// re-issued on the next sync, as React's remount re-runs the
    /// draft effect from a fresh ref. Closing cancels nothing here:
    /// the unmount cancel lives in exactly one place —
    /// [`AppState::sync_ai_chat_panel`]'s mounted → unmounted
    /// transition — so one close yields one receipt however the panel
    /// was hidden (toggle or section switch).
    pub fn toggle_ai_chat(&mut self) {
        let open = !self.ai_chat_open;
        if open {
            self.ai_draft_last_issue = None;
        }
        self.ai_chat_open = open;
    }

    /// The host entry for a draft request (React `ContentView`'s
    /// `openAiChatDraft`: store the request and open the panel). The
    /// query-error panel uses this to prefill a safe diagnosis prompt.
    pub fn open_ai_chat_draft(&mut self, draft: AiPendingDraft) {
        self.ai_pending_draft = Some(draft);
        if !self.ai_chat_open {
            self.ai_chat_open = true;
            self.ai_draft_last_issue = None;
        }
    }

    /// The `onInsertSql` host prop (React `updateQuerySql`): *replace*
    /// the active query editor's SQL. It fires only with a query tab
    /// selected — React only calls it for a `query` panel — so the
    /// document is untouched otherwise. [`SqlEditor::from_doc`] resets
    /// the caret and undo, the closest honest equivalent of the store
    /// replacing the pane's SQL.
    pub fn insert_ai_sql(&mut self, sql: &str) {
        if query_selected(self) {
            self.sql = SqlEditor::from_doc(sql);
        }
    }

    /// The `onNewQuery` host prop: open a new query tab prefilled with
    /// the code block. The editor document is replaced only when the
    /// tab actually opened (`Tabs::open` fails only on an empty title,
    /// and the title here is constant).
    pub fn open_ai_new_query(&mut self, sql: &str) {
        if self.open_query_tab("Query").is_some() {
            self.sql = SqlEditor::from_doc(sql);
        }
    }

    /// One poll's host sync for the panel. Returns whether anything
    /// changed (the caller redraws on `true`). Mount tracking runs on
    /// every section so leaving the workspace cancels the in-flight
    /// run exactly once; the prop writes run only while mounted.
    pub fn sync_ai_chat_panel(&mut self, tx: &mut Tx) -> bool {
        let mounted = self.active == Section::Workspace && self.ai_chat_open;
        let profiles_changed =
            mounted && !self.ai_chat_mounted && self.refresh_native_ai_profiles();
        let editor_retired = !(self.active == Section::Settings && self.settings_section() == "ai")
            && self.retire_native_ai_profile_dialog();
        let history_changed =
            self.sync_compact_workflow_history() || profiles_changed || editor_retired;
        if !mounted {
            if self.ai_chat_mounted {
                self.ai_chat_mounted = false;
                self.ai_chat_panel.cancel_in_flight();
                self.sync_native_ai_chat(tx);
                return true;
            }
            return history_changed;
        }
        self.ai_chat_mounted = true;
        let mut changed = history_changed;
        if self.desktop.supports_native_ai_chat() {
            let configured = self.native_ai_profiles.configured();
            if configured != self.ai_chat_panel.is_configured() {
                self.ai_chat_panel.set_is_configured(configured);
                changed = true;
            }
        }

        // The live connection id re-keys the session (React's
        // session-key effect); the template reset rides on the change.
        let connection_before = self.ai_chat_panel.connection_id().map(str::to_string);
        if connection_before != self.desktop_connection {
            self.ai_chat_panel.cancel_in_flight();
        }
        self.ai_chat_panel
            .set_connection_id(self.desktop_connection.clone());
        if self.ai_chat_panel.connection_id().map(str::to_string) != connection_before {
            changed = true;
        }

        let dialect = self
            .desktop_connection
            .as_ref()
            .zip(self.desktop_connections.as_ref())
            .and_then(|(connection, profiles)| {
                profiles.iter().find(|profile| &profile.id == connection)
            })
            .and_then(|profile| {
                crate::components::ai::ai_code_block_state::SqlDialect::from_value(&profile.engine)
            })
            .map(|dialect| dialect.value());
        if self.ai_chat_panel.sql_dialect() != dialect {
            self.ai_chat_panel
                .set_sql_dialect(dialect.map(str::to_owned));
            changed = true;
        }

        // Memory is opt-in in persisted Settings → AI. Seed the migrated
        // panel from the live encrypted profile before applying its fallback
        // mode, never from the component's default.
        let memory_enabled = self.native_ai_profiles.memory_enabled();
        if self.ai_memory_enabled != memory_enabled {
            self.ai_memory_enabled = memory_enabled;
            changed = true;
        }
        if self.ai_chat_panel.memory_enabled() != memory_enabled {
            self.ai_chat_panel.set_memory_enabled(memory_enabled);
            changed = true;
        }

        if self.ai_chat_panel.ensure_session() {
            changed = true;
        }

        // The auto-context snapshot follows the live query panel.
        let snapshot_before = self.ai_chat_panel.area().snapshot().cloned();
        let snapshot = self.ai_chat_snapshot();
        self.ai_chat_panel.sync_auto_context(snapshot.as_ref());
        if self.ai_chat_panel.area().snapshot().cloned() != snapshot_before {
            changed = true;
        }

        // S6 non-blocking #4: re-issue a parked draft when its issue
        // key changes (new draft, input emptiness flipped, or the
        // configured flag flipped).
        if let Some(draft) = self.ai_pending_draft.clone() {
            let input_empty = self.ai_chat_panel.area().input_text().trim().is_empty();
            let issue = (
                draft.request_id.clone(),
                input_empty,
                self.ai_chat_panel.is_configured(),
            );
            if self.ai_draft_last_issue.as_ref() != Some(&issue) {
                self.ai_draft_last_issue = Some(issue);
                let input_before = self.ai_chat_panel.area().input_text().to_string();
                let conflict_before = self
                    .ai_chat_panel
                    .area()
                    .pending_conflict()
                    .map(|pending| pending.request_id.clone());
                self.ai_chat_panel.handle_draft_request(Some(&draft));
                let input_after = self.ai_chat_panel.area().input_text().to_string();
                let conflict_after = self
                    .ai_chat_panel
                    .area()
                    .pending_conflict()
                    .map(|pending| pending.request_id.clone());
                if input_after != input_before || conflict_after != conflict_before {
                    changed = true;
                }
            }
        }

        // A prefill or a conflict resolution asks for the input focus;
        // the host focuses `ai-input-text` (the S5 field key).
        if self.ai_chat_panel.take_focus_input_request() {
            tx.focus("ai-input-text", true);
            changed = true;
        }

        // The consumed-draft outbox is the host's ack: a newly acked id
        // clears the pending draft (React's `onDraftConsumed`).
        let acks = self.ai_chat_panel.consumed_draft_ids();
        if acks.len() > self.ai_draft_acks_applied {
            let fresh = &acks[self.ai_draft_acks_applied..];
            if let Some(draft) = &self.ai_pending_draft {
                if fresh.iter().any(|id| id == &draft.request_id) {
                    self.ai_pending_draft = None;
                    self.ai_draft_last_issue = None;
                    changed = true;
                }
            }
            self.ai_draft_acks_applied = acks.len();
        }

        let memory_requests = self.ai_chat_panel.take_memory_create_requests();
        for request in memory_requests {
            let Some(input) = Self::native_memory_create_input(request) else {
                self.ai_chat_panel.report_remember_failed();
                changed = true;
                continue;
            };
            if !self.desktop.supports_native_ai_memory_management()
                || self.desktop.create_native_ai_memory(input).is_err()
            {
                self.ai_chat_panel.report_remember_failed();
            }
            changed = true;
        }

        self.sync_native_ai_chat(tx) || changed
    }

    fn native_memory_create_input(request: AiMemoryCreateRequest) -> Option<AiMemoryCreateInput> {
        let scope_type = match request.scope_type {
            "user" => AiMemoryScopeKind::User,
            "connection" => AiMemoryScopeKind::Connection,
            _ => return None,
        };
        let kind = match request.kind {
            "preference" => AiMemoryKind::Preference,
            _ => return None,
        };
        let source = match request.source {
            "explicit" => AiMemorySource::Explicit,
            _ => return None,
        };
        let status = match request.status {
            "candidate" => AiMemoryStatus::Candidate,
            _ => return None,
        };
        let sensitivity = match request.sensitivity {
            "normal" => AiMemorySensitivity::Normal,
            _ => return None,
        };
        Some(AiMemoryCreateInput {
            id: None,
            scope_type,
            scope_id: request
                .connection_id
                .as_ref()
                .map(|id| id.to_owned())
                .or_else(|| Some("datazen-native".to_owned())),
            connection_id: request.connection_id,
            database_name: None,
            schema_name: None,
            table_name: None,
            column_name: None,
            kind,
            subject: request.subject,
            content: request.content,
            structured_json: None,
            source: Some(source),
            source_ref: request.source_ref,
            confidence: Some(f64::from(request.confidence)),
            sensitivity: Some(sensitivity),
            status: Some(status),
            pinned: Some(false),
            expires_at: None,
        })
    }

    /// React's `autoContext` memo (`ContentViewDrawers.tsx:186–224`),
    /// read off the live query panel: the editor's trimmed SQL, the
    /// editor selection, and the result head (20 columns / 5 rows /
    /// 500 chars per cell). `None` when the workspace shows no query
    /// tab or nothing has content — the same `undefined` React passes
    /// then. Two honest gaps, both T088-owned: `last_error` has no
    /// Rune source (no query-error field in `AppState`), and grid
    /// cells are already strings, so every cell is a truncated string
    /// instead of React's number / boolean / JSON distinction.
    fn ai_chat_snapshot(&self) -> Option<AiChatContextSnapshot> {
        if !query_selected(self) {
            return None;
        }
        let editor_sql = self.sql.doc().trim();
        let editor_sql = if editor_sql.is_empty() {
            None
        } else {
            Some(editor_sql.to_string())
        };
        let selection = self.sql.selected_text();
        let selection = selection.trim();
        let selection = if selection.is_empty() {
            None
        } else {
            Some(selection.to_string())
        };
        let result_preview = self.result_grid.as_ref().and_then(|grid| {
            if grid.cols == 0 && grid.rows == 0 {
                return None;
            }
            let columns: Vec<String> = (0..grid.cols.min(SNAPSHOT_MAX_COLUMNS))
                .map(|col| grid.column_name(col).unwrap_or("").to_string())
                .collect();
            let rows: Vec<Vec<Value>> = (0..grid.rows.min(SNAPSHOT_MAX_ROWS))
                .map(|row| {
                    (0..grid.cols.min(SNAPSHOT_MAX_COLUMNS))
                        .map(|col| {
                            let cell = grid.cell(row, col);
                            let truncated: String =
                                cell.chars().take(SNAPSHOT_MAX_CELL_CHARS).collect();
                            Value::String(truncated)
                        })
                        .collect()
                })
                .collect();
            Some(AiChatResultPreview { columns, rows })
        });
        let snapshot = AiChatContextSnapshot {
            editor_sql,
            selection,
            last_error: None,
            result_preview,
        };
        if has_snapshot_content(Some(&snapshot)) {
            Some(snapshot)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod memory_create_tests {
    use super::*;

    fn request(scope_type: &'static str, connection_id: Option<&str>) -> AiMemoryCreateRequest {
        AiMemoryCreateRequest {
            scope_type,
            connection_id: connection_id.map(str::to_owned),
            kind: "preference",
            subject: "Prefer explicit SQL".to_owned(),
            content: "Show the generated SQL before applying changes.".to_owned(),
            source: "explicit",
            source_ref: Some("session-1".to_owned()),
            status: "candidate",
            sensitivity: "normal",
            confidence: 0.6,
        }
    }

    #[test]
    fn explicit_user_memory_maps_to_the_private_native_scope() {
        let input = crate::AppState::native_memory_create_input(request("user", None))
            .expect("explicit user memory is supported");

        assert_eq!(input.scope_type, AiMemoryScopeKind::User);
        assert_eq!(input.scope_id.as_deref(), Some("datazen-native"));
        assert_eq!(input.source, Some(AiMemorySource::Explicit));
        assert_eq!(input.status, Some(AiMemoryStatus::Candidate));
        assert_eq!(input.sensitivity, Some(AiMemorySensitivity::Normal));
        assert!((input.confidence.unwrap_or_default() - 0.6).abs() < 1e-6);
    }

    #[test]
    fn explicit_connection_memory_keeps_its_owner_and_rejects_unknown_scope() {
        let input =
            crate::AppState::native_memory_create_input(request("connection", Some("conn-1")))
                .expect("connection memory is supported");

        assert_eq!(input.scope_type, AiMemoryScopeKind::Connection);
        assert_eq!(input.scope_id.as_deref(), Some("conn-1"));
        assert_eq!(input.connection_id.as_deref(), Some("conn-1"));
        assert!(
            crate::AppState::native_memory_create_input(request("organization", None)).is_none()
        );
    }
}
