//! Mounted error panel interactions.

use std::rc::Rc;

use rune::{col, Cx, El, Env, Runtime};
use rune_kit::root;

use datazen_ui::components::query::{QueryErrorPanel, COPIED_FEEDBACK_MS};

use datazen_ui::i18n::t;
use datazen_ui::ui::kit::kit;

const MIN: (f32, f32) = (960.0, 640.0);
const DESIGN: (f32, f32) = (1440.0, 816.0);

// ---- the error panel, fresh vectors ------------------------------------------

#[derive(Default)]
struct Probe {
    copied_until: f64,
    copied_calls: Vec<f64>,
    diagnose: u32,
    retry: u32,
    ask_in_chat: u32,
}

const AUDIT_MESSAGE: &str = "ERROR: relation \"t_user\" does not exist\nLINE 1: SELECT * FROM t_user;\n                              ^";

fn panel_view(state: &Probe, cx: &mut Cx<Probe>) -> El {
    let dark = cx.system_dark();
    let panel = QueryErrorPanel::<Probe>::new(AUDIT_MESSAGE)
        .copied(state.copied_until > 0.0)
        .on_diagnose(|s: &mut Probe| s.diagnose += 1)
        .on_retry(|s: &mut Probe| s.retry += 1)
        .on_ask_in_chat(|s: &mut Probe| s.ask_in_chat += 1)
        .on_copy_tx(|s: &mut Probe, tx: &mut rune::Tx| {
            s.copied_calls.push(tx.clock());
            s.copied_until = tx.clock() + COPIED_FEEDBACK_MS as f64 / 1000.0;
        });
    col()
        .key("audit-page")
        .w_full()
        .h_full()
        .padding(16.0)
        .child(panel.build(dark))
}

fn element<S: 'static>(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key}: is laid out"))
}

fn has<S: 'static>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn click<S: 'static>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key}: is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.frame(0.0);
}

#[test]
fn audit_the_diagnose_branch_and_multi_line_message_at_min_light() {
    let mut rt = Runtime::new(
        Probe::default(),
        panel_view,
        MIN,
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    // Only onDiagnose is armed (no onExplain): the stethoscope branch.
    assert_eq!(
        element(&rt, "query-explain-error").label.as_deref(),
        Some(t("diagnosis.diagnose")),
        "the fallback label is the diagnose one"
    );
    // The multi-line message renders whole: both lines are in the tree.
    let message = element(&rt, "query-error-message");
    assert_eq!(
        message.text.as_deref(),
        Some(AUDIT_MESSAGE),
        "the message keeps its newlines"
    );
    // The wash and radius the coder asserted in dark, here in light.
    let k = kit(false);
    assert_eq!(
        element(&rt, "query-error-panel").fill,
        k.alpha(k.c.danger.fg, 0.1)
    );
    assert_eq!(element(&rt, "query-error-panel").radius, k.radius.sm);
    // The actions that exist here: explain (diagnose), retry, ask-in-chat.
    for key in ["query-explain-error", "query-retry", "query-ask-in-chat"] {
        assert!(has(&rt, key), "{key} mounts");
    }
    // fix SQL was never armed: absent.
    assert!(
        !has(&rt, "query-fix-sql"),
        "query-fix-sql does not mount without onFixSql"
    );
    // Each press fires its own callback and nothing else.
    click(&mut rt, "query-retry");
    assert_eq!(rt.state.retry, 1);
    click(&mut rt, "query-ask-in-chat");
    assert_eq!(rt.state.ask_in_chat, 1);
    click(&mut rt, "query-explain-error");
    assert_eq!(
        rt.state.diagnose, 1,
        "the fallback fired on the explain row"
    );
    assert_eq!(rt.state.copied_calls.len(), 0);
}

#[test]
fn audit_copy_reproduces_the_1500ms_deadline_from_its_own_clock() {
    let mut rt = Runtime::new(
        Probe::default(),
        panel_view,
        DESIGN,
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    click(&mut rt, "query-copy-error");
    assert_eq!(rt.state.copied_calls.len(), 1, "one copy press");
    // The coder's number, from the audit's own clock: deadline = clock + 1.5.
    assert_eq!(
        rt.state.copied_until,
        rt.state.copied_calls[0] + 1.5,
        "copied_until is the copy clock plus 1500ms"
    );
    // Before the deadline the label is `common.copied`; the probe's
    // copied flag is `copied_until > 0`, so it is already flipped here.
    assert_eq!(
        element(&rt, "query-copy-error").label.as_deref(),
        Some(t("common.copied")),
        "the control shows the copied label while copied_until is set"
    );
}
