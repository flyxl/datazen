use crate::i18n::t;
use crate::icons::{ICON_ARROW_DOWN_UP, ICON_CLOCK};
use crate::state_def::AppState;
use crate::ui::layout;
use crate::ui::typography::styled_text;
use crate::views::workflow::page_model::{WorkflowPanel, WorkflowStepOrder};
use crate::views::workflow::step_result_utils::{
    StepExecutionResult, WorkflowExecutionResult, WorkflowStepStatus,
};
use rune::{icon, row, text, Color, El, TextStyle};
use rune_kit::Kit;

/// The short label the report toggle shows (React's `stepOrder.desc` / `asc`).
fn step_order_label(order: WorkflowStepOrder) -> &'static str {
    match order {
        WorkflowStepOrder::Asc => t("workflows.stepOrder.asc"),
        WorkflowStepOrder::Desc => t("workflows.stepOrder.desc"),
    }
}

/// The execution status row — React's `✓/✗ {totalTimeMs}ms` span and the
/// step-result order toggle (both React testids).
pub(super) fn run_status_row(state: &AppState, result: &WorkflowExecutionResult, k: &Kit) -> El {
    let (mark, ink) = if result.success {
        ("✓", k.c.success.fg)
    } else {
        ("✗", k.c.danger.fg)
    };
    layout::full_row("workflow-run-status-row")
        // React's compact action is 20.5pt high, with 8pt of band
        // padding and a bottom rule. Preserve that structural rhythm
        // independently of native glyph metrics.
        .min_h(30.0)
        .shrink()
        .items_center()
        .justify_between()
        .gap(8.0)
        .px(12.0)
        .py(4.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .fill(k.c.surface_weak)
        .child(
            styled_text(
                format!("{mark} {}ms", result.total_time_ms),
                k.ty.text_xsmall_medium,
                ink,
            )
            .key("workflow-run-status")
            .shrink(),
        )
        .child(
            crate::ui::button::hinted_action(
                "workflow-step-order-toggle",
                t("workflows.stepOrder.toggle"),
            )
            .min_h(20.5)
            .shrink()
            .items_center()
            .gap(4.0)
            .px(6.0)
            .py(2.0)
            .radius(crate::ui::BUTTON_RADIUS)
            .hover(k.alpha(k.c.layer_02, 0.5))
            .child(icon(&ICON_ARROW_DOWN_UP, 12.0).color(k.c.text_faint))
            .child(
                text(step_order_label(state.workflow_step_order()).to_owned())
                    .key("workflow-step-order-toggle-label")
                    .font(TextStyle {
                        size: 11.0,
                        line_height: 14.0,
                        ..k.ty.text_xsmall
                    })
                    .color(k.c.text_faint),
            )
            .on_press(|state: &mut AppState| state.toggle_workflow_step_order()),
        )
}

/// The steps sub-tab bar — one tab per step in the result order (React's
/// `stepIndices`), each with the status icon ladder and the `[{stepType}]`
/// chip.
pub(super) fn steps_bar(state: &AppState, result: &WorkflowExecutionResult, k: &Kit) -> El {
    let bar = layout::full_row("workflow-steps")
        .shrink()
        .items_center()
        .py(4.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .fill(k.c.surface_weak);
    let tabs = row().items_center().gap(4.0).px(12.0);
    let steps = result.steps.iter().enumerate();
    let append = |tabs: El, (index, step)| {
        tabs.child(step_tab(
            step,
            index,
            state.workflow_active_step == Some(index),
            state.workflow_active_panel.as_deref(),
            k,
        ))
    };
    let tabs = match state.workflow_step_order() {
        WorkflowStepOrder::Asc => steps.fold(tabs, append),
        WorkflowStepOrder::Desc => steps.rev().fold(tabs, append),
    };
    bar.child(
        row()
            .key("workflow-steps-scroll")
            .grow(1.0)
            .min_w(0.0)
            .scroll_x()
            .child(tabs),
    )
}

/// One step tab (React's `relative flex items-center gap-1 rounded px-2 py-1
/// text-[11px]` button; the active one accent-tinted).
fn step_tab(
    step: &StepExecutionResult,
    index: usize,
    active: bool,
    owner: Option<&str>,
    k: &Kit,
) -> El {
    let owner = owner.map(str::to_owned);
    let step_id = step.step_id.clone();
    let key = format!("workflow-step-{step_id}");
    let mut tab = crate::ui::button::action(key.clone(), step.step_id.clone())
        .shrink()
        .items_center()
        .gap(4.0)
        .px(8.0)
        .py(4.0)
        .radius(k.radius.sm)
        .fill(if active {
            k.alpha(k.c.bg_accent, 0.1)
        } else {
            Color::TRANSPARENT
        })
        .hover(if active {
            k.alpha(k.c.bg_accent, 0.1)
        } else {
            k.alpha(k.c.layer_02, 0.5)
        })
        .on_press(move |state: &mut AppState| state.set_workflow_active_step(index))
        .on_key(move |state: &mut AppState, event, tx| {
            if event.key != rune::Key::Enter
                || event.mods != rune::Mods::default()
                || !tx.by_keys()
                || tx.focused() != Some(key.as_str())
                || state.active != crate::Section::Workflows
                || owner.is_none()
                || state.workflow_active_panel != owner
                || !state
                    .active_workflow_panel()
                    .and_then(WorkflowPanel::execution_result)
                    .and_then(|result| result.steps.get(index))
                    .is_some_and(|step| step.step_id == step_id)
            {
                return false;
            }
            if !tx.key_repeat() && state.workflow_active_step != Some(index) {
                state.set_workflow_active_step(index);
            }
            true
        });
    tab = tab.child(step_status_mark(
        step,
        format!("workflow-step-{}-status", step.step_id),
        k,
    ));
    tab = tab.child(
        text(step.step_id.clone())
            .key(format!("workflow-step-{}-id", step.step_id))
            .font(TextStyle {
                size: 11.0,
                line_height: 14.0,
                ..k.ty.text_xsmall
            })
            .color(if active {
                k.c.text_accent
            } else {
                k.c.text_faint
            })
            .shrink(),
    );
    if let Some(step_type) = step.step_type.as_deref() {
        tab = tab.child(
            text(format!("[{step_type}]"))
                .key(format!("workflow-step-{}-type", step.step_id))
                .font(TextStyle {
                    size: 11.0,
                    line_height: 14.0,
                    ..k.ty.text_xsmall
                })
                .color(k.c.text_faint)
                .shrink(),
        );
    }
    tab
}

pub(super) fn step_status_mark(step: &StepExecutionResult, key: impl Into<String>, k: &Kit) -> El {
    let (mark, ink) = match step.status {
        WorkflowStepStatus::Success => (text("✓").font(k.ty.text_xsmall), k.c.success.fg),
        WorkflowStepStatus::Failed => (text("✗").font(k.ty.text_xsmall), k.c.danger.fg),
        WorkflowStepStatus::Skipped => {
            (icon(&crate::icons::ICON_SKIP_FORWARD, 12.0), k.c.warning.fg)
        }
        WorkflowStepStatus::TimedOut => (icon(&ICON_CLOCK, 12.0), k.c.danger.fg),
    };
    mark.key(key.into()).color(ink).shrink()
}
