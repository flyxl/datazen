//! Loaded and read-only table metadata panels.
mod connected_columns;
mod panel;

use crate::ui::layout;
use crate::{
    i18n::t,
    state_def::{AppState, StructureState},
    types::{Section, TableView},
    ui::typography,
};
use connected_columns::{column_drafts_section, connected_column_rows};
pub(crate) use connected_columns::{
    column_review_active, mount_column_review, poll_column_submission, ColumnSubmission,
};
use panel::{
    Field,
    Width::{Fixed, Flex},
};
use rune::{row, tok, El};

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
    layout::full_row(key.to_owned())
        .h(28.0)
        .px(8.0)
        .center_y()
        .child(typography::secondary_label(theme, sentence.to_owned()))
}

/// The column list: name, type, nullability, primary key and default — one row per column, plus the
/// drafts section. The official list is read-only; drafts are separate.
pub fn columns_view(state: &AppState, title: &str, theme: tok::Theme, dark: bool) -> El {
    // E1: the cache is the only read — the job's columns segment renders.
    let structure = state
        .structures
        .get(title)
        .and_then(|entry| entry.data.as_ref());
    let (mut list, summary) =
        match structure.filter(|_| panel::owns_table(state, title, TableView::Columns)) {
            Some(owned) => {
                let (list, summary) = connected_column_rows(state, title, owned, theme, dark);
                (list, Some(summary))
            }
            None => (
                read_only_column_rows(structure.map_or(&[], |data| data.columns.as_slice()), theme),
                None,
            ),
        };
    if let Some(sentence) = structure_notice(state, title) {
        list = list.child(notice_row("columns-structure-notice", &sentence, theme));
    }
    list = list.children(
        (state.grid.read_only_reason().is_none())
            .then(|| column_drafts_section(state, title, theme, dark)),
    );
    if let Some(summary) = summary {
        layout::pane("connected-columns-pane")
            .child(super::structure_view::table_header(title, dark))
            .child(layout::scroll_pane("connected-columns-scroll").child(list))
            .child(summary)
    } else {
        list
    }
}

fn read_only_column_rows(columns: &[datazen_ui_api::ColumnSpec], theme: tok::Theme) -> El {
    panel::read_only(
        theme,
        "columns",
        "column",
        [
            (t("structView.fieldName"), 240.0),
            (t("structView.type"), 140.0),
            (t("structView.nullable"), 100.0),
        ],
        columns.iter().map(|column| {
            [
                column.name.clone(),
                column.sql_type.clone(),
                yes_no(column.nullable).into(),
            ]
        }),
    )
}

fn yes_no(value: bool) -> &'static str {
    if value {
        "yes"
    } else {
        "no"
    }
}

pub(super) fn bound_structure_result(
    state: &AppState,
) -> Option<&Result<datazen_ui_api::TableStructure, String>> {
    state
        .bound_structure
        .as_ref()
        .and_then(|(_, owner, result)| {
            (state.selected_bound_table() == Some(owner))
                .then_some(result.as_ref())
                .flatten()
        })
}

fn table_structure<'a>(
    state: &'a AppState,
    title: &str,
) -> Option<&'a datazen_ui_api::TableStructure> {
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

/// The content pane owns the maximum, not a fixed-size detached dialog.
fn connected_index_scroll_height() -> f32 {
    let pane = rune::memo::layout_size("content-view-panes");
    let tabs = rune::memo::layout_size("table-view-switcher");
    match (pane, tabs) {
        (Some([_, pane_height]), Some([_, tabs_height])) => {
            (pane_height - tabs_height - 40.0 - 34.0).max(0.0)
        }
        _ => 180.0,
    }
}

fn connected_index_rows(
    state: &AppState,
    title: &str,
    indexes: &[datazen_ui_api::IndexSpec],
    theme: tok::Theme,
) -> El {
    use super::{indexes_view::IndexesAction, native_indexes};
    let owner = native_indexes::owner(state, title);
    let can_drop = owner.is_some() && state.desktop.read_native_safe_mode() == Ok(false);
    let count = t("common.indexCount").replace("{count}", &indexes.len().to_string());
    let view = layout::flexible_column("indexes-list")
        .fill(theme.card)
        .child(
            panel::summary("connected-index-summary", title, count, theme)
                .child(row().grow(1.0))
                .children(owner.as_ref().map(|owner| {
                    native_indexes::edit_structure_control(owner, "idx-edit-in-structure", theme.text)
                }))
                .children(owner.as_ref().map(|owner| {
                    native_indexes::control(
                        owner,
                        "idx-new-index".into(),
                        t("common.newIndex"),
                        theme.text,
                        IndexesAction::OpenCreate,
                    )
                })),
        );
    if indexes.is_empty() {
        let Some(owner) = owner.as_ref() else {
            return view.child(panel::empty("indexes-empty", t("indexes.noIndexes"), theme));
        };
        return view.child(
            layout::full_column("indexes-empty")
                .min_h(88.0)
                .px(12.0)
                .py(12.0)
                .center()
                .gap(8.0)
                .child(typography::secondary_label(theme, t("indexes.noIndexes")).wrap())
                .child(native_indexes::edit_structure_control(
                    owner,
                    "idx-edit-in-structure-empty",
                    theme.text,
                ))
                .child(native_indexes::control(
                    owner,
                    "idx-create-first".into(),
                    t("indexes.createFirst"),
                    theme.text,
                    IndexesAction::OpenCreate,
                )),
        );
    }
    let fields = [
        Field("name", t("indexes.colName"), Flex(1.3)),
        Field("columns", t("indexes.colColumns"), Flex(2.0)),
        Field("type", t("indexes.colType"), Fixed(74.0)),
        Field("unique", t("indexes.colUnique"), Fixed(72.0)),
        Field("primary", t("indexes.colPrimary"), Fixed(76.0)),
    ];
    let mut header = panel::header("indexes-header", "index", &fields, theme);
    if can_drop {
        header = header.child(
            Field("actions", t("indexes.colActions"), Fixed(68.0)).heading("index", theme),
        );
    }
    let mut rows = layout::flexible_column("connected-indexes-rows");
    for (index, item) in indexes.iter().enumerate() {
        let mut line = panel::line(format!("index-row-{index}"), theme);
        for (field, label) in fields.into_iter().zip([
            item.name.clone(),
            item.columns.join(", "),
            item.index_type.clone().unwrap_or_else(|| "—".into()),
            if item.unique {
                "YES".into()
            } else {
                "NO".into()
            },
            match item.primary {
                Some(true) => "YES",
                Some(false) => "NO",
                None => "—",
            }
            .into(),
        ]) {
            line = line.child(field.value("index", index, label, theme));
        }
        if let Some(owner) = owner.as_ref().filter(|_| can_drop) {
            let action = (item.primary == Some(false)).then(|| {
                native_indexes::control(
                    owner,
                    format!("idx-delete-index-{}", item.name),
                    t("common.delete"),
                    theme.text,
                    IndexesAction::RequestDelete(item.name.clone()),
                )
            });
            line = line.child(row().w(68.0).min_w(68.0).center_y().children(action));
        }
        rows = rows.child(line);
    }
    view.child(header).child(
        layout::full_column("connected-indexes-scroll")
            .max_h(connected_index_scroll_height())
            .scroll(rune::ScrollSpec::default())
            .child(rows),
    )
}

/// The index list: name, ordered columns, type, uniqueness and primary status.
pub fn indexes_view(state: &AppState, title: &str, theme: tok::Theme, dark: bool) -> El {
    if let (Some(tab), Some(session)) = (
        state.tabs.selected(),
        state.navigator_value_search_session_generation,
    ) {
        let loading = if state.selected_bound_table().is_some() {
            bound_structure_result(state).is_none()
        } else {
            state
                .structures
                .get(title)
                .is_some_and(|entry| entry.loading)
        };
        let tab_id = tab.id;
        let table = title.to_owned();
        let retry = std::rc::Rc::new(move |current: &mut AppState| {
            if current.active == Section::Workspace
                && current.table_view == TableView::Indexes
                && current.navigator_value_search_session_generation == Some(session)
                && current
                    .tabs
                    .selected()
                    .is_some_and(|tab| tab.id == tab_id && tab.title == table)
            {
                super::native_indexes::retry(current, &table);
            }
        });
        let notice = structure_notice(state, title);
        if let Some(status) = super::indexes_view::load_status(
            loading,
            super::native_indexes::failure(state, title).or(notice.as_deref()),
            retry,
            dark,
        ) {
            return status;
        }
    }
    if panel::owns_table(state, title, TableView::Indexes)
        && structure_notice(state, title).is_none()
    {
        if let Some(structure) = table_structure(state, title) {
            return connected_index_rows(state, title, &structure.indexes, theme);
        }
    }
    // Preserve legacy, bound, loading, and error presentation.
    let indexes = table_structure(state, title)
        .map(|data| data.indexes.as_slice())
        .unwrap_or_default();
    let mut list = panel::read_only(
        theme,
        "indexes",
        "index",
        [
            (t("indexes.colName"), 260.0),
            (t("indexes.columns"), 320.0),
            (t("indexes.colUnique"), 100.0),
        ],
        indexes.iter().map(|spec| {
            [
                spec.name.clone(),
                spec.columns.join(", "),
                yes_no(spec.unique).into(),
            ]
        }),
    );
    if let Some(sentence) = structure_notice(state, title) {
        list = list.child(notice_row("indexes-structure-notice", &sentence, theme));
    }
    list
}
fn connected_foreign_key_rows(
    title: &str,
    keys: &[datazen_ui_api::ForeignKeySpec],
    actions: Option<&[datazen_ui_api::NativeForeignKeyActions]>,
    theme: tok::Theme,
) -> El {
    let mut view = layout::flexible_column("fks-list").fill(theme.card);

    if keys.is_empty() {
        return view.child(panel::empty("fks-empty", t("fk.noForeignKeys"), theme));
    }
    let has_update = actions.is_some_and(|rows| rows.iter().any(|row| row.on_update.is_some()));
    let has_delete = actions.is_some_and(|rows| rows.iter().any(|row| row.on_delete.is_some()));
    let mut fields = vec![
        Field("name", t("fk.constraintName"), Flex(1.0)),
        Field("source", t("fk.localColumn"), Flex(1.3)),
        Field("target-table", t("fk.refTable"), Flex(1.2)),
        Field("target-columns", t("fk.refColumn"), Flex(1.3)),
    ];
    if has_update {
        fields.push(Field("on-update", "ON UPDATE", Flex(1.0)));
    }
    if has_delete {
        fields.push(Field("on-delete", "ON DELETE", Flex(1.0)));
    }
    let count = t("common.foreignKeyCount").replace("{count}", &keys.len().to_string());
    view = view
        .child(panel::summary("connected-fk-summary", title, count, theme))
        .child(panel::header("fks-header", "fk", &fields, theme));
    for (index, key) in keys.iter().enumerate() {
        // Preserve the delivered order. An unknown reference is not evidence
        // for any implicit parent key, nor for a fabricated target schema.
        let target_columns = if key.target_columns.is_empty() {
            "—".to_owned()
        } else {
            key.target_columns
                .iter()
                .map(|name| {
                    if name.is_empty() {
                        "—"
                    } else {
                        name.as_str()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        };

        let action = actions.and_then(|rows| rows.get(index));
        let values = [
            key.name.clone(),
            key.columns.join(", "),
            key.target_table.clone(),
            target_columns,
        ]
        .into_iter()
        .chain(has_update.then(|| {
            action
                .and_then(|a| a.on_update.as_deref())
                .unwrap_or("—")
                .to_owned()
        }))
        .chain(has_delete.then(|| {
            action
                .and_then(|a| a.on_delete.as_deref())
                .unwrap_or("—")
                .to_owned()
        }));
        view = view.child(
            panel::line(format!("fk-row-{index}"), theme).children(
                fields
                    .iter()
                    .zip(values)
                    .map(|(f, v)| f.value("fk", index, v, theme)),
            ),
        );
    }
    view
}
pub fn foreign_keys_view(state: &AppState, title: &str, theme: tok::Theme) -> El {
    if panel::owns_table(state, title, TableView::ForeignKeys)
        && structure_notice(state, title).is_none()
    {
        if let Some(structure) = table_structure(state, title) {
            return connected_foreign_key_rows(
                title,
                &structure.foreign_keys,
                state.connected_fk_actions_for(title),
                theme,
            );
        }
    }
    // Legacy and loading/error routes retain their original presentation.
    let keys = table_structure(state, title)
        .map(|data| data.foreign_keys.as_slice())
        .unwrap_or_default();
    let mut list = panel::read_only(
        theme,
        "fks",
        "fk",
        [
            ("Name", 260.0),
            (t("indexes.columns"), 240.0),
            ("References", 320.0),
        ],
        keys.iter().map(|key| {
            [
                key.name.clone(),
                key.columns.join(", "),
                format!("{} ({})", key.target_table, key.target_columns.join(", ")),
            ]
        }),
    );
    if let Some(sentence) = structure_notice(state, title) {
        list = list.child(notice_row("fks-structure-notice", &sentence, theme));
    }
    list
}
