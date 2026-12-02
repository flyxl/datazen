//! The modal dialog layer (React-aligned): `ui::dialog`'s scrim and centered
//! panel carry the import and connection dialogs, keeping their panel, field
//! and action keys for the flows and tests that drive them.

use super::*;

use crate::components::ai::AiWriteProposalHost;
use crate::i18n::t;
use crate::state_def::AppState;
use crate::ui::dialog::Dialog;
use crate::ui::kit::kit;
use rune::tok::{self, type_};
use rune::{col, icon, row, text, Color, El, ScrollSpec, TextStyle};

use crate::ui::palette;
use rune_kit::{Button, ButtonVariant, ControlSize};

/// The floating layer for whatever dialog is open — the import dialog first
/// (the React share dialog opens at most one), else the connection form,
/// else the wapps install dialog (T022), else the wapps uninstall confirm
/// (T072; one ask at a time, the layer's one-dialog precedent), else the
/// workflow page's confirm ask (T145, the same `useConfirmDialog` pattern)
/// and its add-to-dashboard dialog. Empty mounts nothing and the
/// window keeps its plain layout.
pub fn modal_layer(state: &AppState, theme: tok::Theme, dark: bool) -> Vec<El> {
    let mut layer = Vec::new();
    let attach_open = super::dashboard::native_attach::active(state);
    let dialog = if state.import_dialog_open {
        Some(import_dialog(state, theme, dark))
    } else if state.connection_dialog_open {
        Some(connection_dialog(state, theme, dark))
    } else if let Some(draft) = &state.connection_rename {
        let mut body = col().gap(8.0)
            .child(text("Connection name"))
            .child(crate::ui::field::TextField::new("connection-rename-name", &draft.name)
                .height(36.0).w_full()
                .on_edit(|state: &mut AppState| &mut state.connection_rename.as_mut()
                    .expect("the Rename field is mounted only for its draft").name)
                .build(dark));
        if let Some(error) = &draft.error {
            body = body.child(text(error.clone()).key("connection-rename-error"));
        }
        let mut dialog = Dialog::new("connection-rename-dialog", "Rename connection")
            .open(true).width(480.0).fit().child(body)
            .footer(Button::new(t("common.cancel")).variant(ButtonVariant::Ghost)
                .on_press(AppState::cancel_connection_rename).build(kit(dark))
                .key("connection-rename-cancel"))
            .on_close(AppState::cancel_connection_rename);
        if draft.can_save() {
            dialog = dialog.footer(Button::new("Rename").variant(ButtonVariant::Contrast)
                .on_press(AppState::save_connection_rename).build(kit(dark))
                .key("connection-rename-save"));
        }
        Some(dialog)
    } else if let Some(delete) = super::navigation::saved_delete::dialog(state, dark) {
        Some(delete)
    } else if state.install_wapp_open {
        // T022: the wapps install dialog — React renders it through a portal
        // to `document.body`, so the root layer hosts it exactly as it hosts
        // the other two; the open press belongs to the wapps page (T072).
        Some(install_wapp_dialog(state, dark))
    } else if state.wapp_remove_request.is_some() {
        // T072: the uninstall confirm — React's `useConfirmDialog` portal.
        // The ask is held in state (`wapp_remove_request`); the answers run
        // `answer_remove_wapp`, so the dialog unmounts either way.
        Some(wapp_remove_confirm_dialog(state, dark))
    } else if state.workflow_confirm_request.is_some()
        && history_clear_surface(state).is_none_or(|surface| surface.is_current(state))
    {
        // T145: the workflow page's confirm ask — the same `useConfirmDialog`
        // portal pattern (the delete ask and the history-clear ask, one at a
        // time); the answers run `answer_workflow_confirm`.
        Some(workflow_confirm_dialog(state, dark))
    } else {
        None
    };
    if let Some(dialog) = dialog {
        let base = kit(dark);
        let engine = state.connection_engine.text.trim();
        if state.connection_dialog_open
            && !state.import_dialog_open
            && engine.eq_ignore_ascii_case("sqlite")
            && state.desktop.connection_uses_file_path(engine)
        {
            // The original NewConnectionDialog paints its panel with
            // bg-surface-alt. Keep the file form's inset input surface and
            // apply this panel palette only to the linked SQLite create form.
            let mut sqlite_panel = base.clone();
            sqlite_panel.c.bg_base = crate::ui::theme::colors(dark).surface_alt;
            dialog.build(&sqlite_panel, &mut layer);
        } else if history_clear_surface(state).is_some() {
            let mut history_panel = base.clone();
            history_panel.c.bg_base = crate::ui::theme::colors(dark).surface_alt;
            dialog.build(&history_panel, &mut layer);
        } else {
            dialog.build(base, &mut layer);
        }
    } else if super::navigator::connection_export_live::active(state) {
        super::navigator::connection_export_live::mount(state, dark, &mut layer);
    } else if super::native_table_import::active(state) {
        super::native_table_import::mount(state, dark, &mut layer);
    } else if super::navigator::folder_live::blocks_keys(state) {
        super::navigator::folder_live::mount(state, dark, &mut layer);
    } else if super::navigation::saved_object_filter::blocks_keys(state) {
        super::navigation::saved_object_filter::mount(state, dark, &mut layer);
    } else if attach_open {
        super::dashboard::native_attach::mount(state, dark, &mut layer);
    } else if super::dashboard::native_delete::mount(state, dark, &mut layer) {
        // Dashboard confirmations use the root overlay just like React's portal.
    } else if state.navigator_value_search_is_current() {
        super::navigator::native_value_search::mount(state, dark, &mut layer);
    } else if state.global_query_history_active() {
        crate::global_query_history_state::mount(state, dark, &mut layer);
    } else if state.native_object_search_is_current() {
        super::navigator::native_object_search::mount(state, dark, &mut layer);
    } else {
        super::navigation::connection_menu::mount(state, dark, &mut layer);
        super::navigation::object_structure::mount(state, dark, &mut layer);
        super::navigator::native_objects::mount_menu(state, dark, &mut layer);
        super::navigator::native_monitor::mount(state, dark, &mut layer);
        super::navigator::native_batch_export::mount(state, dark, &mut layer);
        crate::app::query_favorite::mount(state, dark, &mut layer);
        // Prompt cards scroll inside Settings; the reset dialog must not.
        crate::views::prompts_live::mount_reset_confirmation(state, dark, &mut layer);
        super::settings::behavior_live::mount(state, dark, &mut layer);
        super::settings::snippet_add_live::mount(state, dark, &mut layer);
        crate::snippets_state::mount_snippet_delete_confirmation(state, dark, &mut layer);
    }
    if let Some(plan) = state.active_cell_preview() {
        use crate::views::pending_plan_dialog::{self, PendingPlanAction, PendingPlanActionFn};
        let action: Option<PendingPlanActionFn<AppState>> = Some(std::rc::Rc::new(|state, action| {
            match action {
                PendingPlanAction::Close => state.close_cell_preview(),
                PendingPlanAction::Commit => state.commit_cell_preview(),
            }
        }));
        pending_plan_dialog::build_with_commit(Some(plan), true, &action, dark, &mut layer);
    }
    // T012: the write-proposal host renders at the app root in React
    // (`App.tsx:104`), above every page and beside the dialogs — its own
    // layer entries land after them, as the receipt / audit toasts do.
    AiWriteProposalHost::<AppState>::new(&state.ai_write_proposal)
        .host_mut(|state: &mut AppState| &mut state.ai_write_proposal)
        .build(dark, &mut layer);
    layer
}

/// Stable accent hue per engine id (aligned with connections home badges).
fn engine_hue(engine: &str) -> f32 {
    match engine.to_ascii_lowercase().as_str() {
        "postgres" | "postgresql" | "pg" => 256.0,
        "sqlite" | "sqlite3" => 152.0,
        "mysql" | "mariadb" => 58.0,
        "mongodb" | "mongo" => 152.0,
        "redis" => 25.0,
        "sqlserver" | "mssql" => 220.0,
        "clickhouse" => 300.0,
        "duckdb" => 80.0,
        _ => {
            let mut hash: u64 = 0xcbf29ce484222325;
            for byte in engine.as_bytes() {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x100000001b3);
            }
            (hash % 360) as f32
        }
    }
}

/// Engine badge icon (colored rounded badge + monogram) for driver list.
fn engine_badge_icon(engine: &str, size: f32, dark: bool) -> El {
    let hue = engine_hue(engine);
    let fill = palette::engine_badge_fill(dark, hue);
    let initial = engine
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    row()
        .size(size, size)
        .radius(size * 0.28)
        .center()
        .fill(fill)
        .child(
            text(initial)
                .font(TextStyle::new(size * 0.46, 700.0))
                .color(palette::badge_ink(dark)),
        )
}

/// The workflow page's confirm dialog (T145) — React's `useConfirmDialog`
/// portal over the wapps remove pattern: the warning glyph leads the
/// message, Cancel resolves the ask false, Confirm resolves it true (the
/// danger variant — the ask's warning kind), and the header close and Escape
/// are the cancel answer.
const WORKFLOW_CONFIRM_CANCEL: &str = "workflow-confirm-dialog-cancel";
const WORKFLOW_CONFIRM_SUBMIT: &str = "workflow-confirm-dialog-confirm";

fn history_clear_surface(state: &AppState) -> Option<&super::workflow::compact_history::HistorySurface> {
    use crate::views::workflow_page::WorkflowConfirmKind;

    match &state.workflow_confirm_request.as_ref()?.kind {
        WorkflowConfirmKind::ClearHistory(surface) => Some(surface),
        _ => None,
    }
}

fn owns_workflow_history_clear(state: &AppState, epoch: u64) -> bool {
    state.workflow_confirm_epoch == epoch
        && history_clear_surface(state).is_some_and(|surface| surface.is_current(state))
}

fn answer_workflow_history_clear(state: &mut AppState, epoch: u64, submit: bool, tx: &mut rune::Tx) {
    let Some(surface) = history_clear_surface(state)
        .filter(|surface| state.workflow_confirm_epoch == epoch && surface.is_current(state))
        .cloned()
    else {
        return;
    };
    let confirming_from_focus = tx.by_keys() && tx.focused() == Some(WORKFLOW_CONFIRM_SUBMIT);
    state.answer_workflow_confirm(submit);
    // A successful clear removes the opener. Keep keyboard focus on
    // the active surface's history tab; dismissal can restore the opener.
    if submit && confirming_from_focus {
        if let Some(target) = surface.cleared_focus_target(state) {
            tx.focus(target, tx.focus_visible());
        }
    }
}

fn workflow_confirm_footer(state: &AppState, k: &rune_kit::Kit, submit: bool) -> El {
    let key = if submit { WORKFLOW_CONFIRM_SUBMIT } else { WORKFLOW_CONFIRM_CANCEL };
    let (label, variant) = if submit {
        (t("common.confirm"), ButtonVariant::Danger)
    } else {
        (t("common.cancel"), ButtonVariant::Ghost)
    };
    let footer = Button::new(label).variant(variant).control_size(ControlSize::Large);
    let epoch = state.workflow_confirm_epoch;
    if history_clear_surface(state).is_none() {
        return footer.on_press(move |s: &mut AppState| s.answer_workflow_confirm(submit))
            .build(k).key(key);
    }
    let danger;
    let button_kit = if submit {
        danger = crate::ui::kit::solid_danger(k);
        &danger
    } else {
        k
    };
    footer
        .label_with(move |_, ink| text(label).font(TextStyle::new(12.0, 600.0).lh(16.0)).color(ink))
        .on_press_tx(move |s: &mut AppState, tx| answer_workflow_history_clear(s, epoch, submit, tx))
        .build(button_kit).h(32.0).px(12.0).key(key)
        .on_key(move |s: &mut AppState, event, tx| {
            if event.key != rune::Key::Enter
                || event.mods != rune::Mods::default()
                || tx.focused() != Some(key)
                || !owns_workflow_history_clear(s, epoch)
            {
                return false;
            }
            if !tx.key_repeat() {
                answer_workflow_history_clear(s, epoch, submit, tx);
            }
            true
        })
}

fn workflow_confirm_dialog(state: &AppState, dark: bool) -> Dialog {
    // The ask is always present while the dialog is mounted (the modal layer
    // checks); a missing ask keeps an empty message out of the tree anyway.
    let clear_history = history_clear_surface(state).is_some();
    let (title, message) = if clear_history {
        (t("workflows.history.clear").to_owned(), t("workflows.history.clearConfirm").to_owned())
    } else {
        state.workflow_confirm_request.as_ref()
            .map(|request| (request.title.clone(), request.message.clone()))
            .unwrap_or_else(|| (t("workflows.delete").to_owned(), String::new()))
    };
    let k = kit(dark);
    let dialog = Dialog::new("workflow-confirm-dialog", title)
        .open(true)
        .open_epoch(state.workflow_confirm_epoch)
        .width(if clear_history { 512.0 } else { 448.0 })
        .fit()
        .body_max_height(448.0)
        .child(
            row()
                .key("workflow-confirm-dialog-message-row")
                .w_full()
                .items_start()
                .gap(12.0)
                .child(
                    // React: `kind === 'warning'` — the amber glyph leads the
                    // message (both of the page's asks are warning asks).
                    icon(&crate::icons::ICON_ALERT_TRIANGLE, 20.0)
                        .key("workflow-confirm-dialog-warning")
                        .mt(2.0)
                        .color(k.c.warning.fg),
                )
                .child(
                    text(message)
                        .key("workflow-confirm-dialog-message")
                        .font(k.ty.body)
                        .color(k.c.text_muted)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0)
                        .selectable(true),
                ),
        )
        .footer(workflow_confirm_footer(state, k, false))
        .footer(workflow_confirm_footer(state, k, true));
    let dialog = if clear_history {
        dialog.header_pad((20.0, 18.0)).footer_height(58.0).footer_pad((21.0, 12.0))
    } else {
        dialog
    };
    let epoch = state.workflow_confirm_epoch;
    if owns_workflow_history_clear(state, epoch) {
        // Keep all three dismiss inputs on the same owned cancel path:
        // pointer X, focused Enter on X, and the existing modal Escape.
        dialog.on_close_tx_with_focused_enter(move |state: &mut AppState, tx| {
            answer_workflow_history_clear(state, epoch, false, tx);
        })
    } else {
        dialog.on_close(|state: &mut AppState| state.answer_workflow_confirm(false))
    }
}

/// Import dialog (React ConnectionShareDialog, import/file mode layout).
fn import_dialog(state: &AppState, theme: tok::Theme, dark: bool) -> Dialog {
    Dialog::new("import-dialog", t("common.importConnections"))
        .open(true)
        .open_epoch(state.import_dialog_epoch)
        .width(520.0)
        .fit()
        // React caps the body at 70vh (571.2 at the 1440x816 default window).
        // A view gets no viewport from `rune::Cx` (only `Runtime` has it), so
        // this keeps the pre-port figure for the 640pt minimum window: 448
        // leaves header + body + footer under the 560 the panel used to cap
        // and inside 640. A taller window gets React's content height; a body
        // past the cap scrolls.
        .body_max_height(448.0)
        .body_pad((20.0, 20.0))
        .child(connections::import_dialog_body(state, theme, dark))
        .footer(
            Button::new(t("common.cancel"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::ExtraLarge)
                .on_press(|state: &mut AppState| state.close_import_dialog())
                .build(kit(dark))
                .key("dialog-cancel"),
        )
        .footer(
            Button::new(t(if state.import_file.is_some() {
                "connShare.importAction"
            } else {
                "connShare.chooseImportFile"
            }))
                .variant(ButtonVariant::Contrast)
                .control_size(ControlSize::ExtraLarge)
                .on_press_tx(|state: &mut AppState, tx: &mut rune::Tx| {
                    if state.import_file.is_some() {
                        state.submit_connections_import();
                    } else {
                        connections::import_press(state, tx);
                    }
                })
                .build(kit(dark))
                .key("import-confirm"),
        )
        .on_close(|state: &mut AppState| state.close_import_dialog())
}

/// New-connection dialog (React-aligned: left type sidebar, then the form and
/// the always-visible action row below it).
fn connection_dialog(state: &AppState, theme: tok::Theme, dark: bool) -> Dialog {
    Dialog::new("connection-dialog", t("common.newConnection"))
        .open(true)
        .open_epoch(state.connection_dialog_epoch)
        .width(920.0)
        .fill_height()
        .max_height(680.0)
        .header_pad((24.0, 16.0))
        .body_pad((24.0, 24.0))
        .footer_pad((24.0, 12.0))
        .footer_height(64.0)
        .sidebar(connection_type_sidebar(state, theme, dark))
        .child(connections::connection_form_fields(state, theme, dark))
        .footer(
            Button::new(t("newConn.testConnection"))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::ExtraLarge)
                .on_press(AppState::test_connection_form)
                .build(kit(dark))
                .key("connection-test"),
        )
        .footer(
            Button::new(t("common.cancel"))
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::ExtraLarge)
                .on_press(|state: &mut AppState| state.close_connection_dialog())
                .build(kit(dark))
                .key("dialog-cancel"),
        )
        .footer(
            Button::new(t("common.save"))
                .variant(ButtonVariant::Contrast)
                .control_size(ControlSize::ExtraLarge)
                .on_press(|state: &mut AppState| state.save_connection_form())
                .build(kit(dark))
                .key("connection-save"),
        )
        .on_close(|state: &mut AppState| state.close_connection_dialog())
}

/// Left sidebar: database type/engine picker (React-aligned structure).
fn connection_type_sidebar(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let mut list = col().w_full().gap(2.0).px(8.0).py(8.0);
    let current = state.connection_engine.text.trim().to_ascii_lowercase();
    let mut engines = state.desktop.available_engines();
    if engines.is_empty() {
        engines = vec![
            "postgresql".to_owned(),
            "mysql".to_owned(),
            "sqlite".to_owned(),
            "redis".to_owned(),
            "mongodb".to_owned(),
        ];
    }

    let query = state.connection_driver_query.text.trim().to_lowercase();
    let mut matched = false;
    for engine in engines {
        let label = super::connections_home::engine_label(&engine);
        if !engine.to_lowercase().contains(&query) && !label.to_lowercase().contains(&query) {
            continue;
        }
        matched = true;
        let is_selected = if current.is_empty() {
            engine.eq_ignore_ascii_case("postgresql")
        } else {
            current == engine.to_ascii_lowercase()
        };
        let eng = engine.clone();
        let row_bg = if is_selected { theme.hover } else { Color::TRANSPARENT };
        list = list.child(
            row()
                .key(format!("connection-engine-option-{}", engine))
                .w_full()
                .h(36.0)
                .px(10.0)
                .gap(10.0)
                .center_y()
                .radius(8.0)
                .fill(row_bg)
                .hover(theme.hover)
                .on_press(move |state: &mut AppState| state.select_connection_form_engine(&eng))
                .child(engine_badge_icon(&engine, 20.0, dark))
                .child(
                    text(label)
                        .font(type_::LABEL)
                        .color(if is_selected { theme.text } else { theme.text_secondary })
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                ),
        );
    }

    if !matched {
        list = list.child(
            text(t("newConn.noDriversMatch"))
                .key("new-conn-no-drivers")
                .font(type_::LABEL)
                .color(theme.text_secondary),
        );
    }
    let search = crate::ui::field::TextField::new("new-conn-driver-search", &state.connection_driver_query)
        .height(32.0)
        .pad_x(8.0)
        .placeholder(t("newConn.searchDrivers"))
        .label(t("newConn.searchDrivers"))
        .on_edit(|state: &mut AppState| &mut state.connection_driver_query)
        .build(dark);
    col()
        .w(220.0)
        .h_full()
        .border(1.0, theme.separator)
        .fill(theme.bg)
        .child(
            col()
                .w_full()
                .px(12.0)
                .py(12.0)
                .gap(8.0)
                .border(1.0, theme.separator)
                .child(text(t("newConn.selectDbType")).font(type_::LABEL).color(theme.text))
                .child(search),
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(list),
        )
}
