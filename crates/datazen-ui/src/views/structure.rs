//! View functions for the DataZen Rune UI.
#![allow(unused_imports)]

use super::*;
use crate::i18n::t;

use crate::constants::*;
use crate::icons::{self, section_icon};
use crate::state_def::{AppState, StructureState, WidgetBarsState};
use crate::types::{Section, TableView, Tool};
use crate::ui::field::TextField;
use crate::{splitter, sql_editor};
use datazen_ui_api::{
    ColumnDraft, ConnectionProfile, DashboardWidget, MemoryWorkspace, ProgressSnapshot, QueryApi,
    Setting, SettingsApi, TabKind, Workflow, WorkflowStepResult, WorkspaceApi,
};
use rune::tok::{self, type_};
use rune::{col, row, text, Color, Cx, El};

use crate::ui::palette;
use rune::{FileDialogOptions, TextEdit, Tx};

pub fn er_view(
    state: &AppState,
    database: &str,
    schema: &str,
    theme: tok::Theme,
    dark: bool,
) -> El {
    let catalog = state.catalog();
    let tables: Vec<String> = catalog
        .databases
        .iter()
        .find(|db| db.name == database)
        .and_then(|db| db.schemas.iter().find(|node| node.name == schema))
        .map(|node| node.tables.clone())
        .unwrap_or_default();
    let filter = state.er_search.text.trim().to_lowercase();
    let mut shown = 0;
    let mut declared = 0;
    let mut loading = false;
    let mut unavailable = false;
    let mut world = col()
        .key("er-diagram-world")
        .origin(0.0, 0.0)
        .scale(state.er_zoom)
        .w_full()
        .h_full();
    for (index, table) in tables.iter().enumerate() {
        // E1: the ER boxes read the structure cache only — the open asked
        // for every table of the schema, and a box whose read has not
        // landed says so instead of drawing a phantom empty table.
        let entry = state.structures.get(table);
        let data = entry.and_then(|entry| entry.data.as_ref());
        if let Some(data) = data {
            // One catalog constraint is one relation, even for several columns.
            declared += data.foreign_keys.len();
        } else if entry.is_some_and(|entry| entry.error.is_some()) {
            unavailable = true;
        } else {
            loading = true;
        }
        let columns = data.map(|data| data.columns.as_slice());
        if !filter.is_empty() && !table.to_lowercase().contains(&filter) {
            continue;
        }
        shown += 1;
        let default = ((index % 3) as f32 * 230.0, (index / 3) as f32 * 180.0);
        let (x, y) = state.er_positions.get(table).copied().unwrap_or(default);
        let selected = state.er_selected.as_deref() == Some(table.as_str());
        let node = er_box(table, columns, x, y, theme, dark, selected);
        world = world.child(super::er::open_table::bind(state, database, schema, table, node));
    }
    if shown == 0 && !filter.is_empty() {
        world = world.child(text(t("select.noMatches")).key("er-search-no-matches")
            .font(type_::LABEL).color(theme.text_secondary));
    }
    let canvas = col()
        .key("er-canvas")
        .w_full()
        .h(420.0)
        .radius(8.0)
        .fill(theme.control_off)
        .clip_soft(0.0)
        .child(world);
    let relationship_count = if unavailable {
        t("erDiagram.relationCountUnavailable").to_owned()
    } else if loading {
        t("erDiagram.loading").to_owned()
    } else {
        t("erDiagram.declaredRelationCount").replace("{count}", &declared.to_string())
    };
    let stats = row()
        .key("er-diagram-stats")
        .w_full()
        .gap(10.0)
        .child(text(t("erDiagram.tableCount").replace("{count}", &tables.len().to_string()))
            .key("er-table-count").font(type_::LABEL).color(theme.text_secondary))
        .child(text(relationship_count).key("er-relationship-count")
            .font(type_::LABEL).color(theme.text_secondary));
    col()
        .key("er-page")
        .w_full()
        .gap(8.0)
        .child(
            row()
                .key("er-toolbar")
                .w_full()
                .h(28.0)
                .gap(8.0)
                .center_y()
                .child(
                    text(format!("ER · {database}/{schema}"))
                        .font(type_::LABEL)
                        .color(theme.text_secondary),
                )
                .child(TextField::new("er-diagram-search", &state.er_search)
                    .label(t("erDiagram.searchTables"))
                    .placeholder(t("erDiagram.searchTables"))
                    .width(190.0)
                    .on_edit(|state: &mut AppState| &mut state.er_search)
                    .build(dark))
                .child(er_zoom_button(true, theme))
                .child(er_zoom_button(false, theme))
                .child(
                    row()
                        .key("er-diagram-relayout")
                        .h(24.0)
                        .px(8.0)
                        .center_y()
                        .radius(6.0)
                        .fill(theme.control_off)
                        .role("button")
                        .focusable(true)
                        .label(t("erDiagram.relayout"))
                        .child(text(t("erDiagram.relayout")).font(type_::LABEL).color(theme.text))
                        .on_press(|state: &mut AppState| {
                            state.er_drag = None;
                            state.er_positions.clear();
                        }),
                )
                .child(
                    row()
                        .key("er-close")
                        .h(24.0)
                        .px(8.0)
                        .center_y()
                        .radius(6.0)
                        .fill(theme.control_off)
                        .child(text(t("common.close")).font(type_::LABEL).color(theme.text))
                        .on_press(|state: &mut AppState| state.close_er()),
                ),
        )
        .child(stats)
        .child(canvas)
}

fn er_zoom_button(zoom_in: bool, theme: tok::Theme) -> El {
    let (key, label) = if zoom_in {
        ("er-diagram-zoom-in", t("erDiagram.zoomIn"))
    } else {
        ("er-diagram-zoom-out", t("erDiagram.zoomOut"))
    };
    row()
        .key(key)
        .h(24.0)
        .px(8.0)
        .center_y()
        .radius(6.0)
        .fill(theme.control_off)
        .role("button")
        .focusable(true)
        .label(label)
        .child(text(label).font(type_::LABEL).color(theme.text))
        .on_press(move |state: &mut AppState| {
            state.er_zoom = super::er::er_diagram_view::step_zoom(state.er_zoom, zoom_in);
        })
}

/// One table box. Collapsed boxes show the column count instead of every
/// column; a box whose structure read has not landed says so (E1).
pub fn er_box(
    table: &str,
    columns: Option<&[datazen_ui_api::ColumnSpec]>,
    x: f32,
    y: f32,
    theme: tok::Theme,
    dark: bool,
    selected: bool,
) -> El {
    let collapsed = columns.is_some_and(|columns| columns.len() > 12);
    let table = table.to_owned();
    let drag_table = table.clone();
    let select_table = table.clone();
    let box_fill = palette::er_box_fill(dark);
    let mut class_box = col()
        .key(format!("er-box-{table}"))
        .absolute(x, y)
        .w(200.0)
        .radius(8.0)
        .fill(box_fill)
        .border(1.0, if selected { crate::ui::theme::accent(dark) } else { Color::TRANSPARENT })
        .role("button")
        .label(table.clone())
        .checked(selected)
        .focusable(true)
        .on_press(move |state: &mut AppState| state.er_selected = Some(select_table.clone()))
        .px(8.0)
        .py(6.0)
        .gap(2.0)
        .child(
            text(table.to_owned())
                .key(format!("er-title-{table}"))
                .font(type_::TITLE)
                .color(theme.text),
        )
        .on_drag(
            move |state: &mut AppState, drag: &mut rune::Drag, _: &mut Tx| match drag.phase {
                rune::Phase::Down => {
                    state.er_drag = Some((drag_table.clone(), (x, y)));
                }
                rune::Phase::Move => {
                    if let Some((dragged, (start_x, start_y))) = &state.er_drag {
                        if *dragged == drag_table {
                            state.er_positions.insert(
                                drag_table.clone(),
                                ((start_x + drag.dx / state.er_zoom).max(0.0),
                                 (start_y + drag.dy / state.er_zoom).max(0.0)),
                            );
                        }
                    }
                }
                rune::Phase::Up => {
                    state.er_drag = None;
                }
            },
        );
    if collapsed {
        class_box = class_box.child(
            text(format!(
                "{} columns",
                columns.map_or(0, |columns| columns.len())
            ))
            .key(format!("er-collapsed-{table}"))
            .font(type_::LABEL)
            .color(theme.text_secondary),
        );
    } else if let Some(columns) = columns {
        for (index, column) in columns.iter().enumerate() {
            class_box = class_box.child(
                text(column.name.clone())
                    .key(format!("er-col-{table}-{index}"))
                    .font(type_::LABEL)
                    .color(theme.text_secondary),
            );
        }
    } else {
        class_box = class_box.child(
            text("structure not loaded")
                .key(format!("er-pending-{table}"))
                .font(type_::LABEL)
                .color(theme.text_secondary),
        );
    }
    class_box
}

/// A table tab shows the view switcher above either the data grid or the DDL.
pub fn structure_notice(state: &AppState, table: &str) -> Option<String> {
    if state.selected_bound_table().is_some() {
        return match bound_structure_result(state) {
            Some(Ok(_)) => None,
            Some(Err(error)) => Some(error.clone()),
            None => Some(t("common.loading").to_owned()),
        };
    }
    match state.structures.get(table) {
        None => {
            Some("the table's structure is not loaded — switch the view or reopen the table".into())
        }
        Some(StructureState { loading: true, .. }) => Some("reading the table's structure…".into()),
        Some(StructureState {
            error: Some(error), ..
        }) => Some(error.clone()),
        Some(StructureState { data: Some(_), .. }) => None,
        Some(StructureState { data: None, .. }) => {
            Some("the table's structure is not loaded — switch the view or reopen the table".into())
        }
    }
}

/// One thin notice row for a structure view (E1): the loading, error or
/// not-loaded sentence in the list's own skin.
pub fn notice_row(key: &str, sentence: &str, theme: tok::Theme) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .h(28.0)
        .px(8.0)
        .center_y()
        .child(
            text(sentence.to_owned())
                .font(type_::LABEL)
                .color(theme.text_secondary),
        )
}

/// The column list: name, type, nullability — one row per column, plus the
/// drafts section. The official list is read-only; drafts are separate.
pub fn columns_view(state: &AppState, title: &str, theme: tok::Theme, dark: bool) -> El {
    // E1: the cache is the only read — the job's columns segment renders.
    let columns = state
        .structures
        .get(title)
        .and_then(|entry| entry.data.as_ref())
        .map(|data| data.columns.clone())
        .unwrap_or_default();
    let mut list = read_only_column_rows(&columns, theme);
    if let Some(sentence) = structure_notice(state, title) {
        list = list.child(notice_row("columns-structure-notice", &sentence, theme));
    }
    list.children((state.grid.read_only_reason().is_none())
        .then(|| column_drafts_section(state, title, theme, dark)))
}

fn read_only_column_rows(columns: &[datazen_ui_api::ColumnSpec], theme: tok::Theme) -> El {
    let header = |label: &str, width: f32| {
        row()
            .w(width)
            .h(24.0)
            .px(8.0)
            .center_y()
            .child(text(label).font(type_::LABEL).color(theme.text_secondary))
    };
    let mut list = col()
        .key("columns-list")
        .w_full()
        .radius(8.0)
        .fill(theme.control_off)
        .child(
            row()
                .key("columns-header")
                .w_full()
                .h(24.0)
                .child(header(t("structView.fieldName"), 240.0))
                .child(header(t("structView.type"), 140.0))
                .child(header(t("structView.nullable"), 100.0)),
        );
    for (index, column) in columns.iter().enumerate() {
        let cell = |value: &str, width: f32| {
            row()
                .w(width)
                .h(24.0)
                .px(8.0)
                .center_y()
                .child(text(value.to_owned()).font(type_::LABEL).color(theme.text))
        };
        list = list.child(
            row()
                .key(format!("column-row-{index}"))
                .w_full()
                .h(24.0)
                .child(cell(&column.name, 240.0))
                .child(cell(&column.sql_type, 140.0))
                .child(cell(if column.nullable { "yes" } else { "no" }, 100.0)),
        );
    }
    list
}

fn bound_structure_result(state: &AppState) -> Option<&Result<datazen_ui_api::TableStructure, String>> {
    state.bound_structure.as_ref().and_then(|(_, owner, result)|
        (state.selected_bound_table() == Some(owner)).then_some(result.as_ref()).flatten()
    )
}

fn table_structure<'a>(state: &'a AppState, title: &str) -> Option<&'a datazen_ui_api::TableStructure> {
    if state.selected_bound_table().is_some() {
        return bound_structure_result(state)?.as_ref().ok();
    }
    state.structures.get(title)?.data.as_ref()
}

/// Only the exact published structure result, never the bare-title cache.
pub(crate) fn bound_columns_view(state: &AppState, theme: tok::Theme) -> El {
    match bound_structure_result(state) {
        Some(Ok(structure)) => read_only_column_rows(&structure.columns, theme),
        Some(Err(error)) => notice_row("bound-structure-error", error, theme),
        None => notice_row("bound-structure-loading", t("common.loading"), theme),
    }
}

/// The drafts area under the column list: inputs, the queued drafts, separate
/// from the official columns.
pub fn column_drafts_section(state: &AppState, title: &str, theme: tok::Theme, dark: bool) -> El {
    let drafts = state.column_drafts.get(title).cloned().unwrap_or_default();
    let mut section = col().key("column-drafts").w_full().gap(6.0).child(
        row()
            .key("draft-inputs")
            .w_full()
            .h(28.0)
            .gap(8.0)
            .center_y()
            .child(
                TextField::new("draft-name-input", &state.draft_name)
                    .height(24.0)
                    .width(140.0)
                    .on_edit(|state: &mut AppState| &mut state.draft_name)
                    .build(dark),
            )
            .child(
                TextField::new("draft-type-input", &state.draft_type)
                    .height(24.0)
                    .width(110.0)
                    .on_edit(|state: &mut AppState| &mut state.draft_type)
                    .build(dark),
            )
            .child(
                row()
                    .key("draft-add")
                    .h(24.0)
                    .px(8.0)
                    .center_y()
                    .radius(6.0)
                    .fill(theme.control_off)
                    .child(text("+ Column").font(type_::LABEL).color(theme.text))
                    .on_press(|state: &mut AppState| state.add_column_draft()),
            )
            .child(
                row()
                    .key("draft-retype")
                    .h(24.0)
                    .px(8.0)
                    .center_y()
                    .radius(6.0)
                    .fill(theme.control_off)
                    .child(text("Retype").font(type_::LABEL).color(theme.text))
                    .on_press(|state: &mut AppState| state.add_retype_draft()),
            ),
    );
    for (index, draft) in drafts.iter().enumerate() {
        let label = match draft {
            ColumnDraft::AddColumn { name, sql_type } => format!("add {name} {sql_type}"),
            ColumnDraft::ChangeType { column, sql_type } => format!("retype {column} → {sql_type}"),
        };
        section = section.child(
            row()
                .key(format!("draft-row-{index}"))
                .w_full()
                .h(24.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .fill(theme.control_off)
                .child(text(label).font(type_::LABEL).color(theme.text_secondary)),
        );
    }
    if !drafts.is_empty() {
        section = section.child(
            row()
                .key("draft-apply")
                .h(24.0)
                .px(8.0)
                .center_y()
                .radius(6.0)
                .fill(theme.control_off)
                .child(text(t("filter.apply")).font(type_::LABEL).color(theme.text))
                .on_press(|state: &mut AppState| state.apply_column_drafts()),
        );
    }
    if !drafts.is_empty() {
        let preview = drafts
            .iter()
            .map(|draft| draft.sql(title))
            .collect::<Vec<_>>()
            .join("\n");
        let mut sql_block = col()
            .key("draft-sql")
            .w_full()
            .px(12.0)
            .py(8.0)
            .radius(8.0)
            .fill(theme.control_off);
        for line in preview.lines() {
            sql_block = sql_block.child(
                text(line.to_owned())
                    .font(crate::sql_editor::editor_font())
                    .color(theme.text),
            );
        }
        section = section.child(sql_block);
    }
    section
}

/// The index list: name, columns in index order, uniqueness.
pub fn indexes_view(state: &AppState, title: &str, theme: tok::Theme) -> El {
    // E1: the cache is the only read — the job's indexes segment renders.
    let indexes = table_structure(state, title)
        .map(|data| data.indexes.as_slice())
        .unwrap_or_default();
    let header = |label: &str, width: f32| {
        row()
            .w(width)
            .h(24.0)
            .px(8.0)
            .center_y()
            .child(text(label).font(type_::LABEL).color(theme.text_secondary))
    };
    let mut list = col()
        .key("indexes-list")
        .w_full()
        .radius(8.0)
        .fill(theme.control_off)
        .child(
            row()
                .key("indexes-header")
                .w_full()
                .h(24.0)
                .child(header(t("indexes.colName"), 260.0))
                .child(header(t("indexes.columns"), 320.0))
                .child(header(t("indexes.colUnique"), 100.0)),
        );
    for (index, spec) in indexes.iter().enumerate() {
        let cell = |value: &str, width: f32| {
            row()
                .w(width)
                .h(24.0)
                .px(8.0)
                .center_y()
                .child(text(value.to_owned()).font(type_::LABEL).color(theme.text))
        };
        list = list.child(
            row()
                .key(format!("index-row-{index}"))
                .w_full()
                .h(24.0)
                .child(cell(&spec.name, 260.0))
                .child(cell(&spec.columns.join(", "), 320.0))
                .child(cell(if spec.unique { "yes" } else { "no" }, 100.0)),
        );
    }
    if let Some(sentence) = structure_notice(state, title) {
        list = list.child(notice_row("indexes-structure-notice", &sentence, theme));
    }
    list
}
pub fn foreign_keys_view(state: &AppState, title: &str, theme: tok::Theme) -> El {
    // E1: the cache is the only read — the job's foreign-key segment
    // renders.
    let keys = table_structure(state, title)
        .map(|data| data.foreign_keys.as_slice())
        .unwrap_or_default();
    let header = |label: &str, width: f32| {
        row()
            .w(width)
            .h(24.0)
            .px(8.0)
            .center_y()
            .child(text(label).font(type_::LABEL).color(theme.text_secondary))
    };
    let mut list = col()
        .key("fks-list")
        .w_full()
        .radius(8.0)
        .fill(theme.control_off)
        .child(
            row()
                .key("fks-header")
                .w_full()
                .h(24.0)
                .child(header("Name", 260.0))
                .child(header(t("indexes.columns"), 240.0))
                .child(header("References", 320.0)),
        );
    for (index, key) in keys.iter().enumerate() {
        let cell = |value: &str, width: f32| {
            row()
                .w(width)
                .h(24.0)
                .px(8.0)
                .center_y()
                .child(text(value.to_owned()).font(type_::LABEL).color(theme.text))
        };
        let references = format!("{} ({})", key.target_table, key.target_columns.join(", "));
        list = list.child(
            row()
                .key(format!("fk-row-{index}"))
                .w_full()
                .h(24.0)
                .child(cell(&key.name, 260.0))
                .child(cell(&key.columns.join(", "), 240.0))
                .child(cell(&references, 320.0)),
        );
    }
    if let Some(sentence) = structure_notice(state, title) {
        list = list.child(notice_row("fks-structure-notice", &sentence, theme));
    }
    list
}

/// The DDL page: the port's string, verbatim, one line per row. An empty string
/// is its own empty state.
pub fn ddl_view(state: &AppState, title: &str, theme: tok::Theme) -> El {
    // E1: the cache is the only read — the job's DDL segment renders; a
    // read that has not landed says so instead of an empty page.
    if let Some(sentence) = structure_notice(state, title) {
        return col()
            .key("table-ddl-notice")
            .w_full()
            .h(160.0)
            .px(12.0)
            .py(8.0)
            .radius(8.0)
            .fill(theme.control_off)
            .child(
                text(sentence)
                    .font(type_::LABEL)
                    .color(theme.text_secondary),
            );
    }
    let ddl = table_structure(state, title)
        .map(|data| data.ddl.clone())
        .filter(|ddl| !ddl.is_empty());
    match ddl {
        Some(ddl) => {
            // The stock route previously rendered only the code. Use the same
            // real, wake-backed clipboard control as the rest of the shell;
            // never offer Copy for a missing, loading or failed definition.
            let dark = state.dark_theme();
            let copy_owner = format!("table-ddl:{}", state.tabs.selected().map_or(0, |tab| tab.id));
            let header = row()
                .key("table-ddl-header")
                .w_full()
                .min_w(0.0)
                .px(16.0)
                .py(12.0)
                .center_y()
                .gap(8.0)
                .child(text(title.to_owned()).key("table-ddl-title")
                    .font(rune::TextStyle::new(16.0, 600.0)).color(theme.text).truncate())
                .child(text("· DDL").key("table-ddl-kind")
                    .font(rune::TextStyle::new(14.0, 400.0)).color(theme.text_secondary))
                .child(row().grow(1.0).min_w(0.0))
                .child(home_copy_button(
                    state, "table-ddl-copy", &copy_owner, &ddl, t("common.copy"), dark,
                ));
            let mut code = col()
                .key("table-ddl")
                .w_full()
                .min_w(0.0)
                .px(12.0)
                .py(12.0)
                .fill(crate::ui::theme::colors(dark).surface);
            for line in ddl.lines() {
                code = code.child(
                    text(line.to_owned())
                        .font(crate::sql_editor::editor_font())
                        .color(theme.text)
                        .selectable(true),
                );
            }
            col().key("table-ddl-pane").w_full().min_w(0.0)
                .child(header)
                .child(code)
        }
        None => col()
            .key("table-ddl-empty")
            .w_full()
            .h(160.0)
            .px(12.0)
            .py(8.0)
            .radius(8.0)
            .fill(theme.control_off)
            .child(
                text("No DDL available for this table")
                    .font(type_::TITLE)
                    .color(theme.text),
            )
            .child(
                text("The port returned an empty DDL string")
                    .font(type_::LABEL)
                    .color(theme.text_secondary),
            ),
    }
}
