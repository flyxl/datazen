
use crate::icons::ICON_WAND_SPARKLES;
use crate::splitter::{self, SplitAxis};
use crate::state_def::AppState;
use crate::ui::prelude::*;
use crate::views::workflow::step_result_utils::WorkflowExecutionResult;
use rune::tok;
use rune::Color;

mod detail;
mod editor;
mod panels;
#[path = "result_csv.rs"]
pub(crate) mod result_csv;
mod sidebar;
mod steps;

pub use super::page_model::*;
use detail::step_detail_view;
use editor::edit_pane;
pub use panels::panel_tab_label;
pub(crate) use panels::{variable_field, WorkflowVariableOwner};
use panels::{panel_tab_bar, variables_row};
use sidebar::{workflow_sidebar, workflow_toolbar};
use steps::{run_status_row, steps_bar};

const SIDEBAR_WIDTH_DEFAULT: u32 = 256;
const SIDEBAR_WIDTH_MIN: u32 = 180;
const SIDEBAR_WIDTH_MAX: u32 = 420;
const SIDEBAR_WIDTH_KEY: &str = "workflow-sidebar-width";
const SIDEBAR_HANDLE_KEY: &str = "splitter:workflow.sidebar";
const SIDEBAR_HANDLE_WIDTH: f32 = 4.0;

pub fn workflow_page(state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>) -> El {
    let _ = theme;
    let k = kit(dark);
    let sidebar_w = splitter::splitter_size(state, SIDEBAR_WIDTH_KEY, SIDEBAR_WIDTH_DEFAULT) as f32;
    let sidebar_resize = splitter::splitter_handle(
        state,
        SIDEBAR_WIDTH_KEY,
        SplitAxis::Vertical,
        SIDEBAR_WIDTH_MIN,
        SIDEBAR_WIDTH_MAX,
        SIDEBAR_WIDTH_DEFAULT,
    )
    .key(SIDEBAR_HANDLE_KEY)
    .w(SIDEBAR_HANDLE_WIDTH)
    .cursor(rune::Cursor::ResizeColumn)
    .fill(Color::TRANSPARENT)
    .hover(k.c.bg_accent.alpha(0.30));

    col()
        .key("workflow-workspace")
        .fill(k.c.page)
        .w_full()
        .flex_height()
        .child(workflow_toolbar(state, k))
        .child(
            crate::ui::layout::full_row("workflow-body")
                .flex_height()
                .child(workflow_sidebar(state, k, dark, sidebar_w, layer))
                .child(sidebar_resize)
                .child(workflow_main(state, k, dark, layer)),
        )
}


fn workflow_main(state: &AppState, k: &Kit, dark: bool, layer: &mut Vec<El>) -> El {
    let active = state.workflow.active_workflow_panel();
    let run = match active {
        Some(WorkflowPanel::Run(run))
            if state
                .workflow.workflow_list
                .iter()
                .any(|flow| flow.id == run.workflow_id) =>
        {
            Some(run)
        }
        _ => None,
    };
    let current_result = active.and_then(WorkflowPanel::execution_result);
    let mut main = col().key("workflow-main").flex_height().min_w(0.0);

    main.push_if(!state.workflow.workflow_panels.is_empty(), || {
        panel_tab_bar(state, k, dark)
    });
    main.push_some(run, |run| variables_row(state, run, k, dark, layer));
    if let Some(result) = current_result {
        main = main.child(run_status_row(state, result, k));
        main = main.child(steps_bar(state, result, k));
    }
    main.child(panel_content(
        state,
        active,
        run.is_some(),
        current_result,
        k,
        dark,
        layer,
    ))
}


fn panel_content(
    state: &AppState,
    active: Option<&WorkflowPanel>,
    has_current_workflow: bool,
    current_result: Option<&WorkflowExecutionResult>,
    k: &Kit,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let current_step = current_result
        .zip(state.workflow.workflow_active_step)
        .and_then(|(result, index)| result.steps.get(index));

    if matches!(active, Some(WorkflowPanel::AiCreate { .. })) {
        ai_create_pane(k)
    } else if let Some(WorkflowPanel::Edit(edit)) = active {
        edit_pane(state, edit, k, dark, layer)
    } else if let Some(step) = current_step {
        step_detail_view(state, step, k, dark, layer)
    } else if current_result.is_some() {
        select_step_sentence(k)
    } else if state.workflow.workflow_store_error.is_some() {
        store_error_pane(state, k)
    } else if active.is_some() {
        col().key("workflow-panel-empty").flex_height()
    } else if !has_current_workflow {
        empty_hint_pane(k)
    } else {
        select_step_sentence(k)
    }
}

fn select_step_sentence(k: &Kit) -> El {
    crate::ui::layout::vertical_pane("workflow-select-step")
        .center()
        .child(
            typography::faint_caption(k, t("workflows.selectStep").to_owned())
                .key("workflow-select-step-text"),
        )
}

fn store_error_pane(state: &AppState, k: &Kit) -> El {
    crate::ui::layout::vertical_pane("workflow-store-error")
        .center()
        .px(16.0)
        .child(
            typography::error_caption(k, state.workflow.workflow_store_error.as_deref().unwrap_or_default())
                .key("workflow-store-error-text")
                .selectable(true)
                .wrap_anywhere(),
        )
}

fn empty_hint_pane(k: &Kit) -> El {
    crate::ui::layout::vertical_pane("workflow-empty-hint")
        .center()
        .child(
            col()
                .items_center()
                .child(
                    icon(&ICON_WAND_SPARKLES, 48.0)
                        .key("workflow-empty-hint-icon")
                        .color(k.alpha(k.c.text_faint, 0.2)),
                )
                .child(
                    k.faint_text(t("workflows.emptyHint").to_owned(), k.ty.body)
                        .key("workflow-empty-hint-text")
                        .mt(12.0),
                ),
        )
}

fn ai_create_pane(k: &Kit) -> El {
    crate::ui::layout::vertical_pane("workflow-ai-create-panel")
        .center()
        .child(
            typography::faint_caption(
                k,
                "the AI workflow chat panel is not ported yet — components/ai (T334's family) \
                 will render it here"
                    .to_owned(),
            )
            .key("workflow-ai-create-panel-pending")
            .wrap()
            .max_w(420.0),
        )
}

#[cfg(test)]
mod query_step_comment_key_tests;
