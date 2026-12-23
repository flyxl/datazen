use super::*;
use rune::{Env, Runtime};

#[derive(Default)]
struct LoggingState {
    settings: SettingsContentState,
    writes: Vec<SettingsField>,
    directory_opens: usize,
}

fn log_path_edit(state: &mut LoggingState) -> &mut TextEdit {
    &mut state.settings.log_path_edit
}

fn logging_view(state: &LoggingState, _cx: &mut rune::Cx<LoggingState>) -> El {
    SettingsContent::new(&state.settings, false, true)
        .native_log_level(datazen_ui_api::types::LogLevel::Warn, None)
        .native_log_path(None, None)
        .on_update_field(|state: &mut LoggingState, field: SettingsField| {
            state.writes.push(field.clone());
            state.settings.apply_field(&field);
        })
        .on_select_toggle(|state: &mut LoggingState, which: SettingsSelect| {
            state.settings.toggle_select(which);
        })
        .on_select_close(|state: &mut LoggingState| state.settings.close_select())
        .on_open_log_dir(|state: &mut LoggingState| state.directory_opens += 1)
        .on_browse_log_path(|_state: &mut LoggingState| {})
        .log_path_edit(log_path_edit)
        .build()
}

fn runtime() -> Runtime<LoggingState> {
    let mut state = LoggingState::default();
    state.settings.select_section("logging");
    let mut runtime = Runtime::new(
        state,
        logging_view,
        (960.0, 640.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    runtime.frame(0.0);
    runtime
}

fn settle(runtime: &mut Runtime<LoggingState>) {
    for _ in 0..24 {
        runtime.frame(1.0 / 60.0);
    }
}

fn press(runtime: &mut Runtime<LoggingState>, key: Key) {
    runtime.key(rune::KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(runtime);
}

fn has(runtime: &Runtime<LoggingState>, key: &str) -> bool {
    runtime
        .elements()
        .into_iter()
        .any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

#[test]
fn native_logging_rows_keep_react_order_and_view_logs_uses_the_host_slot() {
    let mut runtime = runtime();
    for key in [
        "settings-log-level-row",
        "settings-log-path-row",
        "settings-view-logs-button",
    ] {
        assert!(has(&runtime, key), "{key} renders");
    }
    let level_y = runtime.find("settings-log-level-row").unwrap().1;
    let path_y = runtime.find("settings-log-path-row").unwrap().1;
    let logs_y = runtime.find("settings-view-logs-button").unwrap().1;
    assert!(level_y < path_y && path_y < logs_y);

    let (x, y) = runtime.find("settings-view-logs-button").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    settle(&mut runtime);
    assert_eq!(runtime.state.directory_opens, 1);
}

#[test]
fn native_logging_path_commits_text_and_level_escape_does_not_write() {
    let mut runtime = runtime();
    for _ in 0..64 {
        let focused = runtime
            .elements()
            .into_iter()
            .find(|element| element.focused && !element.exiting)
            .and_then(|element| element.key);
        if focused.as_deref() == Some("settings-log-level-trigger") {
            break;
        }
        press(&mut runtime, Key::Tab);
    }
    press(&mut runtime, Key::Enter);
    assert_eq!(
        runtime.state.settings.open_select,
        Some(SettingsSelect::LogLevel)
    );
    assert!(
        runtime.state.writes.is_empty(),
        "opening the level list does not write"
    );
    press(&mut runtime, Key::Escape);
    assert!(runtime.state.settings.open_select.is_none());
    assert!(
        runtime.state.writes.is_empty(),
        "Escape does not write a log level"
    );

    let (x, y) = runtime.find("settings-log-path-input").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    settle(&mut runtime);
    runtime.key(rune::KeyEvent {
        key: Key::Text("custom-logs".to_owned()),
        mods: Mods::default(),
    });
    settle(&mut runtime);
    assert_eq!(runtime.state.settings.log_path_edit.text, "custom-logs");
    assert_eq!(
        runtime.state.writes,
        [SettingsField::LogPath("custom-logs".to_owned())]
    );
}
