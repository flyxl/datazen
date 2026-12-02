use datazen_ui_api::native_database_transfer::{Statement, StatementKind};
use rune::{col, row, text, text_input, tok::Family, El, TextEdit, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    i18n::t,
    native_database_transfer_ddl::editor_key,
    sql_editor::{highlight_with_palette, SyntaxPalette},
    state_def::AppState,
    ui::{copyable::CopyableError, dialog::focused_enter, kit::kit, palette, theme::colors},
};

use super::wizard;

pub(super) fn statement_card(
    state: &AppState,
    statement: &Statement,
    index: usize,
    dark: bool,
) -> El {
    let c = colors(dark);
    let form = &state.native_transfer.database_transfer;
    let (suffix, kind) = match statement.kind {
        StatementKind::CreateTable => ("", None),
        StatementKind::CreateIndex => ("-index", Some("transfer.ddlKind.index")),
        StatementKind::AddForeignKey => ("-foreignKey", Some("transfer.ddlKind.foreignKey")),
        StatementKind::DropTable => ("-dropTable", Some("transfer.ddlKind.dropTable")),
        StatementKind::TruncateTable => {
            ("-truncateTable", Some("transfer.writeMode.truncateInsert"))
        }
    };
    let mut title = format!("{} → {}", statement.source, statement.target);
    if let Some(key) = kind {
        title.push_str(&format!(" ({})", t(key)));
    }
    let editable = statement.kind == StatementKind::CreateTable;
    let source = statement.source.clone();
    let ddl = statement.sql.clone();
    let copy = move |state: &mut AppState, tx: &mut Tx| {
        let code = if editable {
            state
                .native_transfer
                .database_transfer
                .ddl
                .editor(&source)
                .map_or(&ddl, |edit| &edit.text)
        } else {
            &ddl
        };
        tx.copy(code.clone());
    };
    let key = format!("data-transfer-copy-ddl-{}{suffix}", statement.source);
    let button = focused_enter(
        Button::new(t("common.copyDdl"))
            .variant(ButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .build(kit(dark))
            .key(&key)
            .h(28.0)
            .on_press_tx(copy.clone()),
        key,
        copy,
    );
    let card = wizard::card(dark)
        .key(format!(
            "data-transfer-ddl-preview-{}{suffix}-{index}",
            statement.source
        ))
        .padding(0.0)
        .gap(0.0)
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .px(12.0)
                .py(6.0)
                .gap(8.0)
                .center_y()
                .justify_between()
                .border_sides([0.0, 0.0, 1.0, 0.0], c.edge)
                .child(
                    text(title)
                        .font(TextStyle::new(12.0, 400.0))
                        .color(c.fg_muted)
                        .w(0.0)
                        .grow(1.0)
                        .truncate(),
                )
                .child(button),
        );

    if let Some(edit) = form.ddl.editor(&statement.source).filter(|_| editable) {
        card.children(
            form.error
                .as_deref()
                .filter(|_| form.ddl.rejected_source.as_deref() == Some(statement.source.as_str()))
                .map(|message| {
                    CopyableError::new("data-transfer-ddl-error", message)
                        .build::<AppState>(kit(dark))
                }),
        )
        .child(editor(state, &statement.source, edit, dark))
        .child(
            text(t("transfer.ddlOverrideHint"))
                .font(TextStyle::new(11.0, 400.0))
                .color(c.fg_muted)
                .w_full()
                .border_sides([1.0, 0.0, 0.0, 0.0], c.edge)
                .px(12.0)
                .py(6.0)
                .wrap(),
        )
    } else {
        card.child(
            col()
                .w_full()
                .h(192.0)
                .fill(c.surface)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    text(statement.sql.clone())
                        .font(TextStyle::new(12.0, 400.0).family(Family::Mono))
                        .color(c.fg)
                        .padding(12.0)
                        .w_full()
                        .selectable(true)
                        .wrap(),
                ),
        )
    }
}

fn editor(state: &AppState, source: &str, edit: &TextEdit, dark: bool) -> El {
    const LINE_HEIGHT: f32 = 18.0;
    let c = colors(dark);
    let (gutter_bg, gutter_ink, gutter_edge) = palette::sql_editor_gutter(dark);
    let syntax = SyntaxPalette::live(state.sql_syntax_theme(), dark);
    let ink = syntax.foreground.unwrap_or(c.fg);
    let font = TextStyle::new(13.0, 400.0)
        .family(Family::Mono)
        .lh(LINE_HEIGHT);
    let lines = edit.text.split('\n').count();
    let digits = lines.ilog10() + 1;
    let gutter = col()
        .w(14.0 + digits as f32 * 8.0)
        .shrink()
        .min_h(192.0)
        .py(12.0)
        .sticky_left(0.0)
        .fill(gutter_bg)
        .border_sides([0.0, 1.0, 0.0, 0.0], gutter_edge)
        .children((1..=lines).map(|line| {
            row()
                .h(LINE_HEIGHT)
                .w_full()
                .px(5.0)
                .justify_end()
                .child(text(line.to_string()).font(font).color(gutter_ink))
        }));
    let key = editor_key(source);
    let spans = highlight_with_palette(&edit.text, syntax);
    let preview = &state.native_transfer.database_transfer;
    let field = if preview.reviewing || state.native_transfer.confirm_open {
        text(edit.text.clone()).font(font).spans(spans)
    } else {
        let write = source.to_owned();
        let change = source.to_owned();
        let newline = source.to_owned();
        text_input(edit, font)
            .key(key)
            .label(format!("{} · {source}", t("transfer.step.preview")))
            .caret(ink, palette::editor_selection_bg(dark))
            .spans(spans)
            .on_edit(move |state: &mut AppState| {
                state
                    .native_transfer
                    .database_transfer
                    .ddl
                    .editor_mut(&write)
            })
            .on_input_change(move |state: &mut AppState, _| state.database_ddl_changed(&change))
            .on_submit(move |state: &mut AppState, _| {
                state
                    .native_transfer
                    .database_transfer
                    .ddl
                    .editor_mut(&newline)
                    .insert("\n");
                state.database_ddl_changed(&newline);
            })
    };
    let line_width = edit
        .text
        .split('\n')
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0);
    col()
        .key(format!("data-transfer-ddl-editor-scroll-{source}"))
        .w_full()
        .h(192.0)
        .fill(c.surface)
        .scroll_xy()
        .child(
            row().w_full().min_h(192.0).child(gutter).child(
                col()
                    .grow(1.0)
                    .min_w(20.0 + line_width as f32 * 8.0)
                    .py(12.0)
                    .px(6.0)
                    .child(field.color(ink).w_full().min_h(168.0)),
            ),
        )
}
