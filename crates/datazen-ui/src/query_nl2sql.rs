use std::time::{Duration, Instant};

use datazen_ui_api::native_sql_generation::{
    NativeSqlGenerationRequest, NativeSqlGenerationUpdate,
};
use rune::{KeyEvent, Tx};

use crate::components::ai::{
    ai_input::AiInputState,
    context_picker::{PickerKeyOutcome, PickerView},
    nl2_sql_panel::{sql_write_action, Nl2SqlPanel, Nl2SqlPanelVm, COPIED_FEEDBACK_MS},
    ContextItem, ContextKind, ContextPickerState,
};
use crate::{state_def::AppState, types::Section};

#[derive(Default)]
pub(crate) struct State {
    pub(crate) visible: bool,
    input: AiInputState,
    vm: Nl2SqlPanelVm,
    streaming_sql: String,
    owner_tab: Option<u32>,
    target: Option<datazen_ui_api::NativeQueryDatabase>,
    copied_until: Option<Instant>,
    picker: ContextPickerState,
    picker_was_open: bool,
    picker_query: Option<String>,
    picker_table_target: Option<datazen_ui_api::NativeQueryDatabase>,
    picker_files_loaded: bool,
}

pub(crate) fn view(state: &AppState, dark: bool) -> rune::El {
    let target = state.query_database_target();
    let database = target
        .as_ref()
        .map(|target| target.database.as_str())
        .unwrap_or_default();
    let connection_id = target
        .as_ref()
        .map(|target| target.connection_id.as_str())
        .unwrap_or_default();
    let dialect = database_dialect(state, connection_id);
    let mut panel =
        Nl2SqlPanel::<AppState>::new(&state.query.query_nl2sql.vm, &state.query.query_nl2sql.input, database)
            .input_state_access(|state| &mut state.query.query_nl2sql.input)
            .on_items_change(|state, items| state.query.query_nl2sql.input.set_items(items))
            .on_generate(AppState::generate_query_nl2sql)
            .on_stop(AppState::cancel_query_nl2sql)
            .on_copy_tx(AppState::copy_query_nl2sql)
            .on_clear(AppState::clear_query_nl2sql)
            .on_open_ai_settings(|state| state.open_settings(Some("ai")))
            .on_toggle_memory(|state| {
                state.query.query_nl2sql.vm.memory_open = !state.query.query_nl2sql.vm.memory_open;
            })
            .on_focus_memory(|state, reference| {
                state.query.query_nl2sql.vm.memory_focused = Some(reference);
            });
    if let Some(query) = state.query.query_nl2sql.input.picker_query() {
        panel = panel.context_picker(
            &state.query.query_nl2sql.picker,
            query,
            target.is_some(),
            |state| &mut state.query.query_nl2sql.picker,
            |state, item, tx| {
                state.select_query_nl2sql_context(item);
                tx.focus("ai-input-text", true);
            },
            |state| state.query.query_nl2sql.input.close_picker(),
            |state, event| state.forward_query_nl2sql_picker_key(event),
        );
    }
    panel.build(&crate::ui::kit::kit(dark), &dialect)
}

fn context_tables(
    catalog: Option<&datazen_ui_api::Catalog>,
    target: Option<&datazen_ui_api::NativeQueryDatabase>,
) -> Vec<ContextItem> {
    let (Some(catalog), Some(target)) = (catalog, target) else {
        return Vec::new();
    };
    let Some(database) = catalog
        .databases
        .iter()
        .find(|database| database.name == target.database)
    else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for schema in &database.schemas {
        for name in schema.tables.iter().chain(&schema.views) {
            let id = if schema.name.is_empty() {
                name.clone()
            } else {
                format!("{}.{}", schema.name, name)
            };
            items.push(ContextItem {
                kind: ContextKind::Table,
                id: id.clone(),
                name: id,
            });
        }
    }
    items
}

fn flatten_context_entries(entries: &[datazen_ui_api::ContextEntry], into: &mut Vec<ContextItem>) {
    for entry in entries {
        let kind = if entry.is_dir {
            ContextKind::Dir
        } else {
            ContextKind::File
        };
        into.push(ContextItem {
            kind,
            id: entry.path.clone(),
            name: entry.name.clone(),
        });
        if let Some(children) = &entry.children {
            flatten_context_entries(children, into);
        }
    }
}

fn database_dialect(state: &AppState, connection_id: &str) -> String {
    state
        .desktop_profile(connection_id)
        .map(|connection| connection.engine.clone())
        .unwrap_or_else(|| "sql".to_owned())
}

impl AppState {
    pub(crate) fn toggle_query_nl2sql(&mut self) {
        self.query.query_nl2sql.visible = !self.query.query_nl2sql.visible;
        if self.query.query_nl2sql.visible
            && self
                .query_editor_viewport()
                .is_some_and(|owner| owner.owns_current_query(self))
        {
            self.refresh_native_ai_profile_snapshot();
            self.query.query_nl2sql.vm.is_configured = self.ai.native_ai_profiles.configured();
        }
    }

    pub(crate) fn generate_query_nl2sql(&mut self) {
        if self.query.query_nl2sql.vm.is_generating
            || self.active != Section::Workspace
            || self.query.query_nl2sql.input.text().trim().is_empty()
        {
            return;
        }
        let Some(owner_tab) = self.snippet_edit_owner() else {
            return;
        };
        let Some(target) = self.query_database_target() else {
            return;
        };
        let (context_files, context_tables) =
            crate::components::ai::nl2_sql_panel::split_context_items(
                self.query.query_nl2sql.input.items(),
            );
        let request = NativeSqlGenerationRequest {
            language: self.builtin_language(),
            target: target.clone(),
            natural_language: self.query.query_nl2sql.input.text().to_owned(),
            current_table: None,
            recent_queries: Vec::new(),
            context_tables,
            context_files,
        };
        let Some(id) = self.desktop.begin_native_sql_generation(request) else {
            self.query.query_nl2sql.vm.error = Some(crate::i18n::t("ai.nativeChatFailed").to_owned());
            return;
        };
        self.query.query_nl2sql.vm.input = self.query.query_nl2sql.input.text().to_owned();
        self.query.query_nl2sql.vm.is_generating = true;
        self.query.query_nl2sql.vm.request_id = Some(id);
        self.query.query_nl2sql.vm.streaming_preview.clear();
        self.query.query_nl2sql.vm.generated_sql.clear();
        self.query.query_nl2sql.vm.error = None;
        self.query.query_nl2sql.input.set_items(Vec::new());
        self.query.query_nl2sql.streaming_sql.clear();
        self.query.query_nl2sql.owner_tab = Some(owner_tab);
        self.query.query_nl2sql.target = Some(target);
    }

    pub(crate) fn cancel_query_nl2sql(&mut self) {
        if let Some(id) = self.query.query_nl2sql.vm.request_id.take() {
            self.desktop.cancel_native_sql_generation(&id);
        }
        self.query.query_nl2sql.vm.is_generating = false;
        self.query.query_nl2sql.owner_tab = None;
        self.query.query_nl2sql.target = None;
    }

    pub(crate) fn clear_query_nl2sql(&mut self) {
        self.cancel_query_nl2sql();
        self.query.query_nl2sql.input = AiInputState::new();
        self.query.query_nl2sql.vm = Nl2SqlPanelVm::default();
        self.query.query_nl2sql.streaming_sql.clear();
        self.query.query_nl2sql.copied_until = None;
    }

    pub(crate) fn copy_query_nl2sql(&mut self, tx: &mut Tx) {
        let sql = self.query.query_nl2sql.vm.generated_sql.clone();
        if sql.is_empty() {
            return;
        }
        tx.copy_then(sql, |state: &mut AppState, result, tx| {
            let copied = result.is_ok();
            state.query.query_nl2sql.vm.copied = copied;
            state.query.query_nl2sql.copied_until =
                copied.then(|| Instant::now() + Duration::from_millis(COPIED_FEEDBACK_MS));
            if copied {
                tx.wake_after(Duration::from_millis(COPIED_FEEDBACK_MS));
            }
        });
    }

    pub(crate) fn sync_query_nl2sql(&mut self, tx: &mut Tx) -> bool {
        self.query.query_nl2sql.vm.is_configured = self.ai.native_ai_profiles.configured();
        self.query.query_nl2sql.vm.input = self.query.query_nl2sql.input.text().to_owned();
        let mut changed = self.sync_query_nl2sql_picker();
        if self.query.query_nl2sql.vm.is_generating {
            let same_owner = self.query.query_nl2sql.owner_tab == self.snippet_edit_owner();
            let same_target = self.query.query_nl2sql.target == self.query_database_target();
            if !same_owner || !same_target {
                self.cancel_query_nl2sql();
                changed = true;
            }
        }
        for update in self.desktop.poll_native_sql_generation() {
            match update {
                NativeSqlGenerationUpdate::Chunk { id, delta }
                    if self.query.query_nl2sql.vm.request_id.as_deref() == Some(&id) =>
                {
                    self.query.query_nl2sql.streaming_sql.push_str(&delta);
                    self.query.query_nl2sql.vm.streaming_preview =
                        datazen_ui_api::extract_sql_streaming(&self.query.query_nl2sql.streaming_sql);
                    changed = true;
                }
                NativeSqlGenerationUpdate::Finished {
                    id,
                    succeeded,
                    generated_sql,
                } if self.query.query_nl2sql.vm.request_id.as_deref() == Some(&id) => {
                    let same_owner = self.query.query_nl2sql.owner_tab == self.snippet_edit_owner();
                    self.query.query_nl2sql.vm.request_id = None;
                    self.query.query_nl2sql.vm.is_generating = false;
                    self.query.query_nl2sql.owner_tab = None;
                    let still_owned = self.query.query_nl2sql.target.as_ref().is_some_and(|target| {
                        self.query_database_target().as_ref() == Some(target)
                    }) && same_owner;
                    self.query.query_nl2sql.target = None;
                    if succeeded {
                        if let Some(sql) = generated_sql.filter(|sql| !sql.trim().is_empty()) {
                            if still_owned
                                && sql_write_action(
                                    false,
                                    &sql,
                                    &self.query.query_nl2sql.vm.generated_sql,
                                )
                                .is_some()
                            {
                                self.insert_ai_sql(&sql);
                            }
                            self.query.query_nl2sql.vm.generated_sql = sql;
                            self.query.query_nl2sql.vm.error = None;
                        } else {
                            self.query.query_nl2sql.vm.error =
                                Some(crate::i18n::t("ai.nativeChatFailed").to_owned());
                        }
                    } else {
                        self.query.query_nl2sql.vm.error =
                            Some(crate::i18n::t("ai.nativeChatFailed").to_owned());
                    }
                    self.query.query_nl2sql.streaming_sql.clear();
                    changed = true;
                }
                _ => {}
            }
        }
        if self.query.query_nl2sql.vm.request_id.is_some() {
            tx.wake_after(Duration::from_millis(35));
        }
        if self
            .query.query_nl2sql
            .copied_until
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.query.query_nl2sql.copied_until = None;
            self.query.query_nl2sql.vm.copied = false;
            changed = true;
        }
        if let Some(deadline) = self.query.query_nl2sql.copied_until {
            tx.wake_after(deadline.saturating_duration_since(Instant::now()));
        }
        changed
    }

    fn sync_query_nl2sql_picker(&mut self) -> bool {
        let open = self.query.query_nl2sql.input.picker_open();
        let mut changed = false;
        let query = self.query.query_nl2sql.input.picker_query();
        if self.query.query_nl2sql.picker_query != query {
            self.query.query_nl2sql.picker.reset_active_index();
            self.query.query_nl2sql.picker_query = query;
            changed = true;
        }
        if open && !self.query.query_nl2sql.picker_was_open {
            self.query.query_nl2sql.picker.set_view(PickerView::Root);
            self.query.query_nl2sql.picker_table_target = None;
            self.query.query_nl2sql.picker_files_loaded = false;
            changed = true;
        }
        self.query.query_nl2sql.picker_was_open = open;
        if !open {
            self.query.query_nl2sql.picker_table_target = None;
            self.query.query_nl2sql.picker_files_loaded = false;
            return changed;
        }
        match self.query.query_nl2sql.picker.view() {
            PickerView::Root => {}
            PickerView::Tables => {
                let target = self.query_database_target();
                if self.query.query_nl2sql.picker_table_target != target {
                    let items = context_tables(self.connection.desktop_catalog.as_ref(), target.as_ref());
                    self.query.query_nl2sql.picker.set_tables(items);
                    let query = self.query.query_nl2sql.input.picker_query().unwrap_or_default();
                    let show_tables = target.is_some();
                    let rows = self.query.query_nl2sql.picker.rows(&query, show_tables);
                    self.query.query_nl2sql.picker.clamp_active(rows.len());
                    self.query.query_nl2sql.picker_table_target = target;
                    changed = true;
                }
            }
            PickerView::Files if !self.query.query_nl2sql.picker_files_loaded => {
                let mut items = Vec::new();
                if let Some(entries) = self.desktop.list_native_ai_context_files() {
                    flatten_context_entries(&entries, &mut items);
                }
                self.query.query_nl2sql.picker.set_files(items);
                let query = self.query.query_nl2sql.input.picker_query().unwrap_or_default();
                let rows = self.query.query_nl2sql.picker.rows(&query, true);
                self.query.query_nl2sql.picker.clamp_active(rows.len());
                self.query.query_nl2sql.picker_files_loaded = true;
                changed = true;
            }
            PickerView::Files => {}
        }
        changed
    }

    fn select_query_nl2sql_context(&mut self, item: ContextItem) {
        self.query.query_nl2sql.input.apply_pick(item);
    }

    fn forward_query_nl2sql_picker_key(&mut self, event: &KeyEvent) -> bool {
        let Some(query) = self.query.query_nl2sql.input.picker_query() else {
            return false;
        };
        let show_tables = self.query_database_target().is_some();
        let rows = self.query.query_nl2sql.picker.rows(&query, show_tables);
        match self.query.query_nl2sql.picker.handle_key(event, &rows) {
            PickerKeyOutcome::Ignored => false,
            PickerKeyOutcome::Consumed => true,
            PickerKeyOutcome::Selected(item) => {
                self.query.query_nl2sql.input.apply_pick(item);
                true
            }
            PickerKeyOutcome::Close => {
                self.query.query_nl2sql.input.close_picker();
                true
            }
        }
    }
}

#[cfg(test)]
mod picker_tests {
    use super::*;

    fn file(id: &str, name: &str) -> ContextItem {
        ContextItem {
            kind: ContextKind::File,
            id: id.to_owned(),
            name: name.to_owned(),
        }
    }

    fn open_picker(state: &mut AppState) {
        state.query.query_nl2sql.input.set_text("@");
        state.query.query_nl2sql.input.set_caret(1);
        assert_eq!(state.query.query_nl2sql.input.sync_picker(), Some(String::new()));
    }

    #[test]
    fn context_tables_are_scoped_to_the_target_database_and_include_views() {
        let catalog = datazen_ui_api::Catalog {
            databases: vec![
                datazen_ui_api::DatabaseNode {
                    name: "main".into(),
                    schemas: vec![
                        datazen_ui_api::SchemaNode {
                            name: "main".into(),
                            tables: vec!["events".into()],
                            views: vec!["recent_events".into()],
                        },
                        datazen_ui_api::SchemaNode {
                            name: "audit".into(),
                            tables: vec!["changes".into()],
                            views: Vec::new(),
                        },
                    ],
                },
                datazen_ui_api::DatabaseNode {
                    name: "other".into(),
                    schemas: vec![datazen_ui_api::SchemaNode {
                        name: String::new(),
                        tables: vec!["unrelated".into()],
                        views: Vec::new(),
                    }],
                },
            ],
        };
        let target = datazen_ui_api::NativeQueryDatabase {
            connection_id: "fixture".into(),
            database: "main".into(),
        };

        assert_eq!(
            context_tables(Some(&catalog), Some(&target)),
            vec![
                ContextItem {
                    kind: ContextKind::Table,
                    id: "main.events".into(),
                    name: "main.events".into(),
                },
                ContextItem {
                    kind: ContextKind::Table,
                    id: "main.recent_events".into(),
                    name: "main.recent_events".into(),
                },
                ContextItem {
                    kind: ContextKind::Table,
                    id: "audit.changes".into(),
                    name: "audit.changes".into(),
                },
            ]
        );
        assert!(context_tables(Some(&catalog), None).is_empty());
        assert!(context_tables(
            Some(&catalog),
            Some(&datazen_ui_api::NativeQueryDatabase {
                connection_id: "fixture".into(),
                database: "missing".into(),
            })
        )
        .is_empty());
    }

    #[test]
    fn input_keyboard_enters_files_selects_and_applies_a_context_item() {
        let mut state = AppState::default();
        open_picker(&mut state);

        assert!(state.forward_query_nl2sql_picker_key(&KeyEvent::from(rune::Key::Enter)));
        assert_eq!(state.query.query_nl2sql.picker.view(), PickerView::Files);
        state.query.query_nl2sql.picker.set_files(vec![
            file("requirements.md", "requirements.md"),
            file("notes.md", "notes.md"),
        ]);
        state.query.query_nl2sql.picker_files_loaded = true;

        assert!(state.forward_query_nl2sql_picker_key(&KeyEvent::from(rune::Key::Down)));
        assert!(state.forward_query_nl2sql_picker_key(&KeyEvent::from(rune::Key::Enter)));
        assert_eq!(
            state.query.query_nl2sql.input.items(),
            &[file("notes.md", "notes.md")]
        );
        assert_eq!(state.query.query_nl2sql.input.text(), "");
        assert!(!state.query.query_nl2sql.input.picker_open());
        assert_eq!(
            crate::components::ai::nl2_sql_panel::split_context_items(
                state.query.query_nl2sql.input.items()
            )
            .0,
            vec!["notes.md"]
        );
    }

    #[test]
    fn escape_returns_to_root_then_closes_the_picker() {
        let mut state = AppState::default();
        open_picker(&mut state);
        state.query.query_nl2sql.picker.set_view(PickerView::Files);

        assert!(state.forward_query_nl2sql_picker_key(&KeyEvent::from(rune::Key::Escape)));
        assert_eq!(state.query.query_nl2sql.picker.view(), PickerView::Root);
        assert!(state.query.query_nl2sql.input.picker_open());
        assert!(state.forward_query_nl2sql_picker_key(&KeyEvent::from(rune::Key::Escape)));
        assert!(!state.query.query_nl2sql.input.picker_open());
    }
}

#[cfg(test)]
mod profile_tests;
