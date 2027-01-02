
use crate::icons::{ICON_ALERT_TRIANGLE, ICON_COPY};
use crate::state_def::AppState;
use crate::ui::dialog::{focused_enter, Dialog};
use crate::ui::prelude::*;
use rune::ScrollSpec;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningExecutionCloseRequest {
    pub panel_id: String,
    pub title: String,
    pub pane_id: String,
    pub sql: String,
    pub running_panes: u32,
    pub return_focus: Option<String>,
}

const CODE_PREVIEW_MAX_LINES: usize = 12;

const CODE_PREVIEW_MAX_CHARS: usize = 2000;
const COPY_FEEDBACK: Duration = Duration::from_secs(2);
const CONFIRM_KEY: &str = "confirm-dialog-ok";
const COPY_KEY: &str = "confirm-dialog-copy-sql";

pub fn running_execution_close_host(state: &AppState, dark: bool) -> Vec<El> {
    let mut layer = Vec::new();
    if let Some(request) = &state.shell.running_close_request {
        running_close_dialog(
            request,
            state.shell.running_close_epoch,
            state.shell.running_close_sql_copied_until.is_some(),
            state.running_close_targets_window(),
            dark,
        )
        .build(kit(dark), &mut layer);
    }
    layer
}

fn running_close_dialog(
    request: &RunningExecutionCloseRequest,
    epoch: u64,
    copied: bool,
    window: bool,
    dark: bool,
) -> Dialog {
    let message = if window {
        t("query.session.closeWindowActiveExecution").to_owned()
    } else if request.running_panes > 1 {
        t("query.session.closeTabActiveExecutionMany")
            .replace("{count}", &request.running_panes.to_string())
    } else {
        t("query.session.closeTabActiveExecution").to_owned()
    };

    let return_focus = request.return_focus.clone();
    let cancel = move |state: &mut AppState, tx: &mut Tx| {
        if state.shell.running_close_epoch != epoch || state.shell.running_close_request.is_none() {
            return;
        }
        state.answer_running_execution_close(false);
        if let Some(key) = &return_focus {
            tx.focus(key.clone(), tx.by_keys());
        }
    };
    let cancel_btn = button::large(t("common.cancel"), ButtonVariant::Ghost)
        .build_keyed(kit(dark), "confirm-dialog-cancel");
    let cancel_btn =
        crate::ui::dialog::on_activate(cancel_btn, "confirm-dialog-cancel".into(), cancel.clone());

    let title = t(if window {
        "query.session.closeWindowActiveExecutionTitle"
    } else {
        "query.session.closeTabActiveExecutionTitle"
    });
    Dialog::new("running-close-dialog", title)
        .open_at(epoch)
        .width(512.0)
        .fit()
        .body_max_height(448.0)
        .child(running_close_body(request, message, epoch, copied, dark))
        .footer(cancel_btn)
        .footer(action_button(
            CONFIRM_KEY,
            Button::new(t("query.session.closeTabActiveExecutionConfirm"))
                .variant(ButtonVariant::Danger)
                .control_size(ControlSize::Large),
            epoch,
            true,
            dark,
        ))
        .on_close_tx_with_focused_enter(cancel)
}

fn answer(epoch: u64, confirm: bool) -> impl Fn(&mut AppState, &mut Tx) + Clone {
    move |state, _| {
        if state.shell.running_close_epoch == epoch {
            state.answer_running_execution_close(confirm);
        }
    }
}

fn action_button(key: &str, button: Button, epoch: u64, confirm: bool, dark: bool) -> El {
    let action = answer(epoch, confirm);
    let control = button.build_keyed(kit(dark), key);
    crate::ui::dialog::on_activate(control, key.to_owned(), action)
}

fn running_close_body(
    request: &RunningExecutionCloseRequest,
    message: String,
    epoch: u64,
    copied: bool,
    dark: bool,
) -> El {
    let k = kit(dark);
    let mut body = col().w_full().gap(12.0).child(
        layout::full_row("running-close-dialog-message-row")
            .items_start()
            .gap(12.0)
            .child(
                icon(&ICON_ALERT_TRIANGLE, 20.0)
                    .key("running-close-dialog-warning")
                    .mt(2.0)
                    .color(k.c.warning.fg),
            )
            .child(
                col().flex_width().child(
                    layout::control_group("running-close-dialog-message-line", 8.0)
                        .child(
                            text(message)
                                .key("running-close-dialog-message")
                                .font(k.ty.body)
                                .color(k.c.text_muted)
                                .wrap()
                                .flex_width(),
                        )
                        .child(badge_pill(&request.title, &k)),
                ),
            ),
    );
    if !request.sql.is_empty() {
        body = body.child(code_preview(&request.sql, epoch, copied, dark));
    }
    body
}

fn badge_pill(label: &str, k: &Kit) -> El {
    row()
        .key("running-close-dialog-badge")
        .shrink()
        .max_w(144.0)
        .h(18.0)
        .px(8.0)
        .center_y()
        .radius(9.0)
        .fill(k.alpha(k.c.warning.fg, 0.15))
        .child(
            k.warning_text(label.to_owned(), TextStyle::new(10.0, 500.0))
                .key("running-close-dialog-badge-text")
                .min_w(0.0)
                .truncate(),
        )
}

fn code_preview(sql: &str, epoch: u64, copied: bool, dark: bool) -> El {
    let k = kit(dark);
    let (shown, truncated) = truncate_code_preview(sql);
    let visible = if copied {
        "✓"
    } else {
        t("query.editor.executionConfirm.copySql")
    };

    let mut header = layout::full_row("running-close-dialog-code-head")
        .items_center()
        .justify_between()
        .px(12.0)
        .py(6.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_muted)
        .border_layout();
    if truncated {
        header = header.child(
            k.muted_text(
                t("query.editor.executionConfirm.previewTruncated")
                    .replace("{lines}", &CODE_PREVIEW_MAX_LINES.to_string()),
                TextStyle::new(10.0, 400.0),
            )
            .key("running-close-dialog-code-truncated"),
        );
    } else {
        header = header.child(col().grow(1.0));
    }
    let copy = move |state: &mut AppState, tx: &mut Tx| {
        if state.shell.running_close_epoch != epoch {
            return;
        }
        if let Some(request) = &state.shell.running_close_request {
            tx.copy(request.sql.clone());
            state.shell.running_close_sql_copied_until = Some(tx.clock() + COPY_FEEDBACK.as_secs_f64());
            tx.wake_after(COPY_FEEDBACK);
        }
    };
    let control = crate::ui::button::action(COPY_KEY, visible)
        .radius(crate::ui::BUTTON_RADIUS)
        .items_center()
        .gap(4.0)
        .on_press(copy.clone())
        .child(icon(&ICON_COPY, 12.0).color(k.c.text_muted))
        .child(k.muted_text(visible.to_owned(), TextStyle::new(10.0, 400.0)));
    header = header.child(focused_enter(control, COPY_KEY.to_owned(), copy));

    layout::full_column("running-close-dialog-code")
        .radius(k.radius.md)
        .border(1.0, k.c.border_muted)
        .fill(k.c.layer_01)
        .child(header)
        .child(
            layout::full_column("running-close-dialog-code-pre")
                .max_h(160.0)
                .scroll(ScrollSpec::default())
                .px(12.0)
                .py(12.0)
                .child(
                    crate::ui::typography::muted_code(k, shown)
                        .key("running-close-dialog-code-text")
                        .wrap_anywhere()
                        .selectable(true),
                ),
        )
}

fn truncate_code_preview(raw: &str) -> (String, bool) {
    let lines = raw.split('\n').count();
    if lines <= CODE_PREVIEW_MAX_LINES && raw.chars().count() <= CODE_PREVIEW_MAX_CHARS {
        return (raw.to_owned(), false);
    }
    let mut shown: String = raw
        .split('\n')
        .take(CODE_PREVIEW_MAX_LINES)
        .collect::<Vec<_>>()
        .join("\n");
    shown.push('\n');
    shown.push('…');
    (shown, true)
}
