//! Column metadata and DDL drafts for the connected table structure view.
use datazen_ui_api::{ColumnDraft, NativeStructureTarget, NativeTableRowCount};
use rune::tok::{self, type_};
use rune::{col, row, text, El, TextEdit, Tx};
use std::sync::mpsc::{Receiver, TryRecvError};

use crate::i18n::t;
use crate::icons;
use crate::state_def::AppState;
use crate::ui::{confirm_dialog::ConfirmDialog, dialog::focused_enter, field::TextField};

const APPLY: &str = "draft-apply";
const REVIEW: &str = "column-change-review";
const LARGE_TABLE_ROWS: u64 = 100_000;

#[derive(Default)]
pub(crate) struct ColumnSubmission {
    pending: Option<(NativeStructureTarget, Receiver<Result<(), String>>)>,
    error: Option<(NativeStructureTarget, String)>,
    review: Option<ColumnReview>,
    next_review: u64,
}

struct ColumnReview {
    serial: u64,
    generation: u32,
    tab: u32,
    target: NativeStructureTarget,
    drafts: Vec<ColumnDraft>,
    rewrites: bool,
    large_table_rows: Option<u64>,
    keyboard: bool,
}

impl ColumnReview {
    fn is_current(&self, state: &AppState) -> bool {
        self.generation == state.structure_generation
            && state.tabs.selected().map(|tab| tab.id) == Some(self.tab)
            && target(state, &self.target.table).as_ref() == Some(&self.target)
            && state.column_drafts.get(&self.target.table) == Some(&self.drafts)
    }
}

fn target(state: &AppState, table: &str) -> Option<NativeStructureTarget> {
    if !super::connected_columns_owner(state, table) || state.grid.read_only_reason().is_some() {
        return None;
    }
    let (db, schema) = state
        .desktop_catalog
        .as_ref()?
        .databases
        .iter()
        .find_map(|db| {
            db.schemas
                .iter()
                .find(|schema| schema.tables.iter().any(|name| name == table))
                .map(|schema| (db, schema))
        })?;
    Some(NativeStructureTarget {
        connection: state.desktop_connection.clone()?,
        session: state.navigator_value_search_session_generation?,
        database: db.name.clone(),
        schema: schema.name.clone(),
        table: table.to_owned(),
    })
}

fn submit(state: &mut AppState, table: &str) {
    if state.native_column_submission.pending.is_some() {
        return;
    }
    if state.desktop_connection.is_none() {
        state.apply_column_drafts();
        return;
    }
    let Some(target) = target(state, table) else {
        return;
    };
    let Some(drafts) = state.column_drafts.get(table) else {
        return;
    };
    match state
        .desktop
        .start_native_column_change(target.clone(), drafts.clone())
    {
        Ok(reply) => {
            state.native_column_submission.error = None;
            state.native_column_submission.pending = Some((target, reply));
        }
        Err(error) => state.native_column_submission.error = Some((target, error)),
    }
}

fn request_apply(state: &mut AppState, table: &str, tx: &mut Tx) {
    let Some(drafts) = state.column_drafts.get(table) else {
        return;
    };
    if state.native_column_submission.pending.is_some() || drafts.is_empty() {
        return;
    }
    let rewrites = drafts
        .iter()
        .any(|draft| matches!(draft, ColumnDraft::ChangeType { .. }));
    let large_table_rows = match state.grid.row_count() {
        NativeTableRowCount::Exact(rows) | NativeTableRowCount::Estimated(rows)
            if rows >= LARGE_TABLE_ROWS =>
        {
            Some(rows)
        }
        _ => None,
    };
    if state.desktop_connection.is_none() || (!rewrites && large_table_rows.is_none()) {
        submit(state, table);
        return;
    }
    let (Some(target), Some(tab)) = (target(state, table), state.tabs.selected()) else {
        return;
    };
    let slot = &mut state.native_column_submission;
    let Some(serial) = slot.next_review.checked_add(1) else {
        return;
    };
    slot.next_review = serial;
    slot.review = Some(ColumnReview {
        serial,
        generation: state.structure_generation,
        tab: tab.id,
        target,
        drafts: drafts.clone(),
        rewrites,
        large_table_rows,
        keyboard: tx.by_keys() || tx.focus_visible(),
    });
    tx.focus("column-change-review-close", tx.by_keys());
}

pub(crate) fn column_review_active(state: &AppState) -> bool {
    state
        .native_column_submission
        .review
        .as_ref()
        .is_some_and(|review| review.is_current(state))
}

pub(crate) fn mount_column_review(state: &AppState, dark: bool, layer: &mut Vec<El>) -> bool {
    let Some(review) = state
        .native_column_submission
        .review
        .as_ref()
        .filter(|review| review.is_current(state))
    else {
        return false;
    };
    let target = &review.target;
    let operations = review
        .drafts
        .iter()
        .map(draft_label)
        .collect::<Vec<_>>()
        .join("\n");
    let mut message = vec![format!(
        "{} / {} / {}",
        target.database, target.schema, target.table
    )];
    if review.rewrites {
        message.push(t("structEditor.ddlWarn.risky").replace("{risks}", "rewrite"));
    }
    if let Some(rows) = review.large_table_rows {
        message.push(t("structEditor.ddlWarn.largeTable").replace("{rows}", &rows.to_string()));
    }
    message.push(operations);
    message.push(t("structEditor.ddlWarn.footer").into());
    let message = message.join("\n\n");
    let serial = review.serial;
    ConfirmDialog::new(REVIEW, t("structEditor.ddlWarn.title"), &message)
        .desktop_warning_style()
        .confirm_label(t("structEditor.ddlWarn.confirm"))
        .on_cancel_tx(move |state: &mut AppState, tx| answer_review(state, serial, false, tx))
        .on_confirm_tx(move |state: &mut AppState, tx| answer_review(state, serial, true, tx))
        .build(dark, layer);
    true
}

fn answer_review(state: &mut AppState, serial: u64, confirmed: bool, tx: &mut Tx) {
    if state
        .native_column_submission
        .review
        .as_ref()
        .map(|review| review.serial)
        != Some(serial)
    {
        return;
    }
    let Some(review) = state.native_column_submission.review.take() else {
        return;
    };
    if !review.is_current(state) {
        return;
    }
    if confirmed {
        submit(state, &review.target.table);
    }
    tx.return_focus(APPLY, review.keyboard || tx.by_keys() || tx.focus_visible());
}

fn draft_label(draft: &ColumnDraft) -> String {
    match draft {
        ColumnDraft::AddColumn { name, sql_type } => format!("add {name} {sql_type}"),
        ColumnDraft::ChangeType { column, sql_type } => format!("retype {column} → {sql_type}"),
    }
}

pub(crate) fn poll_column_submission(state: &mut AppState) -> bool {
    let stale_review = state
        .native_column_submission
        .review
        .as_ref()
        .is_some_and(|review| !review.is_current(state));
    if stale_review {
        state.native_column_submission.review = None;
    }
    let Some((owner, pending)) = state.native_column_submission.pending.as_ref() else {
        return stale_review;
    };
    let outcome = match pending.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => return false,
        Err(TryRecvError::Disconnected) => {
            Err("The structure worker did not return a result.".into())
        }
    };
    let owner = owner.clone();
    state.native_column_submission.pending = None;
    match outcome {
        Ok(())
            if state.desktop_connection.as_deref() == Some(owner.connection.as_str())
                && state.navigator_value_search_session_generation == Some(owner.session) =>
        {
            state.column_drafts.remove(&owner.table);
            if target(state, &owner.table).as_ref() == Some(&owner) {
                state.begin_structure_read(&owner.table);
            } else {
                state.structures.remove(&owner.table);
            }
        }
        Err(error) => state.native_column_submission.error = Some((owner, error)),
        Ok(()) => {}
    }
    true
}

/// Structure layout for a delivered connected table. Keep the driver's
/// column order and treat the primary-key list as exact membership only.
pub(super) fn connected_column_rows(
    state: &AppState,
    table: &str,
    structure: &datazen_ui_api::TableStructure,
    theme: tok::Theme,
    dark: bool,
) -> (El, El) {
    use crate::views::structure_view::{badge, schema_vm, summary_body, StructureViewVm};
    let schema = schema_vm(table, structure);
    let unique_columns = schema.unique_columns();
    let k = crate::ui::kit::kit(dark);
    let columns = [
        ("name", t("structView.fieldName"), 2.0, 0.0),
        ("type", t("structView.type"), 1.0, 0.0),
        ("nullable", t("structView.nullable"), 0.0, 94.0),
        ("default", t("structView.defaultValue"), 1.6, 0.0),
        ("primary-key", t("structView.primaryKey"), 0.0, 116.0),
        ("comment", t("structView.comment"), 0.8, 88.0),
    ];
    let cell = |key: String, grow: f32, width: f32| {
        let cell = row().key(key).h_full().px(12.0).center_y();
        if grow > 0.0 {
            cell.grow(grow).min_w(width)
        } else {
            cell.w(width).min_w(width)
        }
    };
    let rule = |row: El| {
        row.border_sides([0.0, 0.0, 1.0, 0.0], theme.card_border)
            .border_layout()
    };
    let mut header = rule(row().key("columns-header").w_full().h(34.0).fill(theme.bg));
    for (id, title, grow, width) in columns {
        header = header.child(
            cell(format!("connected-column-header-{id}"), grow, width).child(
                text(title)
                    .font(type_::LABEL)
                    .color(theme.text_secondary)
                    .min_w(0.0)
                    .truncate(),
            ),
        );
    }
    let mut list = col()
        .key("columns-list")
        .w_full()
        .fill(theme.card)
        .child(header);
    let owner = state
        .tabs
        .selected()
        .map(|tab| tab.id)
        .zip(state.navigator_value_search_session_generation);
    for (index, column) in schema.columns.iter().enumerate() {
        let key = format!("column-row-{index}");
        let mut line = rule(row().key(key.clone()).w_full().h(34.0));
        if let Some((tab, generation)) = owner {
            let selected = state.connected_column_selection.as_ref().is_some_and(
                |(saved_tab, saved_generation, name)| {
                    *saved_tab == tab && *saved_generation == generation && name == &column.name
                },
            );
            let table = table.to_owned();
            let name = column.name.clone();
            let sql_type = column.data_type.clone();
            let activate = move |state: &mut AppState| {
                if state.tabs.selected().map(|tab| tab.id) != Some(tab)
                    || state.navigator_value_search_session_generation != Some(generation)
                    || !super::connected_columns_owner(state, &table)
                {
                    return;
                }
                state.connected_column_selection = Some((tab, generation, name.clone()));
                if state.grid.read_only_reason().is_none() {
                    state.draft_name = TextEdit::new(name.clone());
                    state.draft_type = TextEdit::new(sql_type.clone());
                }
            };
            let pointer = activate.clone();
            line = crate::ui::dialog::focused_enter(
                line.role("row")
                    .focusable(true)
                    .label(&column.name)
                    .focus_selected(selected)
                    .fill(if selected {
                        theme.control_off
                    } else {
                        theme.card
                    })
                    .on_press(pointer),
                key,
                move |state: &mut AppState, _| activate(state),
            );
            if selected {
                line = line.child(
                    rune::el()
                        .key(format!("connected-column-selected-{index}"))
                        .absolute(0.0, 0.0)
                        .w(2.0)
                        .h_full()
                        .fill(theme.text_secondary),
                );
            }
        }
        for (id, value, grow, width) in [
            ("name", column.name.as_str(), 2.0, 0.0),
            ("type", column.data_type.as_str(), 1.0, 0.0),
            (
                "nullable",
                if column.nullable { "YES" } else { "NO" },
                0.0,
                94.0,
            ),
        ] {
            line = line.child(
                cell(format!("connected-column-{id}-{index}"), grow, width).child(
                    text(value.to_owned())
                        .font(type_::LABEL)
                        .color(theme.text)
                        .min_w(0.0)
                        .truncate()
                        .help(value.to_owned()),
                ),
            );
        }
        let mut identity = cell(format!("connected-column-primary-key-{index}"), 0.0, 116.0);
        if structure
            .primary_keys
            .iter()
            .any(|name| name == &column.name)
        {
            identity = identity.child(
                row()
                    .key(format!("connected-column-pk-badge-{index}"))
                    .h(20.0)
                    .px(5.0)
                    .gap(4.0)
                    .center_y()
                    .radius(4.0)
                    .fill(theme.bg)
                    .help(t("structView.primaryKey"))
                    .child(rune::icon(&icons::ICON_KEY_ROUND, 12.0).color(theme.text_secondary))
                    .child(text("PK").font(type_::LABEL).color(theme.text)),
            );
        }
        if unique_columns.contains(&column.name) {
            identity = identity.child(badge("UQ", &format!("connected-column-uq-{index}"), k));
        }
        if column.is_auto_increment {
            identity = identity.child(badge("AI", &format!("connected-column-ai-{index}"), k));
        }
        let default = column.default_value.as_deref().unwrap_or("—");
        let comment = column.comment.as_deref().unwrap_or_default();
        list = list.child(
            line.child(
                cell(format!("connected-column-default-{index}"), 1.6, 0.0).child(
                    text(default.to_owned())
                        .font(type_::LABEL)
                        .color(theme.text)
                        .min_w(0.0)
                        .truncate()
                        .help(default.to_owned()),
                ),
            )
            .child(identity)
            .child(
                cell(format!("connected-column-comment-{index}"), 0.8, 88.0).child(
                    text(comment.to_owned())
                        .font(type_::LABEL)
                        .color(theme.text_secondary)
                        .min_w(0.0)
                        .truncate()
                        .help(comment.to_owned()),
                ),
            ),
        );
    }
    let vm = StructureViewVm {
        schema: Some(schema),
        ..Default::default()
    };

    (list, summary_body(&vm, dark))
}

/// The drafts area under the column list: inputs, the queued drafts, separate
/// from the official columns.
pub(super) fn column_drafts_section(
    state: &AppState,
    title: &str,
    theme: tok::Theme,
    dark: bool,
) -> El {
    let drafts = state.column_drafts.get(title).cloned().unwrap_or_default();
    let owner = target(state, title);
    let pending = state.native_column_submission.pending.is_some();
    let error = state
        .native_column_submission
        .error
        .as_ref()
        .filter(|(target, _)| Some(target) == owner.as_ref());

    let mut section = col().key("column-drafts").w_full().gap(6.0).child(
        row()
            .key("draft-inputs")
            .w_full()
            .h(28.0)
            .gap(8.0)
            .center_y()
            .child(
                TextField::new("draft-name-input", &state.draft_name)
                    .label(t("structView.fieldName"))
                    .disabled(pending)
                    .height(24.0)
                    .width(140.0)
                    .on_edit(|state: &mut AppState| &mut state.draft_name)
                    .build(dark),
            )
            .child(
                TextField::new("draft-type-input", &state.draft_type)
                    .label(t("structView.type"))
                    .disabled(pending)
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
                    .on_press(|state: &mut AppState| {
                        if state.native_column_submission.pending.is_none() {
                            state.add_column_draft();
                        }
                    }),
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
                    .on_press(|state: &mut AppState| {
                        if state.native_column_submission.pending.is_none() {
                            state.add_retype_draft();
                        }
                    }),
            ),
    );
    for (index, draft) in drafts.iter().enumerate() {
        let label = draft_label(draft);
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
        let apply_owner = title.to_owned();
        let cancel_owner = title.to_owned();
        let apply = move |state: &mut AppState, tx: &mut Tx| request_apply(state, &apply_owner, tx);
        section = section.child(
            row()
                .w_full()
                .gap(8.0)
                .child(focused_enter(
                    rune_kit::Button::new(t("filter.apply"))
                        .variant(rune_kit::ButtonVariant::Neutral)
                        .control_size(rune_kit::ControlSize::Small)
                        .build(crate::ui::kit::kit(dark))
                        .key(APPLY)
                        .on_press_tx(apply.clone()),
                    APPLY.into(),
                    apply,
                ))
                .child(
                    rune_kit::Button::new(t("common.cancel"))
                        .variant(rune_kit::ButtonVariant::Neutral)
                        .control_size(rune_kit::ControlSize::Small)
                        .build(crate::ui::kit::kit(dark))
                        .key("draft-cancel")
                        .on_press(move |state: &mut AppState| {
                            if state.native_column_submission.pending.is_none()
                                && state.selected_table().as_deref() == Some(cancel_owner.as_str())
                            {
                                state.column_drafts.remove(&cancel_owner);
                                state.native_column_submission.error = None;
                            }
                        }),
                ),
        );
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
    if pending {
        section = section.child(text(t("common.loading")).key("draft-submitting"));
    }
    if let Some((_, error)) = error {
        section = section.child(
            crate::ui::copyable::CopyableError::new("draft-error", error.clone())
                .build::<AppState>(crate::ui::kit::kit(dark)),
        );
    }
    section
}
