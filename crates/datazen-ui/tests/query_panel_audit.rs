//! Check the execution controls actually mounted by the workspace. Result dialog
//! tests live beside the production message host in native_result_message.
use std::rc::Rc;

use datazen_ui::components::query::query_execution_status::{
    CancelActionState, CancelCapability, QueryExecutionStatus, QueryExecutionStatusVm, QueryPhase,
};
use datazen_ui::i18n::t;
use datazen_ui::views::query::{
    execution_strategy_ask_modal as strategy, query_transaction_modals as transaction,
};
use rune::{col, Cx, El, Env, Runtime};

const MIN: (f32, f32) = (960.0, 640.0);
const DESIGN: (f32, f32) = (1440.0, 816.0);

struct AskScenario {
    current_statement: Option<strategy::StatementTarget<'static>>,
    statement_count: u32,
    entire_script: &'static str,
}

#[derive(Default)]
struct Scene {
    status: QueryExecutionStatusVm,
    cancels: usize,
    strategy: Option<AskScenario>,
    choice: Option<strategy::ExecutionStrategyAction>,
    tx_unclosed_open: bool,
    tx_aborted_open: bool,
    decision: Option<transaction::QueryTransactionModalAction>,
}

fn view(s: &Scene, cx: &mut Cx<Scene>) -> El {
    let mut layer = Vec::new();
    let dark = cx.system_dark();
    let status = QueryExecutionStatus::<Scene>::new()
        .vm(s.status.clone())
        .stop_key("sql-cancel")
        .on_cancel(|s| s.cancels += 1)
        .build(dark);
    if let Some(plan) = s.strategy.as_ref() {
        let callback: strategy::ExecutionStrategyActionFn<Scene> =
            Rc::new(|s, _, action| s.choice = Some(action));
        strategy::build(
            plan.current_statement,
            plan.statement_count,
            plan.entire_script,
            &callback,
            dark,
            &mut layer,
        );
    }
    let action: transaction::LiveAction<Scene> =
        Rc::new(|s, action, _tx| s.decision = Some(action));
    if s.tx_unclosed_open {
        transaction::build_unclosed(dark, &mut layer, action.clone());
    }
    if s.tx_aborted_open {
        transaction::build_aborted("", false, dark, &mut layer, action);
    }
    col().w_full().h_full().children(status).children(layer)
}

fn runtime(scene: Scene, dark: bool, size: (f32, f32)) -> Runtime<Scene> {
    let mut rt = Runtime::new(
        scene,
        view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    for _ in 0..20 {
        rt.frame(0.05);
    }
    rt
}

fn element(rt: &Runtime<Scene>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn click(rt: &mut Runtime<Scene>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

#[test]
fn cancel_availability_covers_idle_running_and_capability_disabled() {
    let idle = runtime(Scene::default(), false, MIN);
    assert!(idle.find("query-execution-status").is_none());
    assert!(idle.find("sql-cancel").is_none());
    use CancelActionState::{Available, Unavailable};
    use CancelCapability::{Supported, Unknown, Unsupported};
    for (capability, state, hint, cancels) in [
        (Supported, Unavailable, None, 0),
        (Supported, Available, None, 1),
        (Unknown, Unavailable, Some(t("query.cancelUnknown")), 0),
        (
            Unsupported,
            Unavailable,
            Some(t("query.cancelUnavailable")),
            0,
        ),
    ] {
        let mut scene = Scene::default();
        scene.status.phase = QueryPhase::Running;
        scene.status.cancel_capability = capability;
        scene.status.cancel_state = state;
        let mut rt = runtime(scene, true, MIN);
        assert_eq!(element(&rt, "sql-cancel").help.as_deref(), hint);
        assert_eq!(element(&rt, "label").text.as_deref(), Some(t("query.stop")));
        assert!(rt.find("query-execution-status-spinner").is_some());
        click(&mut rt, "sql-cancel");
        assert_eq!(rt.state.cancels, cancels);
    }
}

fn ask() -> Option<AskScenario> {
    Some(AskScenario {
        current_statement: Some(strategy::StatementTarget {
            sql: "SELECT 1",
            from_line: 1,
            to_line: 1,
        }),
        statement_count: 2,
        entire_script: "SELECT 1;\nSELECT 2;",
    })
}

#[test]
fn strategy_ask_labels_and_clicks_use_the_current_execution_target() {
    for (key, action) in [
        (
            strategy::CURRENT_KEY,
            strategy::ExecutionStrategyAction::ExecuteCurrent,
        ),
        (
            strategy::ENTIRE_KEY,
            strategy::ExecutionStrategyAction::ExecuteEntire,
        ),
    ] {
        let mut rt = runtime(
            Scene {
                strategy: ask(),
                ..Scene::default()
            },
            true,
            DESIGN,
        );
        let current = t("query.executionStrategy.runCurrent")
            .replace("{from}", "1")
            .replace("{to}", "1");
        let entire = t("query.executionStrategy.runEntire").replace("{count}", "2");
        assert_eq!(
            element(&rt, &format!("{}-label", strategy::CURRENT_KEY)).text,
            Some(current)
        );
        assert_eq!(
            element(&rt, &format!("{}-label", strategy::ENTIRE_KEY)).text,
            Some(entire)
        );
        assert_eq!(rt.state.choice, None);
        click(&mut rt, key);
        assert_eq!(rt.state.choice, Some(action));
    }
}

#[test]
fn dialogs_fit_both_window_sizes_and_palettes_and_dispatch_the_right_action() {
    use transaction::QueryTransactionModalAction::{AbortedRollback, ConfirmUnclosed};
    for size @ (w, h) in [MIN, DESIGN] {
        for dark in [false, true] {
            for (dialog, button, action) in [
                (
                    transaction::UNCLOSED_KEY,
                    transaction::CONFIRM_KEY,
                    Some(ConfirmUnclosed),
                ),
                (
                    transaction::ABORTED_KEY,
                    transaction::ROLLBACK_KEY,
                    Some(AbortedRollback),
                ),
                (strategy::DIALOG_KEY, strategy::CANCEL_KEY, None),
            ] {
                let mut scene = Scene::default();
                match action {
                    Some(ConfirmUnclosed) => scene.tx_unclosed_open = true,
                    Some(AbortedRollback) => scene.tx_aborted_open = true,
                    _ => scene.strategy = ask(),
                }
                let mut rt = runtime(scene, dark, size);
                for key in [dialog, button] {
                    assert!(rt.find(key).is_some(), "missing {key} at {size:?}");
                }
                for el in rt.elements().into_iter().filter(|e| !e.exiting) {
                    let [x, y, ew, eh] = el.rect;
                    assert!(
                        x >= -0.5 && x + ew <= w + 0.5,
                        "{:?} horizontal at {size:?}: {:?}",
                        el.key,
                        el.rect
                    );
                    assert!(
                        y >= -0.5 && y + eh <= h + 0.5,
                        "{:?} vertical at {size:?}: {:?}",
                        el.key,
                        el.rect
                    );
                }
                click(&mut rt, button);
                assert_eq!(rt.state.decision, action);
                if action.is_none() {
                    assert_eq!(
                        rt.state.choice,
                        Some(strategy::ExecutionStrategyAction::Cancel)
                    );
                }
            }
        }
    }
}
