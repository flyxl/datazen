use crate::i18n::t;
use crate::icons::{
    ICON_HISTORY, ICON_PENCIL, ICON_PLAY, ICON_SPARKLES, ICON_WAND_SPARKLES, ICON_X,
};
use crate::state_def::AppState;
use crate::ui::button::{self, KeyedButton};
use crate::ui::field::TextField;
use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone};
use crate::views::workflow::page_model::{
    WorkflowPanel, WorkflowRunPanel, WorkflowSideTab, WorkflowVariableItem,
};
use rune::{col, el, icon, row, text, Color, El, TextEdit, TextStyle};
use rune_kit::{ButtonVariant, Kit};

/// The variables row's `px-4 py-3` and the `mb-3` between it and the fields.
const VARIABLES_PAD_X: f32 = 16.0;
const VARIABLES_PAD_Y: f32 = 12.0;
const VARIABLES_GAP: f32 = 12.0;
/// React's `h-7` variable input.
const VARIABLE_INPUT_H: f32 = 28.0;

/// React's `panelTabLabel(panel, labels)`: the ai-create/create labels, the
/// edit tab's draft-name read (the draft lives in the app-level slot this
/// build backs it with), and the run/history clocks. The T223 port
/// (`workflow_panel_guards.rs`) owns the ladder; this caller builds the
/// labels bag from `t()` and passes the app-level draft's name.
pub fn panel_tab_label(state: &AppState, panel: &WorkflowPanel) -> String {
    let labels = super::super::workflow_panel_guards::PanelTabLabels {
        ai_create: t("workflows.aiCreate.title").to_owned(),
        edit: t("workflows.edit").to_owned(),
        create: t("workflows.create").to_owned(),
    };
    let draft_name = state
        .workflow_edit_snapshots
        .get(panel.id())
        .map_or(&state.workflow_draft.name.text, |snapshot| {
            &snapshot.draft.name.text
        });
    super::super::workflow_panel_guards::panel_tab_label(panel, &labels, draft_name.as_str())
}

/// The panel tab bar — one tab per open panel (the kind's glyph, the label,
/// the ✓/✗ status mark, the executing spinner, the close X).
pub(super) fn panel_tab_bar(state: &AppState, k: &Kit, dark: bool) -> El {
    let bar = crate::ui::layout::full_row("workflow-panel-tabs")
        // Chromium: y=81..114 at 1440×900. Include the bottom edge;
        // leave the tab underline inside the band, not in a new row.
        .h(33.0)
        .shrink()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .fill(k.c.surface_weak);
    let mut tabs = row().h_full();
    for panel in &state.workflow_panels {
        tabs = tabs.child(panel_tab(state, panel, k, dark));
    }
    bar.child(
        row()
            .key("workflow-panel-tabs-scroll")
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .scroll_x()
            .child(tabs),
    )
}

/// One panel tab (React's tab `div` + its close button).
fn panel_tab(state: &AppState, panel: &WorkflowPanel, k: &Kit, dark: bool) -> El {
    let panel_id = panel.id().to_owned();
    let is_active = state.workflow_active_panel.as_deref() == Some(panel.id());
    let (glyph, glyph_ink) = match panel {
        WorkflowPanel::AiCreate { .. } => (&ICON_SPARKLES, Some(k.c.text_accent)),
        WorkflowPanel::Edit(_) => (&ICON_PENCIL, None),
        WorkflowPanel::Run(_) => (&ICON_WAND_SPARKLES, None),
        WorkflowPanel::History(_) => (&ICON_HISTORY, None),
    };
    let status = panel.execution_result().map(|result| result.success);
    let executing = matches!(panel, WorkflowPanel::Run(run) if run.is_executing);

    let label = panel_tab_label(state, panel);
    let mut tab_button =
        crate::ui::layout::control_group(format!("workflow-tab-{}", panel.id()), 6.0)
            .role("button")
            .label(label.clone())
            .focusable(true)
            .on_press(move |state: &mut AppState| state.select_workflow_panel(&panel_id))
            .child(icon(glyph, 14.0).color(glyph_ink.unwrap_or(k.c.text_muted)))
            .child(
                text(label)
                    .key(format!("workflow-tab-{}-label", panel.id()))
                    .font(k.ty.text_xsmall)
                    .color(if is_active {
                        k.c.text_base
                    } else {
                        k.c.text_muted
                    })
                    .max_w(140.0)
                    .shrink()
                    .truncate(),
            );
    if let Some(success) = status {
        let (mark, ink) = if success {
            ("✓", k.c.success.fg)
        } else {
            ("✗", k.c.danger.fg)
        };
        tab_button = tab_button.child(
            text(mark.to_owned())
                .key(format!("workflow-tab-{}-status", panel.id()))
                .font(TextStyle {
                    size: 10.0,
                    line_height: 13.0,
                    ..k.ty.text_xsmall
                })
                .color(ink)
                .shrink(),
        );
    }
    if executing {
        tab_button = tab_button.child(
            Spinner::new(format!("workflow-tab-{}-spinner", panel.id()))
                .size(SpinnerSize::Sm)
                .tone(SpinnerTone::Accent)
                .build(dark),
        );
    }

    let close_key = format!("workflow-tab-{}-close", panel.id());
    let focus_tab_key = format!("workflow-tab-{}", panel.id());
    let close_id = panel.id().to_owned();
    let is_final_archive = |state: &AppState, id: &str| {
        cfg!(not(target_arch = "wasm32"))
            && state.active == crate::Section::Workflows
            && state.workflow_side_tab == WorkflowSideTab::History
            && state.workflow_active_panel.as_deref() == Some(id)
            && matches!(state.workflow_panels.as_slice(),
                [WorkflowPanel::History(current)] if current.id == id)
            && state.workflow_confirm_request.is_none()
            && state.workflow_context_menu.is_none()
            && state.workflow_chart_export_open.is_empty()
            && !state.workflow_add_dashboard.dialog.open
            && !state.connection_dialog_open
            && !state.import_dialog_open
            && state.connection_rename.is_none()
            && !crate::app::workspace_fallback_keys_blocked(state)
            && state.ai_write_proposal.current().is_none()
    };
    let mut close = crate::ui::button::action(close_key.clone(), t("common.close"))
        .padding(2.0)
        .radius(crate::ui::BUTTON_RADIUS)
        .hover(k.c.hover)
        .child(icon(&ICON_X, 12.0).color(k.c.text_faint));
    if is_final_archive(state, &close_id) {
        // Match the close X's prevented pointer-down focus transfer in React.
        // Existing input/rail/History focus survives when its node survives.
        close = close.keeps_text_selection();
    }
    let close = close.on_press_tx(move |state: &mut AppState, tx: &mut rune::Tx| {
        let restore = !tx.by_keys()
            && tx.button() == rune::PointerButton::Primary
            && is_final_archive(state, &close_id)
            && tx
                .focused()
                .is_none_or(|key| key == close_key || key == focus_tab_key);
        state.close_workflow_panel(&close_id);
        if restore
            && state.active == crate::Section::Workflows
            && state.workflow_side_tab == WorkflowSideTab::History
            && state.workflow_panels.is_empty()
            && state.workflow_active_panel.is_none()
        {
            tx.return_focus(format!("rail-{}", crate::Section::Workflows.key()), false);
        }
    });

    col()
        .key(format!("workflow-tab-cell-{}", panel.id()))
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
        .child(
            row()
                .h(31.0)
                .px(12.0)
                .items_center()
                .gap(6.0)
                .child(tab_button)
                .child(close),
        )
        // The active tab's accent underline.
        .child(
            el().key(format!("workflow-tab-{}-underline", panel.id()))
                .h(2.0)
                .w_full()
                .fill(if is_active {
                    k.c.bg_accent
                } else {
                    Color::TRANSPARENT
                }),
        )
}

pub(super) fn variables_row(
    state: &AppState,
    run: &WorkflowRunPanel,
    k: &Kit,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let executing = run.is_executing;
    let success = run.result.as_ref().is_some_and(|result| result.success);

    let mut body = crate::ui::layout::full_column("workflow-variables")
        .shrink()
        .px(VARIABLES_PAD_X)
        .py(VARIABLES_PAD_Y)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .fill(k.c.page);

    if !run.variables.is_empty() {
        let mut fields = crate::ui::layout::full_row("workflow-variables-fields")
            .mb(VARIABLES_GAP)
            .gap(VARIABLES_GAP)
            .flex_wrap()
            .items_end();
        for (variable, edit) in &run.variables {
            fields = fields.child(variable_field(
                state, &run.id, variable, edit, k, dark, layer,
            ));
        }
        body = body.child(fields);
    }

    let execute = button::regular(
        if executing {
            t("workflows.executing").to_owned()
        } else {
            t("workflows.execute").to_owned()
        },
        ButtonVariant::Submit,
    )
    .icon(&ICON_PLAY)
    .disabled(executing)
    .on_press(|state: &mut AppState| state.execute_active_workflow())
    .build_keyed(k, "workflow-execute-button")
    .h(32.0);
    // Use compact intrinsic-width controls. They sit on the same line when
    // space permits (React's inline buttons) and wrap on narrow workspaces.
    let mut actions = crate::ui::layout::full_row("workflow-run-actions")
        .shrink()
        .gap(8.0)
        .items_center()
        .flex_wrap()
        .child(execute);
    if success {
        actions = actions.child(
            button::regular(
                t("workflows.addToDashboard").to_owned(),
                ButtonVariant::Ghost,
            )
            .on_press(|state: &mut AppState| state.open_add_to_dashboard())
            .build_keyed(k, "workflow-add-to-dashboard")
            .h(32.0),
        );
    }
    body.child(actions)
}

/// One variable input — the label row (name, the required mark, the
/// description) and the field: a connection-type variable selects the saved
/// connections, the rest are text inputs bound into the variables map.
fn variable_field(
    state: &AppState,
    panel_id: &str,
    variable: &WorkflowVariableItem,
    edit: &TextEdit,
    k: &Kit,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let name = variable.name.clone();
    let panel_id = panel_id.to_owned();
    let mut label = row().items_center().gap(2.0);
    label = label.child(
        text(variable.name.clone())
            .key(format!("workflow-variable-{}-label", variable.name))
            .font(TextStyle {
                size: 11.0,
                line_height: 14.0,
                ..k.ty.text_xsmall
            })
            .color(k.c.text_faint),
    );
    if variable.required {
        label = label.child(
            text("*".to_owned())
                .key(format!("workflow-variable-{}-required", variable.name))
                .color(k.c.danger.fg),
        );
    }
    if let Some(description) = variable.description.as_deref().filter(|d| !d.is_empty()) {
        label = label.child(
            text(format!("({description})"))
                .font(TextStyle {
                    size: 11.0,
                    line_height: 14.0,
                    ..k.ty.text_xsmall
                })
                .color(k.c.text_faint),
        );
    }
    let input = if variable.var_type == "connection" {
        // The connection variable's Select — the same listbox pattern the
        // form's connection select takes; the open state rides the page's
        // own list (`workflow_variable_select`), one open at a time.
        let (labels, values): (Vec<_>, Vec<_>) = std::iter::once((String::new(), String::new()))
            .chain(
                state
                    .workflow_form_connections
                    .iter()
                    .map(|conn| (conn.name.clone(), conn.id.clone())),
            )
            .unzip();
        let chosen = state
            .workflow_form_connections
            .iter()
            .find(|conn| conn.id == edit.text)
            .map(|conn| conn.name.as_str());
        let select_name = variable.name.clone();
        crate::ui::select::Select::new(format!("workflow-variable-{}", variable.name), &labels)
            .values(&values)
            .current(chosen)
            .label(variable.name.clone())
            .open(state.workflow_variable_select.as_deref() == Some(variable.name.as_str()))
            .on_toggle(move |state: &mut AppState| {
                state.workflow_variable_select =
                    if state.workflow_variable_select.as_deref() == Some(select_name.as_str()) {
                        None
                    } else {
                        Some(select_name.clone())
                    };
            })
            .on_close(|state: &mut AppState| state.workflow_variable_select = None)
            .on_choose(move |state: &mut AppState, value: &str, _: &mut rune::Tx| {
                *state.edit_workflow_variable(&panel_id, &name) = TextEdit::new(value.to_owned());
                state.workflow_variable_select = None;
            })
            .build(k, layer)
    } else {
        TextField::new(format!("workflow-variable-{}", variable.name), edit)
            .height(VARIABLE_INPUT_H)
            .placeholder(variable.description.clone().unwrap_or_default())
            .on_edit(move |state: &mut AppState| state.edit_workflow_variable(&panel_id, &name))
            .build(dark)
    };
    col()
        .key(format!("workflow-variable-cell-{}", variable.name))
        .grow(1.0)
        .min_w(160.0)
        .max_w(260.0)
        .gap(2.0)
        .child(label)
        .child(input)
}
