use crate::icons::{
    ICON_HISTORY, ICON_PENCIL, ICON_PLAY, ICON_SPARKLES, ICON_WAND_SPARKLES, ICON_X,
};
use crate::state_def::AppState;
use crate::support::formatters::parse_zoned_instant;
use crate::ui::prelude::*;
use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone};
use crate::views::workflow::page_model::{
    WorkflowPanel, WorkflowRunPanel, WorkflowSideTab, WorkflowVariableItem,
};
use datazen_ui_api::NativeWorkflowRunScope;
use rune::{el, Color, TextEdit};
use std::rc::Rc;

/// The variables row's `px-4 py-3` and the `mb-3` between it and the fields.
const VARIABLES_PAD_X: f32 = 16.0;
const VARIABLES_PAD_Y: f32 = 12.0;
const VARIABLES_GAP: f32 = 12.0;
/// React's `h-7` variable input.
const VARIABLE_INPUT_H: f32 = 28.0;

/// Borrow the selected label until the tab takes ownership for display.
pub fn panel_tab_label(panel: &WorkflowPanel) -> String {
    match panel {
        WorkflowPanel::AiCreate { .. } => t("workflows.aiCreate.title"),
        WorkflowPanel::Edit(edit) if edit.editing_id().is_none() => t("workflows.create"),
        WorkflowPanel::Edit(edit) if edit.document.draft.name.text.is_empty() => t("workflows.edit"),
        WorkflowPanel::Edit(edit) => &edit.document.draft.name.text,
        WorkflowPanel::Run(run) => return timed_tab_label(&run.workflow_name, &run.started_at),
        WorkflowPanel::History(history) => {
            return timed_tab_label(&history.workflow_name, &history.created_at);
        }
    }
    .to_owned()
}

fn timed_tab_label(name: &str, iso: &str) -> String {
    match parse_zoned_instant(iso).and_then(chrono::DateTime::from_timestamp_millis) {
        Some(instant) => format!("{name} {}", instant.with_timezone(&chrono::Local).format("%H:%M")),
        None => format!("{name} {iso}"),
    }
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
            .flex_width()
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
    let executing = state.workflow_panel_is_running(panel.id());

    let label = panel_tab_label(panel);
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
    tab_button.push_if(executing, || {
        Spinner::new(format!("workflow-tab-{}-spinner", panel.id()))
            .size(SpinnerSize::Sm)
            .tone(SpinnerTone::Accent)
            .build(dark)
    });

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
            && !state.workflow_chart_steps.values().any(|view| view.export_open)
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
    let close = close.on_press(move |state: &mut AppState, tx: &mut rune::Tx| {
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
    let executing = state.workflow_panel_is_running(&run.id);
    let inventory_only = state.desktop.workflow_inventory_only();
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
        let owner = WorkflowVariableOwner::Page(run.id.clone());
        for (variable, edit) in &run.variables {
            fields = fields.child(variable_field(
                state, &owner, variable, edit, k, dark, layer,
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
    .disabled(executing || inventory_only)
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
    if success && !inventory_only {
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

#[derive(Clone)]
pub(crate) enum WorkflowVariableOwner {
    Page(String),
    Compact(Rc<NativeWorkflowRunScope>),
}

impl WorkflowVariableOwner {
    fn open<'a>(&self, state: &'a AppState) -> Option<&'a str> {
        match self {
            Self::Page(_) => state.workflow_variable_select.as_deref(),
            Self::Compact(owner) => state.compact_variable_select(owner),
        }
    }

    fn set_open(&self, state: &mut AppState, name: Option<String>) {
        match self {
            Self::Page(_) => state.workflow_variable_select = name,
            Self::Compact(owner) => state.set_compact_variable_select(owner, name),
        }
    }

    fn edit<'a>(&self, state: &'a mut AppState, name: &str) -> &'a mut TextEdit {
        match self {
            Self::Page(panel) => state.edit_workflow_variable(panel, name),
            Self::Compact(owner) => state.edit_compact_run_variable(owner, name),
        }
    }
}

/// Both surfaces share one labelled variable editor and saved-connection picker.
pub(crate) fn variable_field(
    state: &AppState,
    owner: &WorkflowVariableOwner,
    variable: &WorkflowVariableItem,
    edit: &TextEdit,
    k: &Kit,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let compact = matches!(owner, WorkflowVariableOwner::Compact(_));
    let disabled = compact && state.workflow_run_is_pending();
    let prefix = if compact { "ai-workflow-variable" } else { "workflow-variable" };
    let name = &variable.name;
    let key = format!("{prefix}-{name}");
    let description = variable.description.as_deref().filter(|value| !value.is_empty());
    let title = if compact { description.unwrap_or(name) } else { name };
    let field_style = TextStyle { size: 11.0, line_height: 14.0, ..k.ty.text_xsmall };
    let mut label = row().items_center().gap(2.0).child(
        text(title).key(format!("{key}-label")).font(field_style).color(k.c.text_faint),
    );
    label.push_if(variable.required, || {
        text("*").key(format!("{key}-required")).color(k.c.danger.fg)
    });
    if !compact {
        label.push_some(description, |description| {
            text(format!("({description})")).font(field_style).color(k.c.text_faint)
        });
    }

    let edit_owner = owner.clone();
    let edit_name = name.clone();
    let input = if variable.var_type == "connection" {
        use crate::ui::select::Select;
        let selection = (!edit.text.is_empty()).then_some(edit.text.as_str());
        let select = if compact {
            label = label.child(text(format!("[{}]", t("workflows.form.varTypeConnection")))
                .font(field_style).color(k.c.text_accent));
            let choices = state.desktop_connections.iter().flatten().map(|p| (&p.id, &p.name));
            Select::with_choices(&key, t("common.selectConnection"), choices, selection)
        } else {
            let choices = state.workflow_form_connections.iter().map(|p| (&p.id, &p.name));
            Select::with_choices(&key, "", choices, selection)
        };
        let toggle_owner = owner.clone();
        let close_owner = owner.clone();
        let choose_owner = owner.clone();
        let toggle_name = name.clone();
        select
            .label(title)
            .disabled(disabled)
            .open(owner.open(state) == Some(name.as_str()))
            .on_toggle(move |state: &mut AppState| {
                let open = toggle_owner.open(state) != Some(toggle_name.as_str());
                toggle_owner.set_open(state, open.then(|| toggle_name.clone()));
            })
            .on_close(move |state: &mut AppState| close_owner.set_open(state, None))
            .on_choose(move |state: &mut AppState, value: &str, _: &mut rune::Tx| {
                *edit_owner.edit(state, &edit_name) = TextEdit::new(value.to_owned());
                choose_owner.set_open(state, None);
            })
            .build(k, layer)
    } else {
        let hint = if compact { name.as_str() } else { description.unwrap_or_default() };
        TextField::standard(key, edit)
            .height(VARIABLE_INPUT_H)
            .placeholder(hint)
            .label(title)
            .disabled(disabled)
            .on_edit(move |state: &mut AppState| edit_owner.edit(state, &edit_name))
            .build(dark)
    };
    let field = col().key(format!("{prefix}-cell-{name}")).gap(2.0).child(label).child(input);
    if compact {
        field.w_full()
    } else {
        field.grow(1.0).min_w(160.0).max_w(260.0)
    }
}
