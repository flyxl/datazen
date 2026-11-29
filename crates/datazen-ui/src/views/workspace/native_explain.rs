//! Draw the received plan for the selected editor without replacing its result grid.
use super::{toolbar_button, AppState};
use crate::components::query::explain_plan_tree::{
    toggle_node, ExpandOverrides, ExplainPlanNode, ExplainPlanTree,
};
use crate::{i18n::t, types::Section};
use rune::tok::{self, type_};
use rune::{col, row, text, El};
use std::sync::OnceLock;

#[derive(Clone, Copy)]
struct PlanOwner {
    tab_id: u32,
    generation: u32,
}

impl PlanOwner {
    fn is_selected(self, state: &AppState) -> bool {
        state.active == Section::Workspace
            && state.tabs.selected().is_some_and(|tab| tab.id == self.tab_id)
            && state.query_plan.as_ref().is_some_and(|plan| {
                (plan.tab_id, plan.generation) == (self.tab_id, self.generation)
            })
    }
}

fn overrides(state: &AppState) -> &ExpandOverrides {
    static EMPTY: OnceLock<ExpandOverrides> = OnceLock::new();
    match state.query_plan.as_ref() {
        Some(plan) => &plan.tree_overrides,
        None => EMPTY.get_or_init(ExpandOverrides::new),
    }
}

fn view_node(node: &datazen_ui_api::ExplainPlanNode) -> ExplainPlanNode {
    ExplainPlanNode {
        id: node.id.clone(),
        label: node.label.clone(),
        cost: node.cost,
        rows: node.rows,
        details: node.details.iter()
            .map(|detail| (detail.key.clone(), detail.value.clone()))
            .collect(),
        children: node.children.iter().map(view_node).collect(),
    }
}

pub(super) fn panel(state: &AppState, theme: tok::Theme, dark: bool) -> Option<El> {
    let plan = state.query_plan.as_ref()?;
    let owner = PlanOwner { tab_id: plan.tab_id, generation: plan.generation };
    if !owner.is_selected(state) {
        return None;
    }
    let bar = row()
        .gap(8.0)
        .center_y()
        .child(
            text(t("explain.title"))
                .font(type_::LABEL)
                .color(theme.text),
        )
        .child(
            toolbar_button("query-explain-close", t("common.close"), theme)
                .on_press(move |state: &mut AppState| {
                    if owner.is_selected(state) {
                        state.query_plan = None;
                    }
                }),
        );
    let body = match &plan.outcome {
        None => text(t("common.loading"))
            .key("query-explain-loading")
            .color(theme.text_secondary),
        Some(Err(error)) => text(error.clone())
            .key("query-explain-error")
            .role("alert")
            .color(theme.text),
        Some(Ok(result)) => {
            let raw = col()
                .key("query-explain-plan")
                .w_full()
                .min_h(0.0)
                .h(110.0)
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .children(result.plan_text.lines().enumerate().map(|(i, line)| {
                    text(line.to_owned())
                        .key(format!("query-explain-plan-line-{i}"))
                        .font(type_::LABEL)
                        .color(theme.text)
                }));
            if let Some(node) = result.plan_tree.as_ref() {
                let tree = ExplainPlanTree::new(
                    Some(view_node(node)),
                    overrides,
                    move |state: &mut AppState, id| {
                        if !owner.is_selected(state) {
                            return;
                        }
                        if let Some(plan) = state.query_plan.as_mut() {
                            toggle_node(&mut plan.tree_overrides, id);
                        }
                    },
                )
                .key("query-explain-tree")
                .build(state, dark);
                col().w_full().min_h(0.0).gap(6.0).child(raw).child(tree)
            } else {
                raw
            }
        }
    };
    Some(
        col()
            .key("query-explain-panel")
            .role("region")
            .w_full()
            .gap(4.0)
            .child(bar)
            .child(body),
    )
}
