//! Mount the title button, feedback and selected editor drawer.
use super::*;

pub(crate) fn button(
    state: &AppState,
    board: &str,
    widget: &NativeDashboardWidgetIdentity,
    source: Source,
    k: &Kit,
) -> Option<El> {
    if !state.desktop.supports_native_dashboard_widget_title_edit() {
        return None;
    }
    let target = Target {
        board_id: board.to_owned(),
        widget_id: widget.id.clone(),
        workflow_id: widget.workflow_id.clone(),
        source,
    };
    let key = opener(&widget.id);
    let rendered = widget.title.clone();
    let shared_drawer = uses_shared_title_drawer(&target.source);
    let open = move |state: &mut AppState, tx: &mut Tx| {
        state.open_widget_title_edit(&target, &rendered, tx)
    };
    let button = if shared_drawer {
        super::super::chart_widget_tile::header_icon(
            k,
            &key,
            t("dashboard.editWidget"),
            &crate::icons::ICON_PENCIL,
        )
        .on_press(open.clone())
    } else {
        button::regular(
            t(
                if matches!(
                    &widget.source,
                    NativeDashboardWidgetSource::LegacyDefaultChart { .. }
                ) {
                    "dashboard.legacyReportRename"
                } else {
                    "dashboard.nativeWidgetEditTitle"
                },
            ),
            ButtonVariant::Ghost,
        )
        .on_press(open.clone())
        .build(k)
        .key(key.clone())
    };
    Some(focused_enter(button, key, open))
}

pub(crate) fn notice(state: &AppState, board: &str, k: &Kit) -> Option<El> {
    let (id, key) = state
        .native_dashboard_selection
        .widget_edit
        .feedback
        .as_ref()?;
    (id == board).then(|| native_overlay::edit_feedback(k, "dashboard-widget-title-feedback", key))
}

pub(crate) fn overlay(
    state: &AppState,
    board: &str,
    dark: bool,
    k: &Kit,
    layer: &mut Vec<El>,
) -> Option<El> {
    let edit = &state.native_dashboard_selection.widget_edit;
    if let Some(draft) = edit.pending.as_ref() {
        return pending_overlay(state, board, draft, dark, k);
    }
    if let Some(draft) = edit.creation.as_ref() {
        return create_overlay(state, board, draft, dark, k);
    }
    let draft = edit.draft.as_ref()?;
    if board != draft.target.board_id {
        return None;
    }
    let serial = edit.serial;
    if draft.settings.is_some() {
        report_settings::overlay(state, draft, serial, dark, k, layer);
        return None;
    }
    let save = move |state: &mut AppState, tx: &mut Tx| state.save_widget_title_edit(serial, tx);
    let cancel =
        move |state: &mut AppState, tx: &mut Tx| state.cancel_widget_title_edit(serial, tx);
    let field = TextField::standard(INPUT, &draft.title)
        .label(t("dashboard.widgetTitle"))
        .height(40.0)
        .text_style(rune::TextStyle::new(12.0, 500.0).mono())
        .on_edit(widget_input(serial, |edit| {
            let draft = edit.draft.as_mut()?;
            draft.invalid = false;
            Some(&mut draft.title)
        }))
        .on_key(move |state: &mut AppState, event, tx| {
            if !tx.by_keys()
                || event.mods != Mods::default()
                || !matches!(event.key, Key::Enter | Key::Escape)
            {
                return false;
            }
            if state
                .native_dashboard_selection
                .widget_edit
                .draft
                .as_ref()
                .is_some_and(|draft| draft.title.preedit().is_some())
            {
                return false;
            }
            if !tx.key_repeat() {
                if event.key == Key::Enter {
                    save(state, tx);
                } else {
                    cancel(state, tx);
                }
            }
            true
        })
        .build(dark)
        .w_full();
    let can_save = draft.can_save();
    let save_button = button::large(t("common.save"), ButtonVariant::Contrast)
        .disabled(!can_save)
        .on_press(save)
        .build(k)
        .h(32.0)
        .key(SAVE);
    let save_button = if can_save {
        focused_enter(save_button, SAVE.into(), save)
    } else {
        save_button
    };
    let cancel_button = button::large(t("common.cancel"), ButtonVariant::Ghost);
    let cancel_button = button::activated(cancel_button, k, CANCEL, cancel).h(32.0);
    let source = match &draft.target.source {
        Source::LegacyReport | Source::SavedSqlReport => "dashboard.legacyReportDisplayTitleOnly",
        Source::Projection { .. } => "dashboard.nativeReportManualWorkflow",
        Source::QueryChart { .. } => "dashboard.nativeWidgetTitleQuerySource",
        Source::WorkflowTable { .. } => "dashboard.nativeWidgetTitleWorkflowSource",
    };
    let label = t(if uses_shared_title_drawer(&draft.target.source) {
        "dashboard.editWidget"
    } else if matches!(&draft.target.source, Source::LegacyReport) {
        "dashboard.legacyReportRename"
    } else {
        "dashboard.nativeWidgetEditTitle"
    });
    if uses_shared_title_drawer(&draft.target.source) {
        return Some(edit_drawer::view(
            state,
            draft,
            serial,
            field,
            cancel_button,
            save_button,
            dark,
            k,
        ));
    }
    let pane = controls::panel(k, "dashboard-widget-title-panel", label, 420.0, cancel)
        .padding(16.0)
        .gap(12.0)
        .child(text(label).font(k.ty.body).color(k.c.text_base))
        .child(text(t(source)).color(k.c.text_muted).wrap())
        .children(draft.failure.map(|key| {
            text(t(key))
                .key("dashboard-widget-edit-error")
                .role("alert")
                .color(k.c.danger.fg)
                .wrap()
        }))
        .child(field)
        .children(
            draft
                .invalid
                .then(|| native_overlay::status(k, "dashboard.nativeWidgetTitleInvalid", true)),
        )
        .child(controls::action_row(cancel_button, save_button));
    Some(native_overlay::side_panel(k, pane).key("dashboard-widget-title-drawer"))
}

pub(super) fn uses_shared_title_drawer(source: &Source) -> bool {
    matches!(
        source,
        Source::SavedSqlReport | Source::QueryChart { .. } | Source::WorkflowTable { .. }
    )
}
