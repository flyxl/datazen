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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state_def::NativeExplainState;
    use datazen_ui_api::{AdapterDelivery, ExplainResult, WorkspaceApi};
    use rune::{Env, Runtime};

    fn node(id: &str, children: Vec<datazen_ui_api::ExplainPlanNode>) -> datazen_ui_api::ExplainPlanNode {
        datazen_ui_api::ExplainPlanNode {
            id: id.into(),
            label: format!("{id} fixture node"),
            cost: Some(12.25),
            rows: Some(7),
            details: vec![],
            children,
        }
    }

    fn fixture(plan_tree: Option<datazen_ui_api::ExplainPlanNode>) -> (Runtime<AppState>, u32, u32) {
        let mut state = AppState::default();
        state.workspace.connect("local").expect("in-memory workspace");
        state.active = Section::Workspace;
        let first = state.open_query_tab("Plan owner").expect("first editor");
        let second = state.open_query_tab("Unrelated editor").expect("second editor");
        assert!(state.select_tab(first));
        let generation = 19;
        state.query_generation = generation;
        state.query_plan = Some(NativeExplainState {
            tab_id: first,
            generation,
            outcome: None,
            tree_overrides: Default::default(),
        });
        // Feed the same read-only delivery that the stock host gives the view.
        // This is synthetic: there is no driver, SQL execution, or credential.
        state.deliver_host_job(AdapterDelivery::QueryExplained {
            generation,
            result: Ok(ExplainResult {
                plan_text: "Raw plan fixture".into(),
                plan_json: None,
                plan_tree,
                total_cost: None,
                estimated_rows: None,
            }),
        });
        let mut rt = Runtime::new(
            state,
            crate::app::view,
            (1440.0, 900.0),
            Env { system_dark: false, scale: 1.0 },
        );
        rt.frame(0.0);
        rt.settle_all();
        (rt, first, second)
    }

    fn click(rt: &mut Runtime<AppState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is mounted"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
    }

    #[test]
    fn mounted_workspace_explain_tree_toggles_only_for_its_editor_and_keeps_raw_plan() {
        let (mut rt, first, second) = fixture(Some(node("root", vec![node("child", vec![])])));
        let root = "query-explain-tree-node-root";
        let child = "query-explain-tree-node-child-label";
        let raw = "query-explain-plan-line-0";
        for key in [raw, child, "query-explain-tree-node-root-cost", "query-explain-tree-node-root-rows"] {
            assert!(rt.find(key).is_some(), "{key} is mounted");
        }
        click(&mut rt, &format!("{root}-row"));
        assert!(rt.find(&format!("{root}-glyph-right")).is_some());
        assert!(rt.find(child).is_none());
        assert!(rt.find(raw).is_some());

        click(&mut rt, &format!("tab-{second}"));
        assert_eq!(rt.state.tabs.selected().map(|tab| tab.id), Some(second));
        assert!(rt.find(raw).is_none());
        assert!(rt.state.query_plan.is_some(), "switching tabs preserves the owner's plan");
        click(&mut rt, &format!("tab-{first}"));
        assert!(rt.find(raw).is_some());
        assert!(rt.find(child).is_none(), "the owner's collapse state was preserved");
        click(&mut rt, &format!("{root}-row"));
        assert!(rt.find(child).is_some());
        click(&mut rt, "query-explain-close");
        assert!(rt.find("query-explain-panel").is_none());
        assert_eq!(rt.state.tabs.tabs().len(), 2);
    }

    #[test]
    fn mounted_workspace_explain_preserves_text_only_fallback() {
        let (rt, _, _) = fixture(None);
        assert!(rt.find("query-explain-plan-line-0").is_some());
        assert!(rt.find("query-explain-tree").is_none());
    }
}
