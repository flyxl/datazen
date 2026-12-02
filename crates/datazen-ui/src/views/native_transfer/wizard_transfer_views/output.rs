use datazen_ui_api::native_migration_profiles::TransferWriteMode;
use rune::{El, TextStyle, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    i18n::t,
    state_def::AppState,
    ui::{copyable::CopyableError, dialog::focused_enter, kit::kit, theme::colors},
};

use super::super::{
    wizard, wizard_chrome::nav_button, wizard_sql_file, wizard_transfer_source, worker_error,
};
use super::{caption, mono, muted};

pub(in crate::views::native_transfer) fn preview(
    state: &AppState,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let draft = &state.native_transfer;
    let form = &draft.sql_file;
    let mut contents = col().key("data-transfer-preview").w_full().gap(12.0);
    if form.reviewing || draft.reviewing.is_some() {
        return contents.child(muted(t("common.loading"), dark).role("status"));
    }
    if form.active {
        if let Some(source) = draft.source.catalog.as_ref() {
            return file_preview(contents, state, source, dark, layer);
        }
        return contents.children(
            form.error
                .as_deref()
                .map(|message| preview_error(message, true, dark)),
        );
    }
    if let Some(review) = &draft.confirming {
        let summary = format!("{} → {}", review.source.table, review.target.table);
        let scope = draft
            .reviewed_transfer
            .as_ref()
            .map(|review| &review.source_selection);
        contents = contents.child(
            write_summary(
                &summary,
                "insert",
                scope.and_then(|scope| scope.estimated_rows),
                dark,
            )
            .children(scope.map(|scope| wizard_transfer_source::preview_details(scope, dark))),
        );
        wizard::transfer_confirmation(state, dark, layer, summary, |s, _| s.start_transfer());
    } else if !worker_error::mount(state, dark, layer) {
        contents = contents.children(
            draft
                .error
                .as_deref()
                .map(|message| preview_error(message, false, dark)),
        );
    }
    contents
}

fn file_preview(
    mut panel: El,
    state: &AppState,
    source: &datazen_ui_api::native_transfer::TransferCatalog,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let form = &state.native_transfer.sql_file;
    if form.review.is_none() {
        return panel.children(
            form.error
                .as_deref()
                .map(|message| preview_error(message, true, dark)),
        );
    }
    if let Some(review) = &form.review {
        let scopes = form.table_mappings(source);
        let scope = scopes
            .iter()
            .map(|mapping| format!("{} → {}", mapping.source_table, mapping.target_table))
            .collect::<Vec<_>>()
            .join(" · ");
        let mode = match state.native_transfer.profiles.transfer_options.write_mode {
            TransferWriteMode::Insert => "insert",
            TransferWriteMode::TruncateInsert => "truncateInsert",
            TransferWriteMode::DropCreateInsert => "dropCreateInsert",
        };
        panel = panel.children(
            review
                .statements
                .iter()
                .enumerate()
                .map(|(index, statement)| {
                    let ddl = statement.clone();
                    wizard::card(dark)
                        .key(format!("data-transfer-ddl-preview-{index}"))
                        .padding(12.0)
                        .child(
                            row().w_full().center_y().justify_end().child(focused_enter(
                                Button::new(t("common.copyDdl"))
                                    .variant(ButtonVariant::Ghost)
                                    .control_size(ControlSize::Small)
                                    .build(kit(dark))
                                    .key(format!("data-transfer-copy-ddl-{index}"))
                                    .on_press_tx({
                                        let ddl = ddl.clone();
                                        move |_: &mut AppState, tx: &mut Tx| tx.copy(ddl.clone())
                                    }),
                                format!("data-transfer-copy-ddl-{index}"),
                                move |_: &mut AppState, tx: &mut Tx| tx.copy(ddl.clone()),
                            )),
                        )
                        .child(mono(statement, dark).wrap())
                }),
        );
        panel = panel.children(review.tables.iter().map(|table| {
            let names = format!("{} → {}", table.source_table, table.target_table);
            write_summary(&names, mode, table.source_selection.estimated_rows, dark).children(
                (table.source_selection.predicate.is_some()
                    || table.source_selection.recordset.is_some())
                .then(|| wizard_transfer_source::preview_details(&table.source_selection, dark)),
            )
        }));
        wizard::transfer_confirmation(
            state,
            dark,
            layer,
            form.destination.as_ref().map_or_else(
                || scope.clone(),
                |destination| destination.display_name.clone(),
            ),
            |s, _| s.run_transfer_sql_file(),
        );
    }
    panel.children(wizard_sql_file::error(state, dark))
}

fn preview_error(message: &str, file: bool, dark: bool) -> El {
    wizard::card(dark)
        .key("data-transfer-preview-error")
        .py(32.0)
        .items_center()
        .child(caption(t("transfer.preview.failed"), dark))
        .child(
            CopyableError::new("data-transfer-preview-error-message", message)
                .build::<AppState>(kit(dark)),
        )
        .child(
            row()
                .center()
                .gap(8.0)
                .flex_wrap()
                .child(nav_button(
                    "data-transfer-preview-retry",
                    t("transfer.preview.retry"),
                    None,
                    true,
                    dark,
                    Some(if file {
                        |state: &mut AppState, _: &mut Tx| state.review_transfer_sql_file()
                    } else {
                        |state: &mut AppState, _: &mut Tx| state.review_native_transfer()
                    }),
                ))
                .child(nav_button(
                    "data-transfer-preview-back-mapping",
                    t("transfer.preview.backToMapping"),
                    None,
                    false,
                    dark,
                    Some(wizard::go_back),
                )),
        )
}

fn write_summary(scope: &str, write_mode: &str, rows: Option<u64>, dark: bool) -> El {
    wizard::card(dark)
        .padding(12.0)
        .gap(0.0)
        .child(caption(format!("{scope} ({write_mode})"), dark))
        .child(muted(
            format!(
                "{}: {}",
                t("transfer.estimatedRows"),
                rows.map_or_else(|| "—".into(), |n| n.to_string())
            ),
            dark,
        ))
}

pub(in crate::views::native_transfer) fn result(
    state: &AppState,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let draft = &state.native_transfer;
    let file = &draft.sql_file;
    let c = colors(dark);
    let mut contents = wizard::card(dark)
        .key("data-transfer-result")
        .padding(24.0)
        .gap(12.0);
    if draft.running || file.running {
        return contents.child(muted(t("transfer.executing"), dark).role("status"));
    }
    let rows = if file.active {
        file.finished
    } else {
        draft.inserted
    };
    if let Some(rows) = rows {
        let target = if file.active {
            file.destination
                .as_ref()
                .map(|destination| destination.display_name.as_str())
        } else {
            draft
                .target
                .catalog
                .as_ref()
                .and_then(|catalog| catalog.choice.table.as_deref())
        };
        contents = contents
            .child(
                text(t("migration.verdict.ok"))
                    .font(TextStyle::new(16.0, 600.0).lh(24.0))
                    .color(c.success)
                    .role("status"),
            )
            .children((!file.active).then(|| muted(t("migration.cancel.none"), dark)))
            .child(
                caption(
                    format!("{}: {rows}", t("migration.verdict.committedRows")),
                    dark,
                )
                .key("native-transfer-success"),
            )
            .children(target.map(|name| {
                row()
                    .w_full()
                    .min_h(34.0)
                    .center_y()
                    .px(8.0)
                    .gap(4.0)
                    .fill(c.surface)
                    .radius(4.0)
                    .border(1.0, c.edge)
                    .border_layout()
                    .child(muted(name, dark).truncate())
                    .child(muted("·", dark))
                    .child(muted(t("transfer.tableOutcome.committed"), dark).color(c.success))
            }));
    } else if file.active {
        contents = contents.children(wizard_sql_file::error(state, dark));
    } else if !worker_error::mount(state, dark, layer) {
        contents = contents.children(draft.error.as_deref().map(|message| {
            CopyableError::new("native-transfer-error", message).build::<AppState>(kit(dark))
        }));
    }
    contents
}
