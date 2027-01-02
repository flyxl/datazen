use std::rc::Rc;

use super::{AppState, ChartConfig};
use crate::components::chart::chart_canvas::ChartType;

#[test]
fn one_workflow_step_key_keeps_config_and_retires_transient_chart_state() {
    let mut state = AppState::default();
    state.set_workflow_step_chart("step-a", false);
    assert!(state.workflow.workflow_chart_steps.is_empty());

    state.set_workflow_step_chart("step-a", true);
    let (key, _) = state.workflow.workflow_chart_steps.get_key_value("step-a").unwrap();
    let first = Rc::clone(key);
    let view = state.workflow.workflow_chart_steps.get_mut("step-a").unwrap();
    view.config = Some(ChartConfig {
        chart_type: ChartType::Bar,
        show_values: true,
        ..ChartConfig::default()
    });
    view.expanded = true;
    view.split = true;
    view.export_open = true;
    state.set_workflow_step_chart("step-b", true);
    assert!(!state.workflow.workflow_chart_steps.get("step-b").unwrap().split);
    assert_eq!(state.workflow.workflow_chart_steps.len(), 2);

    state.set_workflow_step_chart("step-a", false);
    assert!(!state.workflow_step_is_chart("step-a"));
    assert!(state.workflow_step_is_chart("step-b"));
    state.set_workflow_step_chart("step-a", true);
    let (key, view) = state.workflow.workflow_chart_steps.get_key_value("step-a").unwrap();
    assert!(Rc::ptr_eq(key, &first), "rendering one step keeps the same key");
    assert!(view.chart && view.expanded && view.split && view.export_open);

    state.workflow.workflow_chart_steps.retain(|_, view| view.reset_presentation());
    let (key, view) = state.workflow.workflow_chart_steps.get_key_value("step-a").unwrap();
    assert!(Rc::ptr_eq(key, &first));
    assert!(!view.chart && !view.expanded && !view.split && !view.export_open);
    let config = view.config.as_ref().unwrap();
    assert_eq!(config.chart_type, ChartType::Bar);
    assert!(config.show_values);
    assert_eq!(state.workflow.workflow_chart_steps.len(), 1, "reset retires uncached steps");
}
