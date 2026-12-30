//! Redis utility views; all network activity stays in typed host jobs.
use super::{control, AppState, DatabaseToolRoute, KvTool, KvWorkbench, TextEdit, TextField};
use crate::ui::layout::Flexible;
use datazen_ui_api::native_kv::RedisValueCodec;
use rune::{col, row, text, tok::Theme, El, Tx};

#[path = "native_kv_console.rs"]
mod console_completions;

#[path = "native_kv_tools/all.rs"]
mod all;
#[path = "native_kv_tools/console.rs"]
mod console;
#[path = "native_kv_tools/pubsub.rs"]
mod pubsub;

pub(super) const ALL_SCROLL: &str = "native-kv-all-tools-scroll";
pub(super) const ZIP_HEADING: &str = "native-kv-zip-heading";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    All,
    Console,
    Monitor,
    PubSub,
}

// Database-local tool drafts and reviews move with the selected database.
// Pub/Sub inputs and the existing host subscription stay connection-wide.
#[derive(Default)]
pub(super) struct DatabaseToolState {
    command: TextEdit,
    history: Vec<String>,
    queue: Vec<String>,
    set_review: Option<(String, String)>,
    index: Option<usize>,
    unsent: String,
    output: String,
    stream_group: TextEdit,
    stream_entry: TextEdit,
    codec: RedisValueCodec,
    export_keys: std::collections::BTreeSet<String>,
    key_input: TextEdit,
    search: TextEdit,
    value_input: TextEdit,
}

#[derive(Default)]
pub(super) struct ToolPanel {
    pub open: bool,
    pub section: Section,
    pub request: Option<u64>,
    pub output: String,
    cached_console_output: String,
    command: TextEdit,
    console_history: Vec<String>,
    console_queue: Vec<String>,
    pub(super) console_set_review: Option<(String, String)>,
    console_index: Option<usize>,
    console_unsent: String,
    channel: TextEdit,
    patterns: TextEdit,
    stream_group: TextEdit,
    stream_entry: TextEdit,
    codec: RedisValueCodec,
    export_keys: std::collections::BTreeSet<String>,
    delete_review: Option<DeleteReview>,
    delete_review_sequence: u64,
    delete_confirmation: TextEdit,
    message: TextEdit,
    key_input: TextEdit,
    search: TextEdit,
    value_input: TextEdit,
}

#[derive(Clone, PartialEq, Eq)]
struct DeleteScope {
    route: DatabaseToolRoute,
    db: u32,
    scan_epoch: u64,
    mode_epoch: u64,
    keys: Vec<String>,
}

#[derive(Clone, PartialEq, Eq)]
struct DeleteReview {
    id: u64,
    scope: DeleteScope,
    origin: &'static str,
}

const DELETE_REVIEW_ORIGIN: &str = "native-kv-review-marked";
const DELETE_REVIEW_CANCEL: &str = "native-kv-cancel-marked";
const DELETE_CONFIRMATION_ERROR: &str =
    "Type the displayed DELETE followed by the exact number of marked keys.";

fn delete_scope(vm: &KvWorkbench) -> Option<DeleteScope> {
    if !vm.lease_confirmed
        || !vm.writable
        || vm.tools.section != Section::All
        || vm.tools.request.is_some()
        || vm.pending_picker.is_some()
        || vm.pane.scan_request.is_some()
        || !(2..=128).contains(&vm.tools.export_keys.len())
    {
        return None;
    }
    let db = vm.pane.db_index.filter(|db| vm.databases.contains(db))?;
    Some(DeleteScope {
        route: vm.database_tool_route()?,
        db,
        scan_epoch: vm.pane.mark_scan_epoch,
        mode_epoch: vm.string_search.review_mode_epoch()?,
        keys: vm.tools.export_keys.iter().cloned().collect(),
    })
}

fn current_delete_scope(s: &AppState, expected: &DeleteScope) -> bool {
    s.active == crate::types::Section::Workspace
        && s.connect_loading.is_none()
        && s.desktop_connection.as_deref() == Some(expected.route.connection.as_str())
        && s.navigator_value_search_session_generation == Some(expected.route.generation)
        && s.native_kv.as_ref().and_then(delete_scope).as_ref() == Some(expected)
}

/// The Key footer proves its loaded-mark scope before calling this. Opening
/// Tools may change only the tool-view epoch, so capture the fresh checked
/// scope after transition; never reuse an older confirmation ticket.
pub(super) fn open_loaded_delete_review(
    s: &mut AppState,
    tx: &mut Tx,
    origin: &'static str,
    expected_route: &DatabaseToolRoute,
    db: u32,
    scan_epoch: u64,
    mode_epoch: u64,
    keys: &[String],
) {
    let Some(vm) = s.native_kv.as_mut() else {
        return;
    };
    if !vm.writable || !vm.can_change_view() {
        return;
    }
    if (!vm.tools.open || vm.tools.section != Section::All) && !s.kv_show_tools(Some(Section::All))
    {
        return;
    }
    let Some(scope) = s.native_kv.as_ref().and_then(delete_scope) else {
        return;
    };
    if !same_loaded_identity(&scope, expected_route, db, scan_epoch, mode_epoch, keys)
        || !current_delete_scope(s, &scope)
    {
        return;
    }
    if let Some(vm) = s.native_kv.as_mut() {
        vm.tools.start_delete_review(scope, origin);
        tx.scroll_center_in_instant(ALL_SCROLL, "native-kv-delete-confirm");
        tx.focus(DELETE_REVIEW_CANCEL, tx.by_keys());
    }
}

fn same_loaded_identity(
    scope: &DeleteScope,
    expected: &DatabaseToolRoute,
    db: u32,
    scan: u64,
    mode: u64,
    keys: &[String],
) -> bool {
    scope.route.connection == expected.connection
        && scope.route.generation == expected.generation
        && scope.route.pane_id == expected.pane_id
        && scope.db == db
        && scope.scan_epoch == scan
        && scope.mode_epoch == mode
        && scope.keys.as_slice() == keys
}

impl ToolPanel {
    pub(super) fn swap_database_tools(&mut self, pane: &mut DatabaseToolState) {
        use std::mem::swap;
        swap(&mut self.command, &mut pane.command);
        swap(&mut self.console_history, &mut pane.history);
        swap(&mut self.console_queue, &mut pane.queue);
        swap(&mut self.console_set_review, &mut pane.set_review);
        swap(&mut self.console_index, &mut pane.index);
        swap(&mut self.console_unsent, &mut pane.unsent);
        swap(&mut self.stream_group, &mut pane.stream_group);
        swap(&mut self.stream_entry, &mut pane.stream_entry);
        swap(&mut self.codec, &mut pane.codec);
        swap(&mut self.export_keys, &mut pane.export_keys);
        self.retire_delete_review();
        swap(&mut self.key_input, &mut pane.key_input);
        swap(&mut self.search, &mut pane.search);
        swap(&mut self.value_input, &mut pane.value_input);
        if self.section == Section::Console {
            self.cached_console_output = std::mem::take(&mut self.output);
        }
        swap(&mut self.cached_console_output, &mut pane.output);
        // Other tools can contain key-scoped output (All). Leave connection-wide
        // subscription inputs/state intact, but do not paint the prior DB output.
        self.output = if self.section == Section::Console {
            std::mem::take(&mut self.cached_console_output)
        } else {
            String::new()
        };
    }

    pub(super) fn change_section(&mut self, section: Section) {
        if self.section == section {
            return;
        }
        if self.section == Section::Console {
            self.cached_console_output = std::mem::take(&mut self.output);
        }
        self.output = if section == Section::Console {
            std::mem::take(&mut self.cached_console_output)
        } else {
            String::new()
        };
        self.console_set_review = None;
        self.section = section;
    }

    pub(super) fn remember_console_result(&mut self) {
        if self.section != Section::Console {
            self.cached_console_output.clone_from(&self.output);
        }
    }

    pub(super) fn marked(&self) -> &std::collections::BTreeSet<String> {
        &self.export_keys
    }

    pub(super) fn mark_loaded(&mut self, keys: Vec<String>) {
        self.clear_marked();
        self.export_keys.extend(keys);
    }

    pub(super) fn clear_marked(&mut self) {
        self.export_keys.clear();
        self.retire_delete_review();
    }

    pub(super) fn retire_delete_review(&mut self) {
        self.delete_review = None;
        self.delete_confirmation = TextEdit::new("");
    }

    fn start_delete_review(&mut self, scope: DeleteScope, origin: &'static str) {
        self.retire_delete_review();
        self.delete_review_sequence = self.delete_review_sequence.wrapping_add(1);
        self.delete_review = Some(DeleteReview {
            id: self.delete_review_sequence,
            scope,
            origin,
        });
    }

    fn take_delete_review(&mut self, expected: &DeleteReview) -> Option<KvTool> {
        if self.delete_review.as_ref() != Some(expected) {
            return None;
        }
        if self.delete_confirmation.text != format!("DELETE {}", expected.scope.keys.len()) {
            self.output = DELETE_CONFIRMATION_ERROR.into();
            return None;
        }
        let ticket = self.delete_review.take()?;
        let confirmation = std::mem::take(&mut self.delete_confirmation.text);
        self.delete_confirmation = TextEdit::new("");
        self.output.clear();
        Some(KvTool::DeleteMarked {
            keys: ticket.scope.keys,
            confirmation,
        })
    }

    fn recall(&mut self, older: bool) {
        let len = self.console_history.len();
        if len == 0 {
            return;
        }
        let index = match (older, self.console_index) {
            (true, None) => {
                self.console_unsent = self.command.text.clone();
                Some(len - 1)
            }
            (true, Some(i)) => Some(i.saturating_sub(1)),
            (false, Some(i)) if i + 1 < len => Some(i + 1),
            (false, Some(_)) => None,
            (false, None) => return,
        };
        self.console_index = index;
        // Keep the mounted TextEdit (and its focus) across repeated Up/Down.
        let recalled = index.map_or(&self.console_unsent, |i| &self.console_history[i]);
        self.command.replace_text(recalled.clone());
    }

    pub(super) fn record_console(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() || text.len() > 4096 {
            return;
        }
        if self.console_history.last().is_none_or(|last| last != text) {
            if self.console_history.len() == 30 {
                self.console_history.remove(0);
            }
            self.console_history.push(text.to_owned());
        }
        self.console_index = None;
        self.console_unsent.clear();
    }
}

fn event(s: &mut AppState, op: impl FnOnce(&ToolPanel) -> KvTool) {
    if let Some(vm) = &s.native_kv {
        let tool = op(&vm.tools);
        s.kv_tool(tool);
    }
}

fn terminal_submit(s: &mut AppState) {
    let Some(vm) = s.native_kv.as_mut() else {
        return;
    };
    let text = vm.tools.command.text.clone();
    vm.tools.console_set_review = if vm.writable {
        console_completions::simple_set(&text)
    } else {
        None
    };
    if vm.tools.console_set_review.is_none() {
        s.kv_tool(KvTool::Console(text));
    }
}

fn zip_export_keys(state: &KvWorkbench) -> Option<Vec<String>> {
    if state.tools.export_keys.is_empty() {
        state.selected.as_ref().map(|key| vec![key.clone()])
    } else {
        Some(state.tools.export_keys.iter().cloned().collect())
    }
}

fn tool_input<'a>(
    key: &'static str,
    value: &'a TextEdit,
    edit: fn(&mut ToolPanel) -> &mut TextEdit,
) -> TextField<'a> {
    TextField::standard(key, value)
        .height(28.0)
        .on_edit(move |s: &mut AppState| {
            s.native_kv
                .as_mut()
                .map(|vm| edit(&mut vm.tools))
                .unwrap_or(&mut s.detached_input)
        })
}

pub(super) fn view(state: &KvWorkbench, theme: Theme, dark: bool) -> El {
    let root = col().key("native-kv-tools").min_w(0.0).gap(8.0);
    // The All column is a natural-height child of a bounded scroll view.
    // Any grow(), even with zero weight, sets Rune's flex basis to zero.

    let fill = |root: El| root.flex_height();
    match state.tools.section {
        Section::Console => console::view(fill(root), state, theme, dark, None),
        Section::Monitor => monitor(fill(root), state, theme, dark),
        Section::PubSub => pubsub::view(fill(root), state, theme, dark),
        Section::All => all::view(root, state, theme, dark),
    }
}

fn monitor(root: El, state: &KvWorkbench, theme: Theme, dark: bool) -> El {
    let controls = row().gap(6.0).flex_wrap().children(
        [
            ("native-kv-overview", "Overview", KvTool::Overview),
            (
                "native-kv-memory-sample",
                "Sample large keys",
                KvTool::MemorySample,
            ),
            ("native-kv-info", "Server INFO", KvTool::Info),
            ("native-kv-slowlog", "Slow log", KvTool::SlowLog),
            (
                "native-kv-cluster-nodes",
                "Cluster nodes",
                KvTool::ClusterNodes,
            ),
            (
                "native-kv-monitor-start",
                "Start monitor",
                KvTool::MonitorStart,
            ),
            (
                "native-kv-monitor-read",
                "Read monitor",
                KvTool::MonitorRead,
            ),
            (
                "native-kv-monitor-stop",
                "Stop monitor",
                KvTool::MonitorStop,
            ),
        ]
        .into_iter()
        .map(|(key, label, op)| {
            control(key, label, theme).on_press(move |s: &mut AppState| s.kv_tool(op.clone()))
        }),
    );
    let heading = text("Server and monitoring").color(theme.text);
    if state.tools.section == Section::Monitor {
        return root
            .gap(0.0)
            .child(
                tool_header("native-kv-monitor-toolbar", dark)
                    .child(heading)
                    .child(controls),
            )
            .child(
                tool_output(state, theme)
                    .key("native-kv-monitor-output-scroll")
                    .padding(12.0),
            );
    }
    root.child(heading).child(controls)
}

fn pubsub_filter_needle(query: &str) -> String {
    if query.trim().is_empty() {
        String::new()
    } else {
        query.to_lowercase()
    }
}

fn pubsub_matches(message: &datazen_ui_api::native_kv::KvPubSubMessage, needle: &str) -> bool {
    needle.is_empty()
        || message.channel.to_lowercase().contains(needle)
        || message.payload.to_lowercase().contains(needle)
}

fn tool_header(key: &'static str, dark: bool) -> El {
    let kit = crate::ui::kit::kit(dark);
    crate::ui::layout::flexible_stack(key, 8.0)
        .padding(12.0)
        .fill(kit.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
}

fn tool_output(state: &KvWorkbench, theme: Theme) -> El {
    let panel = &state.tools;
    col().flex_height().w_full().scroll_xy().child(
        text(if panel.request.is_some() {
            "Working…".into()
        } else {
            if panel.output == super::transcript::LATEST {
                state.transcript.latest().to_owned()
            } else {
                panel.output.clone()
            }
        })
        .key("native-kv-tool-output")
        .color(theme.text),
    )
}

#[cfg(test)]
mod database_tool_lease_tests {
    use super::*;

    fn fixture_delete_scope() -> DeleteScope {
        DeleteScope {
            route: DatabaseToolRoute {
                connection: "fixture".into(),
                generation: 2,
                pane_id: "db0".into(),
                view_epoch: 3,
            },
            db: 0,
            scan_epoch: 4,
            mode_epoch: 5,
            keys: vec!["a".into(), "b".into()],
        }
    }

    #[test]
    fn entering_all_only_allows_the_tool_view_epoch_to_change() {
        let before = fixture_delete_scope();
        let mut after = before.clone();
        after.route.view_epoch += 1;
        let same = |target: &DeleteScope| {
            same_loaded_identity(
                target,
                &before.route,
                before.db,
                before.scan_epoch,
                before.mode_epoch,
                &before.keys,
            )
        };
        assert!(same(&after));
        after.keys.push("new mark".into());
        assert!(!same(&after));
        after.keys = before.keys.clone();
        after.db = 2;
        assert!(!same(&after));
        after.db = before.db;
        after.route.pane_id = "reopened".into();
        assert!(!same(&after));
        after.route.pane_id = before.route.pane_id.clone();
        after.scan_epoch += 1;
        assert!(!same(&after));
    }

    #[test]
    fn review_requires_exact_text_and_ticket_and_is_consumed_once() {
        let mut panel = ToolPanel::default();
        panel.start_delete_review(fixture_delete_scope(), DELETE_REVIEW_ORIGIN);
        let first = panel.delete_review.clone().unwrap();
        panel.delete_confirmation = TextEdit::new("delete 2");
        assert!(panel.take_delete_review(&first).is_none());
        assert_eq!(panel.output, DELETE_CONFIRMATION_ERROR);
        assert!(panel
            .delete_review
            .as_ref()
            .is_some_and(|review| review == &first));
        panel.retire_delete_review();
        panel.start_delete_review(fixture_delete_scope(), DELETE_REVIEW_ORIGIN);
        let second = panel.delete_review.clone().unwrap();
        panel.delete_confirmation = TextEdit::new("DELETE 2");
        assert!(panel.take_delete_review(&first).is_none());
        assert!(
            matches!(panel.take_delete_review(&second), Some(KvTool::DeleteMarked { keys, confirmation })
            if keys == vec!["a", "b"] && confirmation == "DELETE 2")
        );
        assert!(panel.take_delete_review(&second).is_none());
        assert!(panel.delete_confirmation.text.is_empty());
    }

    #[test]
    fn tool_drafts_restore_only_to_their_own_database_and_review_does_not_restore() {
        let mut panel = ToolPanel::default();
        panel.key_input = TextEdit::new("db0-key");
        panel.value_input = TextEdit::new("db0-value");
        panel.search = TextEdit::new("db0-search");
        panel.stream_group = TextEdit::new("db0-group");
        panel.stream_entry = TextEdit::new("db0-entry");
        panel.export_keys.insert("db0-key".into());
        panel.start_delete_review(fixture_delete_scope(), DELETE_REVIEW_ORIGIN);
        panel.delete_confirmation = TextEdit::new("DELETE");
        panel.command = TextEdit::new("GET db0-key");
        panel.channel = TextEdit::new("shared-channel");
        panel.patterns = TextEdit::new("shared-.*");
        panel.message = TextEdit::new("shared-payload");
        panel.output = "DB0 tools output".into();

        let mut db0 = DatabaseToolState::default();
        let mut db2 = DatabaseToolState::default();
        panel.swap_database_tools(&mut db0);
        panel.swap_database_tools(&mut db2);
        assert!(panel.key_input.text.is_empty() && panel.value_input.text.is_empty());
        assert!(panel.search.text.is_empty());
        assert!(panel.stream_group.text.is_empty() && panel.stream_entry.text.is_empty());
        assert!(panel.export_keys.is_empty() && panel.delete_review.is_none());
        assert!(panel.delete_confirmation.text.is_empty() && panel.command.text.is_empty());
        assert!(panel.output.is_empty());
        assert_eq!(panel.channel.text, "shared-channel");
        assert_eq!(panel.patterns.text, "shared-.*");
        assert_eq!(panel.message.text, "shared-payload");

        panel.key_input = TextEdit::new("db2-key");
        panel.swap_database_tools(&mut db2);
        panel.swap_database_tools(&mut db0);
        assert_eq!(panel.key_input.text, "db0-key");
        assert_eq!(panel.value_input.text, "db0-value");
        assert_eq!(panel.search.text, "db0-search");
        assert_eq!(panel.stream_group.text, "db0-group");
        assert_eq!(panel.stream_entry.text, "db0-entry");
        assert!(panel.export_keys.contains("db0-key"));
        assert!(panel.delete_review.is_none());
        assert!(panel.delete_confirmation.text.is_empty());
        assert_eq!(panel.command.text, "GET db0-key");
    }
}

#[cfg(test)]
mod pubsub_filter_tests {
    use super::{pubsub_filter_needle, pubsub_matches};
    use datazen_ui_api::native_kv::KvPubSubMessage;

    #[test]
    fn filters_by_channel_or_payload_and_not_time_or_sequence() {
        let row = KvPubSubMessage {
            id: 98,
            timestamp_ms: 123456,
            channel: "Release-Notes".into(),
            payload: "Build PASSED".into(),
        };
        assert!(pubsub_matches(&row, "release"));
        assert!(pubsub_matches(&row, "passed"));
        assert!(pubsub_matches(&row, ""));
        assert!(!pubsub_matches(&row, "123456"));
        assert_eq!(pubsub_filter_needle(" 	 "), "");
        assert_eq!(pubsub_filter_needle(" PASSED "), " passed ");
        assert!(!pubsub_matches(&row, &pubsub_filter_needle(" PASSED ")));
        assert!(pubsub_matches(&row, &pubsub_filter_needle(" PASSED")));
    }
}
