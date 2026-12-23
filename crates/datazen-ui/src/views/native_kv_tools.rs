//! Redis utility views; all network activity stays in typed host jobs.
use super::{control, AppState, DatabaseToolRoute, KvTool, KvWorkbench, TextEdit, TextField};
use datazen_ui_api::native_kv::RedisValueCodec;
use rune::{col, row, text, tok::Theme, El, Tx};

#[path = "native_kv_console.rs"]
mod console_completions;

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

impl Section {
    fn shows(self, section: Self) -> bool {
        self == Self::All || self == section
    }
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

pub(super) fn view(state: &KvWorkbench, theme: Theme, dark: bool) -> El {
    let panel = &state.tools;
    let button = |key, label, op: KvTool| {
        control(key, label, theme).on_press(move |s: &mut AppState| s.kv_tool(op.clone()))
    };
    let layout_console = panel.section == Section::Console;
    let layout_pubsub = panel.section == Section::PubSub;
    let layout_all = panel.section == Section::All;
    // Cap fields against the actual right lane, not the application width.
    // A conservative first paint gives the scroll viewport time to measure.
    let all_width = if layout_all {
        rune::memo::layout_size(ALL_SCROLL)
            .map(|[width, _]| width)
            .unwrap_or(160.0)
    } else {
        f32::INFINITY
    };
    let field_width = |preferred: f32| preferred.min((all_width - 12.0).max(1.0));
    let pubsub_size = layout_pubsub
        .then(|| rune::memo::layout_size("native-kv-right-pane").unwrap_or([280.0, 440.0]));
    let pubsub_wide = pubsub_size.is_some_and(|[width, _]| width >= PUBSUB_SPLIT_MIN);
    let pubsub_field = |preferred: f32| match pubsub_size {
        Some(_) if pubsub_wide => PUBSUB_FORM_WIDTH - 24.0,
        Some([width, _]) => preferred.min((width - 24.0).max(1.0)),
        None => field_width(preferred),
    };
    let command = TextField::new("native-kv-console-input", &panel.command).height(28.0);
    let command = if layout_console {
        command
            .grow()
            .min_width(64.0)
            .placeholder("Enter a Redis command…")
            .label("Redis command")
    } else {
        command.width(field_width(380.0))
    };
    let command = command
        .on_edit(|s: &mut AppState| {
            s.native_kv
                .as_mut()
                .map(|vm| &mut vm.tools.command)
                .unwrap_or(&mut s.native_kv_unused_input)
        })
        .on_submit(|s: &mut AppState, _| terminal_submit(s))
        .on_key(|s: &mut AppState, event: &rune::KeyEvent, _| {
            if event.mods.shift || event.mods.alt || event.mods.cmd || event.mods.ctrl {
                return false;
            }
            let Some(vm) = s.native_kv.as_mut() else {
                return false;
            };
            match event.key {
                rune::Key::Tab => {
                    let first = console_completions::completions(&vm.tools.command.text, &vm.keys)
                        .into_iter()
                        .next();
                    if let Some(first) = first {
                        vm.tools.command.replace_text(first.text);
                        true
                    } else {
                        false
                    }
                }
                rune::Key::Up | rune::Key::Down if !vm.tools.console_history.is_empty() => {
                    vm.tools.recall(event.key == rune::Key::Up);
                    true
                }
                _ => false,
            }
        })
        .build(dark);
    let mut suggestions = row()
        .gap(4.0)
        .flex_wrap()
        .key("native-kv-completion-options");
    for candidate in console_completions::completions(&panel.command.text, &state.keys) {
        suggestions = suggestions.child(control(&candidate.id, &candidate.label, theme).on_press(
            move |s: &mut AppState| {
                if let Some(vm) = s.native_kv.as_mut() {
                    vm.tools.command.replace_text(candidate.text.clone());
                }
            },
        ));
    }
    let console = row().gap(6.0);
    let console = if layout_console {
        console.w_full().center_y()
    } else {
        console.flex_wrap()
    };
    let mut console = console
        .child(
            text(format!("db{}>", state.db_index.unwrap_or(0)))
                .key("native-kv-console-prompt")
                .color(theme.text),
        )
        .child(command)
        .child(
            control("native-kv-console-run", "Run", theme).on_press(|s: &mut AppState| {
                event(s, |p| KvTool::Console(p.command.text.clone()));
            }),
        );
    let mut footer_actions = row().w_full().gap(6.0).flex_wrap();
    if !panel.console_history.is_empty() {
        for (key, label, older) in [
            ("native-kv-console-older", "Older", true),
            ("native-kv-console-newer", "Newer", false),
        ] {
            let recall = control(key, label, theme).on_press(move |s: &mut AppState| {
                if let Some(vm) = s.native_kv.as_mut() {
                    vm.tools.recall(older);
                }
            });
            if layout_console {
                footer_actions = footer_actions.child(recall);
            } else {
                console = console.child(recall);
            }
        }
    }
    let queue = control("native-kv-console-queue", "Queue", theme).on_press(|s: &mut AppState| {
        if let Some(vm) = s.native_kv.as_mut() {
            let command = vm.tools.command.text.trim();
            if !command.is_empty() && command.len() <= 4096 && vm.tools.console_queue.len() < 8 {
                vm.tools.console_queue.push(command.to_owned());
                vm.tools.command = TextEdit::new("");
            }
        }
    });
    if layout_console {
        footer_actions = footer_actions.child(queue);
    } else {
        console = console.child(queue);
    }
    let mut queued = row().gap(6.0).flex_wrap();
    if !panel.console_queue.is_empty() {
        queued = queued
            .child(
                text(format!("{} queued", panel.console_queue.len()))
                    .key("native-kv-console-count")
                    .color(theme.text),
            )
            .child(
                control("native-kv-console-run-batch", "Run queued commands", theme).on_press(
                    |s: &mut AppState| event(s, |p| KvTool::ConsoleBatch(p.console_queue.clone())),
                ),
            )
            .child(
                control("native-kv-console-clear-queue", "Clear queue", theme).on_press(
                    |s: &mut AppState| {
                        if let Some(vm) = s.native_kv.as_mut() {
                            vm.tools.console_queue.clear();
                        }
                    },
                ),
            );
    }
    let channel = TextField::new("native-kv-channel", &panel.channel)
        .label("Channels")
        .height(28.0)
        .width(pubsub_field(200.0))
        .on_edit(|s: &mut AppState| {
            s.native_kv
                .as_mut()
                .map(|vm| &mut vm.tools.channel)
                .unwrap_or(&mut s.native_kv_unused_input)
        })
        .build(dark);
    let patterns = TextField::new("native-kv-channel-patterns", &panel.patterns)
        .label("Patterns")
        .height(28.0)
        .width(pubsub_field(160.0))
        .on_edit(|s: &mut AppState| {
            s.native_kv
                .as_mut()
                .map(|vm| &mut vm.tools.patterns)
                .unwrap_or(&mut s.native_kv_unused_input)
        })
        .build(dark);
    let message = TextField::new("native-kv-message", &panel.message)
        .label("Message")
        .height(28.0)
        .width(pubsub_field(if layout_pubsub { 200.0 } else { 300.0 }))
        .on_edit(|s: &mut AppState| {
            s.native_kv
                .as_mut()
                .map(|vm| &mut vm.tools.message)
                .unwrap_or(&mut s.native_kv_unused_input)
        })
        .build(dark);
    let controls = row().gap(6.0).center_y().flex_wrap();
    let (inputs, mut pubsub) = if layout_pubsub {
        let fields = if pubsub_wide {
            col().w_full().gap(8.0)
        } else {
            row().w_full().gap(8.0).flex_wrap()
        };
        (
            Some(
                fields
                    .child(
                        col()
                            .gap(4.0)
                            .child(text("Channels").color(theme.text))
                            .child(channel),
                    )
                    .child(
                        col()
                            .gap(4.0)
                            .child(text("Patterns").color(theme.text))
                            .child(patterns),
                    ),
            ),
            controls,
        )
    } else {
        (
            None,
            controls
                .child(text("Channels").color(theme.text))
                .child(channel)
                .child(text("Patterns").color(theme.text))
                .child(patterns),
        )
    };
    pubsub = pubsub
        .child(
            control("native-kv-subscribe", "Subscribe", theme).on_press(|s: &mut AppState| {
                let Some(vm) = &s.native_kv else {
                    return;
                };
                let channels = vm.tools.channel.text.clone();
                let patterns = vm.tools.patterns.text.clone();
                s.kv_pubsub(super::KvPubSubAction::Add { channels, patterns });
            }),
        )
        .child(
            control("native-kv-read-messages", "Read messages", theme).on_press(
                |s: &mut AppState| {
                    s.kv_pubsub(super::KvPubSubAction::Read);
                },
            ),
        );
    if state.writable {
        pubsub =
            pubsub
                .child(message)
                .child(control("native-kv-publish", "Publish", theme).on_press(
                    |s: &mut AppState| {
                        event(s, |p| KvTool::Publish {
                            channel: p.channel.text.clone(),
                            message: p.message.text.clone(),
                        })
                    },
                ));
    }
    let search = TextField::new("native-kv-value-search", &panel.search)
        .height(28.0)
        .width(field_width(260.0))
        .on_edit(|s: &mut AppState| {
            s.native_kv
                .as_mut()
                .map(|vm| &mut vm.tools.search)
                .unwrap_or(&mut s.native_kv_unused_input)
        })
        .build(dark);
    let value_search = row()
        .gap(6.0)
        .flex_wrap()
        .child(search)
        .child(
            control(
                "native-kv-value-search-start",
                "Search String values",
                theme,
            )
            .on_press(|s: &mut AppState| {
                if let Some(vm) = &s.native_kv {
                    let op = KvTool::SearchStart {
                        query: vm.tools.search.text.clone(),
                        pattern: vm.pattern.clone(),
                    };
                    s.kv_tool(op);
                }
            }),
        )
        .child(button(
            "native-kv-value-search-next",
            "Next search batch",
            KvTool::SearchNext,
        ))
        .child(button(
            "native-kv-value-search-stop",
            "Stop search",
            KvTool::SearchStop,
        ));
    let management = if state.writable {
        let key = TextField::new("native-kv-manage-key", &panel.key_input)
            .height(28.0)
            .width(field_width(220.0))
            .on_edit(|s: &mut AppState| {
                s.native_kv
                    .as_mut()
                    .map(|vm| &mut vm.tools.key_input)
                    .unwrap_or(&mut s.native_kv_unused_input)
            })
            .build(dark);
        let value = TextField::new("native-kv-manage-value", &panel.value_input)
            .height(28.0)
            .width(field_width(220.0))
            .on_edit(|s: &mut AppState| {
                s.native_kv
                    .as_mut()
                    .map(|vm| &mut vm.tools.value_input)
                    .unwrap_or(&mut s.native_kv_unused_input)
            })
            .build(dark);
        let mut controls = row().gap(6.0).flex_wrap().child(key).child(value).child(
            control("native-kv-create", "Create String", theme).on_press(|s: &mut AppState| {
                event(s, |p| KvTool::CreateString {
                    key: p.key_input.text.clone(),
                    value: p.value_input.text.clone(),
                });
            }),
        );
        if let Some(selected) = &state.selected {
            let selected_rename = selected.clone();
            let selected_delete = selected.clone();
            controls = controls
                .child(
                    control("native-kv-rename", "Rename selected", theme).on_press(
                        move |s: &mut AppState| {
                            event(s, |p| KvTool::RenameKey {
                                key: selected_rename.clone(),
                                target: p.key_input.text.clone(),
                            });
                        },
                    ),
                )
                .child(
                    control("native-kv-delete", "Delete exact selected key", theme).on_press(
                        move |s: &mut AppState| {
                            event(s, |p| KvTool::DeleteKey {
                                key: selected_delete.clone(),
                                confirmation: p.key_input.text.clone(),
                            });
                        },
                    ),
                );
        }
        col()
            .gap(4.0)
            .child(
                text("Key management: name / value. Type the selected name to confirm deletion.")
                    .color(theme.text),
            )
            .child(controls)
    } else {
        col()
    };
    let selected = state.selected.clone();
    let mut files = row().gap(6.0).flex_wrap();
    if let Some(key) = selected.as_ref() {
        files = files.child(button(
            "native-kv-key-properties",
            "Key properties",
            KvTool::KeyProperties(key.clone()),
        ));
        if state
            .detail
            .as_ref()
            .is_some_and(|detail| detail.key_type == "string")
        {
            files = files
                .child(
                    control(
                        "native-kv-codec",
                        &format!("Codec: {}", panel.codec.token()),
                        theme,
                    )
                    .on_press(|s: &mut AppState| {
                        if let Some(vm) = s.native_kv.as_mut() {
                            vm.tools.codec = vm.tools.codec.next();
                        }
                    }),
                )
                .child(button(
                    "native-kv-decode-string",
                    "Decode selected String",
                    KvTool::DecodeString {
                        key: key.clone(),
                        codec: panel.codec,
                    },
                ));
        }
        if state
            .detail
            .as_ref()
            .is_some_and(|detail| detail.key_type == "stream")
        {
            let group = TextField::new("native-kv-stream-group", &panel.stream_group)
                .height(28.0)
                .width(field_width(160.0))
                .on_edit(|s: &mut AppState| {
                    s.native_kv
                        .as_mut()
                        .map(|vm| &mut vm.tools.stream_group)
                        .unwrap_or(&mut s.native_kv_unused_input)
                })
                .build(dark);
            files = files
                .child(button(
                    "native-kv-stream-groups",
                    "Stream groups",
                    KvTool::StreamGroups(key.clone()),
                ))
                .child(text("Group").color(theme.text))
                .child(group);
            for (control_key, label, mode) in [
                ("native-kv-stream-consumers", "Consumers", 0),
                ("native-kv-stream-pending", "Pending entries", 1),
                (
                    "native-kv-stream-create",
                    "Create group from first entry",
                    2,
                ),
            ] {
                if mode == 2 && !state.writable {
                    continue;
                }
                let stream = key.clone();
                files = files.child(control(control_key, label, theme).on_press(
                    move |s: &mut AppState| {
                        event(s, |p| match mode {
                            0 => KvTool::StreamConsumers {
                                key: stream.clone(),
                                group: p.stream_group.text.clone(),
                            },
                            1 => KvTool::StreamPending {
                                key: stream.clone(),
                                group: p.stream_group.text.clone(),
                            },
                            _ => KvTool::StreamCreateGroup {
                                key: stream.clone(),
                                group: p.stream_group.text.clone(),
                            },
                        });
                    },
                ));
            }
            if state.writable {
                let id = TextField::new("native-kv-stream-entry", &panel.stream_entry)
                    .height(28.0)
                    .width(field_width(180.0))
                    .on_edit(|s: &mut AppState| {
                        s.native_kv
                            .as_mut()
                            .map(|vm| &mut vm.tools.stream_entry)
                            .unwrap_or(&mut s.native_kv_unused_input)
                    })
                    .build(dark);
                let stream = key.clone();
                files = files
                    .child(text("Pending ID").color(theme.text))
                    .child(id)
                    .child(
                        control("native-kv-stream-ack", "Acknowledge exact ID", theme).on_press(
                            move |s: &mut AppState| {
                                event(s, |p| KvTool::StreamAck {
                                    key: stream.clone(),
                                    group: p.stream_group.text.clone(),
                                    entry: p.stream_entry.text.clone(),
                                });
                            },
                        ),
                    );
            }
        }
    }
    let mut zip = row().gap(6.0).flex_wrap();
    if let Some(keys) = zip_export_keys(state) {
        let expected = state.database_tool_route();
        let scan = state.pane.mark_scan_epoch;
        zip = zip.child(
            control(
                "native-kv-export",
                if panel.export_keys.is_empty() {
                    "Export selected ZIP"
                } else {
                    "Export marked keys ZIP"
                },
                theme,
            )
            .on_press_tx(move |s: &mut AppState, tx: &mut rune::Tx| {
                if !s.native_kv.as_ref().is_some_and(|vm| {
                    expected.is_some()
                        && vm.database_tool_route() == expected
                        && vm.pane.mark_scan_epoch == scan
                        && zip_export_keys(vm).as_deref() == Some(keys.as_slice())
                }) {
                    return;
                }
                let Some(ticket) = s.begin_kv_database_picker(super::DatabasePickerKind::Export)
                else {
                    return;
                };
                let keys = keys.clone();
                tx.save_file(
                    rune::FileDialogOptions {
                        title: "Export selected Redis keys".into(),
                        file_name: Some("redis-keys.zip".into()),
                        ..Default::default()
                    }
                    .filter("Redis ZIP", &["zip"]),
                    move |s: &mut AppState, picked, _| {
                        if s.finish_kv_database_picker(&ticket, super::DatabasePickerKind::Export)
                            && s.native_kv.as_ref().is_some_and(|vm| {
                                vm.pane.mark_scan_epoch == scan
                                    && zip_export_keys(vm).as_deref() == Some(keys.as_slice())
                            })
                        {
                            if let Ok(Some(path)) = picked {
                                s.kv_tool(KvTool::Export {
                                    keys: keys.clone(),
                                    path,
                                });
                            }
                        }
                    },
                );
            }),
        );
    }
    if let Some(key) = state.selected.as_ref() {
        let key = key.clone();
        let marked = panel.export_keys.contains(&key);
        if marked || panel.export_keys.len() < 128 {
            zip = zip.child(
                control(
                    "native-kv-mark-export",
                    if marked { "Unmark key" } else { "Mark key" },
                    theme,
                )
                .on_press(move |s: &mut AppState| {
                    if let Some(vm) = s.native_kv.as_mut() {
                        vm.tools.retire_delete_review();
                        if !vm.tools.export_keys.remove(&key) && vm.tools.export_keys.len() < 128 {
                            vm.tools.export_keys.insert(key.clone());
                        }
                    }
                }),
            );
        }
    }
    if !panel.export_keys.is_empty() {
        zip = zip.child(
            control(
                "native-kv-clear-export",
                &format!("Clear {} marked", panel.export_keys.len()),
                theme,
            )
            .on_press(|s: &mut AppState| {
                if let Some(vm) = s.native_kv.as_mut() {
                    vm.tools.clear_marked();
                }
            }),
        );
    }
    if state.writable {
        zip = zip.child(
            control("native-kv-import", "Import ZIP without overwriting", theme).on_press_tx(
                |s: &mut AppState, tx: &mut rune::Tx| {
                    let Some(ticket) =
                        s.begin_kv_database_picker(super::DatabasePickerKind::Import)
                    else {
                        return;
                    };
                    tx.open_file(
                        rune::FileDialogOptions {
                            title: "Import trusted Redis archive without overwriting existing keys"
                                .into(),
                            ..Default::default()
                        }
                        .filter("Redis ZIP", &["zip"]),
                        move |s: &mut AppState, picked, _| {
                            if s.finish_kv_database_picker(
                                &ticket,
                                super::DatabasePickerKind::Import,
                            ) {
                                if let Ok(Some(path)) = picked {
                                    s.kv_tool(KvTool::Import { path });
                                }
                            }
                        },
                    );
                },
            ),
        );
    }
    let zip = col()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(
            text("Redis ZIP tools")
                .key(ZIP_HEADING)
                .color(theme.text)
                .focusable(true),
        )
        .children(
            (state.selected.is_none() && panel.export_keys.is_empty()).then(|| {
                text(if state.writable {
                    "Select a key for selected export. Import does not overwrite existing keys."
                } else {
                    "Select a key for selected export. Import is unavailable in read-only mode."
                })
                .color(theme.text_secondary)
                .wrap()
            }),
        )
        .child(zip)
        .children(super::zip_pattern::view(
            state,
            field_width(224.0),
            theme,
            dark,
        ));
    let mut review = col();
    if let Some(scope) = delete_scope(state) {
        if let Some(ticket) = panel
            .delete_review
            .as_ref()
            .filter(|ticket| ticket.scope == scope)
        {
            let label = format!(
                "To delete these keys from DB {}, type DELETE {}.",
                ticket.scope.db,
                ticket.scope.keys.len(),
            );
            let names = ticket
                .scope
                .keys
                .iter()
                .map(|key| format!("{key:?}"))
                .collect::<Vec<_>>()
                .join("\n");
            let field_ticket = ticket.clone();
            let submit_ticket = ticket.clone();
            let cancel_ticket = ticket.clone();
            review = review
                .child(text(label).color(theme.text))
                .child(
                    col()
                        .h(80.0)
                        .scroll_xy()
                        .child(text(names).key("native-kv-delete-preview")),
                )
                .child(
                    row()
                        .gap(5.0)
                        .flex_wrap()
                        .child(
                            TextField::new("native-kv-delete-confirm", &panel.delete_confirmation)
                                .height(28.0)
                                .width(field_width(170.0))
                                .on_edit(move |s: &mut AppState| {
                                    if current_delete_scope(s, &field_ticket.scope)
                                        && s.native_kv.as_ref().is_some_and(|vm| {
                                            vm.tools.delete_review.as_ref() == Some(&field_ticket)
                                        })
                                    {
                                        return &mut s
                                            .native_kv
                                            .as_mut()
                                            .expect("current review")
                                            .tools
                                            .delete_confirmation;
                                    }
                                    &mut s.native_kv_unused_input
                                })
                                .build(dark),
                        )
                        .child(
                            control("native-kv-delete-marked", "Delete reviewed keys", theme)
                                .on_press(move |s: &mut AppState| {
                                    if !current_delete_scope(s, &submit_ticket.scope) {
                                        return;
                                    }
                                    let Some(vm) = s.native_kv.as_mut() else {
                                        return;
                                    };
                                    if !vm.can_change_view() {
                                        return;
                                    }
                                    // Exact ticket is consumed before dispatch, including a
                                    // synchronous adapter rejection. Never retry implicitly.
                                    if let Some(tool) = vm.tools.take_delete_review(&submit_ticket)
                                    {
                                        s.kv_tool(tool);
                                    }
                                }),
                        )
                        .child({
                            let cancel = move |s: &mut AppState, tx: &mut Tx| {
                                if !current_delete_scope(s, &cancel_ticket.scope) {
                                    return;
                                }
                                if let Some(vm) = s.native_kv.as_mut() {
                                    if vm.tools.delete_review.as_ref() == Some(&cancel_ticket) {
                                        vm.tools.retire_delete_review();
                                        tx.focus(cancel_ticket.origin, tx.by_keys());
                                    }
                                }
                            };
                            crate::ui::dialog::focused_enter(
                                control(DELETE_REVIEW_CANCEL, "Cancel", theme)
                                    .on_press_tx(cancel.clone()),
                                DELETE_REVIEW_CANCEL.to_owned(),
                                cancel,
                            )
                        }),
                );
        } else {
            review = review.child(
                control(
                    DELETE_REVIEW_ORIGIN,
                    "Review marked keys for deletion",
                    theme,
                )
                .on_press(move |s: &mut AppState| {
                    if !current_delete_scope(s, &scope) {
                        return;
                    }
                    if let Some(vm) = s.native_kv.as_mut() {
                        if !vm
                            .tools
                            .delete_review
                            .as_ref()
                            .is_some_and(|r| r.scope == scope)
                            && vm.can_change_view()
                        {
                            vm.tools
                                .start_delete_review(scope.clone(), DELETE_REVIEW_ORIGIN);
                        }
                    }
                }),
            );
        }
    }
    let root = col().key("native-kv-tools").min_w(0.0).gap(8.0);
    // The All column is a natural-height child of a bounded scroll view.
    // Any grow(), even with zero weight, sets Rune's flex basis to zero.
    let mut root = if layout_all {
        root
    } else {
        root.grow(1.0).min_h(0.0)
    };
    if layout_console {
        let kit = crate::ui::kit::kit(dark);
        let header = row()
            .key("native-kv-console-toolbar")
            .w_full()
            .min_w(0.0)
            .gap(6.0)
            .center_y()
            .px(12.0)
            .py(6.0)
            .fill(kit.c.layer_01)
            .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
            .child(
                text("Enter: run · ↑/↓: history · Tab: complete")
                    .key("native-kv-console-shortcuts")
                    .color(kit.c.text_muted)
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap(),
            )
            .child(
                text("Read-only console")
                    .key("native-kv-console-heading")
                    .color(kit.c.text_base),
            );
        let mut footer = col()
            .key("native-kv-console-footer")
            .w_full()
            .min_w(0.0)
            .gap(4.0)
            .px(12.0)
            .py(6.0)
            .fill(kit.c.layer_01)
            .border_sides([1.0, 0.0, 0.0, 0.0], kit.c.border_base);
        footer = footer.child(suggestions);
        if !panel.console_queue.is_empty() {
            footer = footer.child(queued);
        }
        if panel.console_set_review.is_some() {
            footer = footer.child(console_completions::set_review(state, theme));
        }
        return root
            .child(header)
            .child(super::transcript::view(state, theme))
            .child(footer.child(footer_actions).child(console));
    }
    if panel.section.shows(Section::Console) {
        root = root
            .child(text("Read-only console").color(theme.text))
            .child(console)
            .child(suggestions)
            .child(queued)
            .child(console_completions::set_review(state, theme));
    }
    if panel.section.shows(Section::Monitor) {
        let controls = row()
            .gap(6.0)
            .flex_wrap()
            .child(button("native-kv-overview", "Overview", KvTool::Overview))
            .child(button(
                "native-kv-memory-sample",
                "Sample large keys",
                KvTool::MemorySample,
            ))
            .child(button("native-kv-info", "Server INFO", KvTool::Info))
            .child(button("native-kv-slowlog", "Slow log", KvTool::SlowLog))
            .child(button(
                "native-kv-cluster-nodes",
                "Cluster nodes",
                KvTool::ClusterNodes,
            ))
            .child(button(
                "native-kv-monitor-start",
                "Start monitor",
                KvTool::MonitorStart,
            ))
            .child(button(
                "native-kv-monitor-read",
                "Read monitor",
                KvTool::MonitorRead,
            ))
            .child(button(
                "native-kv-monitor-stop",
                "Stop monitor",
                KvTool::MonitorStop,
            ));
        let heading = text("Server and monitoring").color(theme.text);
        if panel.section == Section::Monitor {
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
        root = root.child(heading).child(controls);
    }
    if panel.section.shows(Section::PubSub) {
        let heading = text("Pub/Sub: comma-separated channels or patterns")
            .color(theme.text)
            .wrap();
        if let Some([_, height]) = pubsub_size {
            let groups = state
                .pubsub
                .groups
                .iter()
                .fold(col().gap(4.0).w_full(), |list, group| {
                    let id = group.id;
                    let label = group
                        .channels
                        .iter()
                        .map(|name| format!("Channel: {name}"))
                        .chain(group.patterns.iter().map(|name| format!("Pattern: {name}")))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let key = format!("native-kv-unsubscribe-{id}");
                    list.child(
                        col()
                            .w_full()
                            .gap(3.0)
                            .child(text(label).color(theme.text).wrap())
                            .child(control(&key, "Unsubscribe", theme).on_press(
                                move |s: &mut AppState| {
                                    s.kv_pubsub(super::KvPubSubAction::Remove { group: id });
                                },
                            )),
                    )
                });
            let form = tool_header("native-kv-pubsub-toolbar", dark)
                .child(heading)
                .children(inputs)
                .child(pubsub)
                .child(groups);
            return root.gap(0.0).child(pubsub_layout(
                state,
                form,
                pubsub_wide,
                height,
                theme,
                dark,
            ));
        }
        root = root.child(heading).child(
            control("native-kv-open-pubsub", "Open Pub/Sub", theme).on_press(|s: &mut AppState| {
                s.kv_show_tools(Some(Section::PubSub));
            }),
        );
    }
    if layout_all {
        // The section tabs are a sibling above this viewport. Scroll the
        // entire legacy controls stack instead of only its last child.
        let controls = root
            .w_full()
            .child(value_search)
            .child(management)
            .children(super::typed_create::tools_entry(state, theme))
            .child(files)
            .child(zip)
            .child(review)
            // Reserve real output height independently of the controls stack.
            .child(
                col()
                    .key("native-kv-all-output")
                    .w_full()
                    .h(180.0)
                    .child(tool_output(state, theme)),
            );
        return col()
            .key(ALL_SCROLL)
            .w_full()
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .child(controls);
    }
    root.child(tool_output(state, theme))
}

const PUBSUB_FORM_WIDTH: f32 = 360.0;
// Select by the measured right pane, so dragging the workspace split also
// switches layout. Leave at least 248 logical pixels for the message lane.
const PUBSUB_SPLIT_MIN: f32 = PUBSUB_FORM_WIDTH + 248.0;

fn pubsub_layout(
    state: &KvWorkbench,
    form: El,
    wide: bool,
    height: f32,
    theme: Theme,
    dark: bool,
) -> El {
    let scroll = rune::ScrollSpec {
        stick_bottom: false,
    };
    let panel = &state.tools;
    let live = &state.pubsub;
    let kit = crate::ui::kit::kit(dark);
    let needle = pubsub_filter_needle(&live.filter.text);
    let shown: Vec<_> = live
        .rows
        .iter()
        .filter(|message| pubsub_matches(message, &needle))
        .collect();
    let count = if needle.is_empty() {
        format!("{} messages", live.rows.len())
    } else {
        format!("{} of {} messages", shown.len(), live.rows.len())
    };
    let search = TextField::new("native-kv-pubsub-filter", &live.filter)
        .label("Filter messages")
        .placeholder("Filter messages")
        .height(28.0)
        .width(144.0)
        .on_edit(|s: &mut AppState| {
            s.native_kv
                .as_mut()
                .map(|vm| &mut vm.pubsub.filter)
                .unwrap_or(&mut s.native_kv_unused_input)
        })
        .build(dark);
    let clear = rune_kit::Button::new("Clear")
        .control_size(rune_kit::ControlSize::Small)
        .disabled(live.rows.is_empty())
        .on_press(|s: &mut AppState| {
            if let Some(vm) = &mut s.native_kv {
                vm.pubsub.clear();
            }
        })
        .build(kit)
        .key("native-kv-pubsub-clear");
    let heading = tool_header("native-kv-pubsub-messages-heading", dark)
        .child(
            row()
                .gap(8.0)
                .flex_wrap()
                .child(
                    text(if !live.groups.is_empty() {
                        "Messages · Subscribed"
                    } else {
                        "Messages"
                    })
                    .color(theme.text),
                )
                .child(
                    text(count)
                        .key("native-kv-pubsub-count")
                        .color(kit.c.text_muted),
                ),
        )
        .child(
            row()
                .center_y()
                .gap(6.0)
                .flex_wrap()
                .child(search)
                .child(clear),
        );
    let status = if panel.request.is_some() {
        Some("Working…")
    } else if panel.output.is_empty() {
        None
    } else {
        Some(panel.output.as_str())
    };
    let mut output = col()
        .key("native-kv-pubsub-output-scroll")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .padding(12.0)
        .gap(6.0)
        .scroll_xy()
        .children(status.map(|status| {
            text(status)
                .key("native-kv-pubsub-action-status")
                .color(theme.text)
                .wrap()
        }))
        .children(live.error.as_deref().map(|error| {
            text(error)
                .key("native-kv-pubsub-error")
                .color(theme.text)
                .wrap()
        }));
    if shown.is_empty() {
        let empty = if !live.rows.is_empty() {
            "No matching messages."
        } else if !live.groups.is_empty() {
            "Waiting for messages…"
        } else {
            "Subscribe to channels or patterns to see messages."
        };
        output = output.child(
            text(empty)
                .key("native-kv-pubsub-empty")
                .color(kit.c.text_muted)
                .wrap(),
        );
    } else {
        for message in shown {
            let time = i64::try_from(message.timestamp_ms)
                .ok()
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map_or_else(
                    || "Time unavailable".into(),
                    |time| time.format("%H:%M:%S%.3f UTC").to_string(),
                );
            output = output.child(
                col()
                    .key(format!("native-kv-pubsub-row-{}", message.id))
                    .w_full()
                    .min_w(0.0)
                    .gap(3.0)
                    .padding(6.0)
                    .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
                    .child(
                        row()
                            .gap(8.0)
                            .flex_wrap()
                            .child(text(time).color(kit.c.text_muted))
                            .child(text(message.channel.as_str()).color(theme.text).wrap()),
                    )
                    .child(text(message.payload.as_str()).color(theme.text).wrap()),
            );
        }
    }
    let messages = col()
        .key("native-kv-pubsub-messages")
        .min_w(0.0)
        .min_h(0.0)
        .grow(1.0)
        .child(heading)
        .child(output);
    if wide {
        let kit = crate::ui::kit::kit(dark);
        row()
            .key("native-kv-pubsub-split")
            .w_full()
            .min_h(0.0)
            .grow(1.0)
            .items_stretch()
            .child(
                col()
                    .key("native-kv-pubsub-form-scroll")
                    .w(PUBSUB_FORM_WIDTH)
                    .min_h(0.0)
                    .border_sides([0.0, 1.0, 0.0, 0.0], kit.c.border_base)
                    .scroll(scroll)
                    .child(form),
            )
            .child(messages)
    } else {
        // Keep controls scrollable when the pane is short or the writable
        // Publish controls wrap. The shared section strip is 40 pixels high.
        let controls_max = ((height - 40.0) * 0.54).max(0.0);
        col()
            .key("native-kv-pubsub-stack")
            .w_full()
            .min_h(0.0)
            .grow(1.0)
            .child(
                col()
                    .key("native-kv-pubsub-form-scroll")
                    .w_full()
                    .max_h(controls_max)
                    .scroll(scroll)
                    .child(form),
            )
            .child(messages)
    }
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
    col()
        .key(key)
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .padding(12.0)
        .fill(kit.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
}

fn tool_output(state: &KvWorkbench, theme: Theme) -> El {
    let panel = &state.tools;
    col().grow(1.0).min_h(0.0).w_full().scroll_xy().child(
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
