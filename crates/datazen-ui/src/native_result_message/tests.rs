//! Verify the real AppState message slot, clipboard feedback, and closure.
use super::*;
use crate::{
    i18n::t,
    ui::result_message::{MESSAGE_DIALOG_KEY, MESSAGE_OK_KEY},
};
use rune::{col, Cx, Env, Runtime};

const COPY_KEY: &str = "result-message-copy";

fn view(state: &AppState, cx: &mut Cx<AppState>) -> El {
    let mut layer = Vec::new();
    mount(state, cx.system_dark(), &mut layer);
    col().w_full().h_full().children(layer)
}

fn element(rt: &Runtime<AppState>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|el| !el.exiting && el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

#[test]
fn error_copy_feedback_replacement_and_success_close() {
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            for size @ (w, h) in [(960.0, 640.0), (1440.0, 816.0)] {
                for dark in [false, true] {
                    let mut state = AppState::default();
                    let text = "A fairly long result message that must fit.\nColumn «名称»";
                    state.show_result_message(MessageKind::Error, text);
                    let mut rt = Runtime::new(
                        state,
                        view,
                        size,
                        Env {
                            system_dark: dark,
                            scale: 1.0,
                        },
                    );
                    let clipboard = rune::clipboard::memory();
                    rt.use_clipboard(&clipboard);
                    rt.frame(0.0);
                    for _ in 0..20 {
                        rt.frame(0.05);
                    }
                    assert!(active(&rt.state));
                    assert_eq!(
                        element(&rt, MESSAGE_DIALOG_KEY).label.as_deref(),
                        Some(t("common.error"))
                    );
                    assert_eq!(
                        element(&rt, "result-message-text").text.as_deref(),
                        Some(text)
                    );
                    assert_eq!(
                        element(&rt, COPY_KEY).label.as_deref(),
                        Some(t("common.copy"))
                    );
                    assert!(rt.state.result_message.copied_until.is_none());
                    for el in rt.elements().into_iter().filter(|e| !e.exiting) {
                        let [x, y, width, height] = el.rect;
                        assert!(
                            x >= -0.5 && x + width <= w + 0.5,
                            "horizontal overflow: {:?} {:?}",
                            el.key,
                            el.rect
                        );
                        assert!(
                            y >= -0.5 && y + height <= h + 0.5,
                            "vertical overflow: {:?} {:?}",
                            el.key,
                            el.rect
                        );
                    }
                    click(&mut rt, COPY_KEY);
                    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(text));
                    assert_eq!(
                        element(&rt, COPY_KEY).label.as_deref(),
                        Some(t("common.copied"))
                    );
                    assert_eq!(
                        element(&rt, "result-message-text").text.as_deref(),
                        Some(text)
                    );
                    let deadline = rt.state.result_message.copied_until.unwrap();
                    assert!(!poll(&mut rt.state, deadline - 0.001));
                    assert!(poll(&mut rt.state, deadline));
                    assert!(rt.state.result_message.copied_until.is_none());
                    rt.update(|_, _| {});
                    rt.frame(0.0);
                    assert_eq!(
                        element(&rt, COPY_KEY).label.as_deref(),
                        Some(t("common.copy"))
                    );
                    rt.update(|s, _| s.show_result_message(MessageKind::Success, "second"));
                    for _ in 0..20 {
                        rt.frame(0.05);
                    }
                    assert!(active(&rt.state));
                    assert_eq!(rt.state.result_message.message.kind, MessageKind::Success);
                    assert_eq!(rt.state.result_message.message.text, "second");
                    assert_eq!(
                        element(&rt, "result-message-text").text.as_deref(),
                        Some("second")
                    );
                    assert_eq!(
                        element(&rt, MESSAGE_DIALOG_KEY).label.as_deref(),
                        Some(t("common.success"))
                    );
                    assert!(rt.find(COPY_KEY).is_none());
                    click(&mut rt, MESSAGE_OK_KEY);
                    for _ in 0..20 {
                        rt.frame(0.05);
                    }
                    assert!(!active(&rt.state));
                    assert_eq!(
                        rt.state.result_message.message,
                        MessageDialogState::default()
                    );
                    assert!(rt.find(MESSAGE_DIALOG_KEY).is_none());
                }
            }
        })
        .expect("start native message test")
        .join()
        .unwrap_or_else(|error| std::panic::resume_unwind(error));
}
