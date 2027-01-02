use super::*;
use rune::{Cx, Env, KeyEvent, Runtime};

#[test]
fn press_space_on_remember_even_when_macos_keyboard_navigation_is_off() {
    fn view(state: &AppState, _: &mut Cx<AppState>) -> El {
        let mut layer = Vec::new();
        mount(state, false, &mut layer);
        let opener = row()
            .key("native-tool-transfer")
            .size(120.0, 24.0)
            .focusable(true);
        rune_kit::root(opener, layer)
    }

    let mut state = AppState::default();
    state.tools.native_transfer.tool = NativeTool::Transfer;
    open(&mut state);
    let mut rt = Runtime::new(state, view, (960.0, 640.0), Env::new(false, 1.0));
    rt.set_full_keyboard_access(false);
    rt.frame(0.0);
    let focused = |rt: &Runtime<AppState>, key| {
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(key))
    };
    let press = |rt: &mut Runtime<AppState>, key| {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.0);
    };
    assert!(focused(&rt, "data-transfer-limitations-dialog-close"));
    press(&mut rt, Key::Tab);
    assert!(focused(&rt, "data-transfer-limitations-dismiss"));
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(rt.state.tools.native_transfer.limitations, Some(true));
    press(&mut rt, Key::Tab);
    assert!(focused(&rt, "data-transfer-limitations-close"));
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.tools.native_transfer.limitations, None);
    assert!(focused(&rt, "native-tool-transfer"));
}
