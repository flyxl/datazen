//! Draw a received plan above a bounded output viewport without discarding retained results.
use super::{query_toolbar::toolbar_button, AppState};
use crate::components::query::explain_plan_tree::{
    toggle_node, ExpandOverrides, ExplainPlanNode, ExplainPlanTree,
};
use crate::{i18n::t, types::Section};
use rune::tok::{self, type_};
use rune::{col, row, text, El, ScrollSpec, Tx};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PlanOwner {
    tab_id: u32,
    generation: u32,
}

impl PlanOwner {
    fn is_selected(self, state: &AppState) -> bool {
        state.active == Section::Workspace
            && state
                .tabs
                .selected()
                .is_some_and(|tab| tab.id == self.tab_id)
            && state.query_plan.as_ref().is_some_and(|plan| {
                (plan.tab_id, plan.generation) == (self.tab_id, self.generation)
            })
    }

    pub(super) fn close(self, state: &mut AppState) -> bool {
        if !self.is_selected(state) {
            return false;
        }
        state.query_plan = None;
        true
    }
}

pub(super) fn selected_owner(state: &AppState) -> Option<PlanOwner> {
    let plan = state.query_plan.as_ref()?;
    let owner = PlanOwner {
        tab_id: plan.tab_id,
        generation: plan.generation,
    };
    owner.is_selected(state).then_some(owner)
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
        details: node
            .details
            .iter()
            .map(|detail| (detail.key.clone(), detail.value.clone()))
            .collect(),
        children: node.children.iter().map(view_node).collect(),
    }
}

pub(super) fn panel(state: &AppState, theme: tok::Theme, dark: bool) -> Option<El> {
    let plan = state.query_plan.as_ref()?;
    let owner = selected_owner(state)?;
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
                .role("button")
                .label(t("common.close"))
                .focusable(true)
                .focus_ring(2.0, 0.0, crate::ui::theme::accent(dark))
                .on_press_tx(move |state: &mut AppState, tx: &mut Tx| {
                    if owner.close(state) && tx.by_keys() {
                        tx.return_focus("sql-explain", true);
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
                .min_w(0.0)
                .child(
                    text(t("explain.rawOutput"))
                        .key("query-explain-raw-title")
                        .font(type_::LABEL)
                        .color(theme.text_secondary),
                )
                .children(result.plan_text.lines().enumerate().map(|(i, line)| {
                    text(line.to_owned())
                        .key(format!("query-explain-plan-line-{i}"))
                        .font(type_::LABEL)
                        .color(theme.text)
                        .w_full()
                        .wrap_anywhere()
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
                .scroll_in_parent()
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
            .grow(1.0)
            // The editor may shrink to leave a reachable header and viewport.
            .min_h(96.0)
            .gap(4.0)
            .child(bar)
            .child(
                col()
                    .key("query-explain-output-scroll")
                    .w_full()
                    .min_w(0.0)
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(body),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state_def::NativeExplainState;
    use datazen_ui_api::{AdapterDelivery, ExplainResult, WorkspaceApi};
    use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

    fn node(
        id: &str,
        children: Vec<datazen_ui_api::ExplainPlanNode>,
    ) -> datazen_ui_api::ExplainPlanNode {
        datazen_ui_api::ExplainPlanNode {
            id: id.into(),
            label: format!("{id} fixture node"),
            cost: Some(12.25),
            rows: Some(7),
            details: vec![],
            children,
        }
    }

    fn fixture(
        plan_tree: Option<datazen_ui_api::ExplainPlanNode>,
    ) -> (Runtime<AppState>, u32, u32) {
        fixture_at(plan_tree, "Raw plan fixture".into(), (1440.0, 900.0), false)
    }

    fn fixture_at(
        plan_tree: Option<datazen_ui_api::ExplainPlanNode>,
        raw: String,
        size: (f32, f32),
        compact_retained: bool,
    ) -> (Runtime<AppState>, u32, u32) {
        let mut state = AppState::default();
        state
            .workspace
            .connect("local")
            .expect("in-memory workspace");
        state.active = Section::Workspace;
        let first = state.open_query_tab("Plan owner").expect("first editor");
        let second = state
            .open_query_tab("Unrelated editor")
            .expect("second editor");
        assert!(state.select_tab(first));
        if compact_retained {
            state
                .set_layout_size(crate::constants::QUERY_EDITOR_HEIGHT_KEY, 900)
                .expect("in-memory splitter preference");
            let result_generation = state.next_query_generation();
            let page = state
                .workspace
                .open_result(vec!["label".into()], vec![vec!["retained".into()]]);
            state.deliver_query_result(result_generation, page);
        }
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
                plan_text: raw,
                plan_json: None,
                plan_tree,
                total_cost: None,
                estimated_rows: None,
            }),
        });
        let mut rt = Runtime::new(
            state,
            crate::app::view,
            size,
            Env {
                system_dark: false,
                scale: 1.0,
            },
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
        for key in [
            raw,
            child,
            "query-explain-tree-node-root-cost",
            "query-explain-tree-node-root-rows",
        ] {
            assert!(rt.find(key).is_some(), "{key} is mounted");
        }
        click(&mut rt, &format!("{root}-row"));
        assert!(rt.find(&format!("{root}-glyph-right")).is_some());
        assert!(rt.find(child).is_none());
        assert!(rt.find(raw).is_some());

        click(&mut rt, &format!("tab-{second}"));
        assert_eq!(rt.state.tabs.selected().map(|tab| tab.id), Some(second));
        assert!(rt.find(raw).is_none());
        assert!(
            rt.state.query_plan.is_some(),
            "switching tabs preserves the owner's plan"
        );
        click(&mut rt, &format!("tab-{first}"));
        assert!(rt.find(raw).is_some());
        assert!(
            rt.find(child).is_none(),
            "the owner's collapse state was preserved"
        );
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

    fn element(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
        rt.elements()
            .into_iter()
            .find(|el| !el.exiting && el.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{key} is mounted"))
    }

    #[test]
    fn mounted_workspace_explain_compact_scroll_reaches_late_branch_and_preserves_result() {
        let mut branches = (0..35)
            .map(|index| {
                node(
                    &format!("branch-{index}"),
                    vec![node(&format!("leaf-{index}"), vec![])],
                )
            })
            .collect::<Vec<_>>();
        branches.push(node("late", vec![node("late-child", vec![])]));
        let raw = (0..40)
            .map(|index| format!("raw plan row {index}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (mut rt, first, _) =
            fixture_at(Some(node("root", branches)), raw, (960.0, 640.0), true);

        let result = rt.state.selected_query_result.expect("retained result tab");
        assert!(
            rt.find("result-cell-0-0").is_none(),
            "only Explain is the visible output"
        );
        let viewport_key = "query-explain-output-scroll";
        let viewport = element(&rt, viewport_key);
        let close = element(&rt, "query-explain-close");
        let status = element(&rt, "content-status-bar");
        assert!(viewport.visible[3] >= 60.0);
        assert!(close.visible[3] >= 20.0 && close.rect[1] < viewport.rect[1]);
        assert!(viewport.rect[1] + viewport.rect[3] <= status.rect[1] + 1.0);
        assert!(
            rt.find("query-explain-tree-scroll").is_none(),
            "no nested scroll trap"
        );

        let last_raw = element(&rt, "query-explain-plan-line-39");
        let x = viewport.visible[0] + 12.0;
        let y = viewport.visible[1] + 12.0;
        let distance =
            (last_raw.rect[1] + last_raw.rect[3] - viewport.visible[1] - viewport.visible[3]
                + 12.0)
                .max(0.0);
        assert!(distance > 0.0);
        rt.wheel(x, y, -distance);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        assert!(element(&rt, "query-explain-plan-line-39").visible[3] > 0.0);

        rt.wheel(x, y, -8192.0);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        let late_key = "query-explain-tree-node-late-row";
        let late = element(&rt, late_key);
        assert!(late.scrolled[1] > distance && late.visible[3] >= late.rect[3] - 1.0);
        assert!(element(&rt, "query-explain-tree-node-late-child-label").visible[3] > 0.0);
        click(&mut rt, late_key);
        assert!(rt
            .find("query-explain-tree-node-late-child-label")
            .is_none());
        assert_eq!(element(&rt, late_key).expanded, Some(false));

        // Close is outside the scroll; keyboard dismissal returns to the
        // original Explain trigger without clearing a retained result or tab.
        assert_eq!(element(&rt, "query-explain-close").rect, close.rect);
        rt.update(|_, tx| tx.focus("query-explain-close", true));
        rt.frame(0.0);
        assert!(element(&rt, "query-explain-close").focused);
        let details = rt.state.query_detail_open;
        rt.key(KeyEvent {
            key: Key::Text(" ".into()),
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        assert!(rt.find("query-explain-panel").is_none());
        assert_eq!(rt.state.query_detail_open, details);
        assert!(element(&rt, "sql-explain").focused);
        assert_eq!(rt.state.tabs.selected().map(|tab| tab.id), Some(first));
        assert_eq!(rt.state.selected_query_result, Some(result));
        assert_eq!(
            rt.state
                .result_grid
                .as_ref()
                .expect("retained grid")
                .cell(0, 0),
            "retained"
        );
        assert!(rt.find("result-cell-0-0").is_some());
    }
}
