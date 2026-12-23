//! The real Dashboard's two destructive confirmations.

use datazen_ui_api::native_dashboard_delete::{Error, Review, Target, Widget};
use datazen_ui_api::{NativeDashboardBoard, NativeDashboardWidgetIdentity};
use rune::{icon, row, text, El, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::{
    i18n::t,
    icons::ICON_TRASH,
    state_def::AppState,
    types::Section,
    ui::{
        dialog::{focused_enter, Dialog},
        kit::{kit, solid_danger},
    },
};

const BOARD_OPENER: &str = "dashboard-delete-panel";

#[derive(Default)]
pub(super) struct DeleteState {
    prompt: Option<Prompt>,
    notice: Option<Error>,
    serial: u64,
}

impl DeleteState {
    pub(super) fn has_prompt(&self) -> bool {
        self.prompt.is_some()
    }
}

struct Prompt {
    review: Review,
    opener: String,
    opener_ring: bool,
    error: Option<Error>,
}

impl AppState {
    pub(crate) fn retire_native_dashboard_delete(&mut self) {
        let deletion = &mut self.native_dashboard_selection.deletion;
        deletion.prompt = None;
        deletion.notice = None;
    }

    fn open_native_dashboard_delete(&mut self, target: &Target, opener: &str, tx: &mut Tx) {
        if self.active != Section::Dashboards
            || self.native_dashboard_selection.widget_edit.is_open()
            || self.native_dashboard_selection.deletion.prompt.is_some()
            || self
                .native_dashboard_selection
                .rename
                .owns(&target.board.id)
        {
            return;
        }
        let current = self.native_dashboard_selection.board.clone().or_else(|| {
            self.desktop
                .list_native_dashboard_boards()
                .ok()?
                .into_iter()
                .next()
                .map(|board| board.id)
        });
        if current.as_deref() != Some(target.board.id.as_str()) {
            self.native_dashboard_selection.deletion.notice = Some(Error::Changed);
            return;
        }
        let deletion = &mut self.native_dashboard_selection.deletion;
        match self.desktop.prepare_native_dashboard_delete(target) {
            Ok(review) => {
                deletion.serial = deletion.serial.wrapping_add(1);
                deletion.notice = None;
                deletion.prompt = Some(Prompt {
                    review,
                    opener: opener.to_owned(),
                    opener_ring: tx.by_keys() || tx.focus_visible(),
                    error: None,
                });
            }
            Err(error) => deletion.notice = Some(error),
        }
    }

    fn cancel_native_dashboard_delete(&mut self, serial: u64, tx: &mut Tx) {
        let deletion = &mut self.native_dashboard_selection.deletion;
        if deletion.serial == serial {
            if let Some(prompt) = deletion.prompt.take() {
                tx.focus(
                    prompt.opener,
                    prompt.opener_ring || tx.by_keys() || tx.focus_visible(),
                );
            }
        }
    }

    fn confirm_native_dashboard_delete(&mut self, serial: u64, tx: &mut Tx) {
        let selection = &mut self.native_dashboard_selection;
        if self.active != Section::Dashboards || selection.deletion.serial != serial {
            return;
        }
        let Some(prompt) = selection.deletion.prompt.as_mut() else {
            return;
        };
        if selection.rename.owns(&prompt.review.target.board.id)
            || prompt.error.is_some_and(|error| error != Error::SaveFailed)
        {
            return;
        }
        let widget_delete = prompt.review.target.widget.is_some();
        let ring = prompt.opener_ring || tx.by_keys() || tx.focus_visible();
        if let Err(error) = self.desktop.confirm_native_dashboard_delete(&prompt.review) {
            prompt.error = Some(error);
            return;
        }
        selection.deletion.prompt = None;
        self.retire_exact_dashboard_chart();
        if widget_delete {
            tx.focus(BOARD_OPENER, ring);
        } else {
            self.cancel_native_dashboard_report();
            let next = self
                .desktop
                .list_native_dashboard_boards()
                .ok()
                .and_then(|boards| boards.into_iter().next());
            let focus = next
                .as_ref()
                .map(|board| format!("dashboard-exact-board-{}", board.id))
                .unwrap_or_else(|| "dashboard-create-first".to_owned());
            self.native_dashboard_selection.board = next.map(|board| board.id);
            tx.focus(focus, ring);
        }
    }
}

pub(in crate::views) fn action(
    state: &AppState,
    k: &Kit,
    board: &NativeDashboardBoard,
    widget: Option<&NativeDashboardWidgetIdentity>,
) -> Option<El> {
    if !state.desktop.supports_native_dashboard_delete() {
        return None;
    }
    let (key, title, size) = match widget {
        Some(widget) => (
            format!("dashboard-tile-delete-{}", widget.id),
            t("dashboard.deleteWidget"),
            24.0,
        ),
        None => (BOARD_OPENER.to_owned(), t("dashboard.deletePanel"), 28.0),
    };
    let target = Target {
        board: board.clone(),
        widget: widget.map(|widget| Widget {
            id: widget.id.clone(),
            title: widget.title.clone(),
            workflow_id: widget.workflow_id.clone(),
        }),
    };
    let press = {
        let key = key.clone();
        move |state: &mut AppState, tx: &mut Tx| {
            state.open_native_dashboard_delete(&target, &key, tx)
        }
    };
    let button = row()
        .key(key.clone())
        .role("button")
        .label(title)
        .help(title)
        .size(size, size)
        .shrink()
        .center()
        .radius(k.radius.md)
        .focusable(true)
        .focus_ring(2.0, 2.0, k.c.border_focus)
        .hover(k.c.hover)
        .child(
            icon(&ICON_TRASH, 14.0)
                .key(format!("{key}-icon"))
                .color(k.c.danger.fg)
                .a11y_hidden(),
        );
    Some(focused_enter(button.on_press_tx(press.clone()), key, press))
}

pub(in crate::views) fn notice(state: &AppState, k: &Kit) -> Option<El> {
    Some(
        error_text(
            "dashboard-delete-notice",
            state.native_dashboard_selection.deletion.notice?,
            k,
        )
        .px(16.0)
        .py(8.0),
    )
}

pub(in crate::views) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) -> bool {
    if state.active != Section::Dashboards {
        return false;
    }
    let deletion = &state.native_dashboard_selection.deletion;
    let Some(prompt) = &deletion.prompt else {
        return false;
    };
    let (key, title, body, confirm_key) = if prompt.review.target.widget.is_some() {
        (
            "dashboard-panel-widget-delete-dialog",
            "dashboard.deleteWidget",
            "dashboard.deleteWidgetConfirm",
            "widget-delete-confirm",
        )
    } else {
        (
            "dashboard-panel-delete-dialog",
            "dashboard.deletePanel",
            "dashboard.deletePanelConfirm",
            "dashboard-delete-confirm",
        )
    };
    let serial = deletion.serial;
    let mut k = kit(dark).clone();
    k.c.bg_base = crate::ui::theme::colors(dark).surface_alt;
    k.ty.ui_medium = TextStyle {
        size: 14.0,
        weight: 600.0,
        ..k.ty.ui_medium
    };
    let cancel = move |s: &mut AppState, tx: &mut Tx| s.cancel_native_dashboard_delete(serial, tx);
    let confirm =
        move |s: &mut AppState, tx: &mut Tx| s.confirm_native_dashboard_delete(serial, tx);
    let cancel_key = format!("{key}-cancel");
    let cancel_button = footer_button(
        Button::new(t("common.cancel"))
            .variant(ButtonVariant::GhostMuted)
            .on_press_tx(cancel),
        "common.cancel",
        &k,
    )
    .key(&cancel_key);
    let mut danger = solid_danger(&k);
    danger.elevation.button_neutral.clear();
    danger.c.hover = k.alpha(k.c.danger.fg, 0.9);
    danger.c.pressed = k.alpha(k.c.danger.fg, 0.85);
    let confirm_button = footer_button(
        Button::new(t("common.delete"))
            .variant(ButtonVariant::Danger)
            .disabled(prompt.error.is_some_and(|error| error != Error::SaveFailed))
            .on_press_tx(confirm),
        "common.delete",
        &danger,
    )
    .key(confirm_key);
    let mut dialog = Dialog::new(key, t(title))
        .open(true)
        .open_epoch(serial)
        .fit()
        // Rune paints the outline without reserving CSS border space.
        .header_pad((21.0, 18.0))
        .body_pad((21.0, 16.0))
        .footer_pad((21.0, 12.0))
        .footer_height(58.0)
        .child(
            text(t(body))
                .key(format!("{key}-text"))
                .w_full()
                .wrap()
                .font(TextStyle::new(14.0, 400.0).lh(20.0))
                .color(k.c.text_muted),
        );
    if let Some(error) = prompt.error {
        dialog = dialog.child(error_text("dashboard-delete-error", error, &k).mt(8.0));
    }
    dialog
        .footer(focused_enter(cancel_button, cancel_key, cancel))
        .footer(focused_enter(
            confirm_button,
            confirm_key.to_owned(),
            confirm,
        ))
        .on_close_tx_with_focused_enter::<AppState>(cancel)
        .build(&k, layer);
    true
}

fn footer_button(button: Button, label: &'static str, k: &Kit) -> El {
    button
        .control_size(ControlSize::Large)
        .label_with(move |_, ink| {
            text(t(label))
                .font(TextStyle::new(12.0, 600.0).lh(16.0))
                .color(ink)
        })
        .build(k)
        .h(32.0)
        .px(12.0)
        .radius(9.0)
}

fn error_text(key: &str, error: Error, k: &Kit) -> El {
    let message = match error {
        Error::Missing => "dashboard.nativeDeleteMissing",
        Error::Changed => "dashboard.nativeDeleteChanged",
        Error::Unavailable => "dashboard.nativeCatalogError",
        Error::SaveFailed => "dashboard.nativeDeleteSaveFailed",
    };
    text(t(message))
        .key(key)
        .role("alert")
        .w_full()
        .font(k.ty.text_xsmall)
        .color(k.c.danger.fg)
        .wrap()
}
