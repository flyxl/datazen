use rune::{tok, Cx, El, Env, Runtime};

use datazen_ui::state_def::AppState;
use datazen_ui::views::connections_home;
use datazen_ui_api::ConnectionProfile;

pub(super) fn profile(id: &str, name: &str, engine: &str) -> ConnectionProfile {
    ConnectionProfile {
        id: id.to_owned(),
        name: name.to_owned(),
        engine: engine.to_owned(),
        host: None,
    }
}

pub(super) fn fixtures() -> Vec<ConnectionProfile> {
    vec![
        profile("conn-1", "PostgreSQL-Local", "postgresql"),
        profile("conn-2", "MySQL-Prod", "mysql"),
        profile("conn-3", "Redis-Cache", "redis"),
        profile("conn-4", "SQLite-Dev", "sqlite"),
        profile("conn-5", "MongoDB-Cluster", "mongodb"),
    ]
}

fn view<const DARK: bool>(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    connections_home(s, tok::theme(DARK), DARK)
}

pub(super) fn runtime(
    dark: bool,
    size: (f32, f32),
    profiles: Vec<ConnectionProfile>,
) -> Runtime<AppState> {
    let mut state = AppState::default();
    state.desktop_connections = Some(profiles);
    let view: fn(&AppState, &mut Cx<AppState>) -> El =
        if dark { view::<true> } else { view::<false> };
    let mut rt = Runtime::new(
        state,
        view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

pub(super) fn has<S>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

pub(super) fn element<S>(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

pub(super) fn texts<S>(rt: &Runtime<S>) -> Vec<String> {
    rt.elements()
        .iter()
        .filter_map(|e| e.text.clone())
        .collect()
}

pub(super) fn click<S>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key} is laid out before click"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

pub(super) fn refresh(rt: &mut Runtime<AppState>) {
    rt.invalidate();
    rt.frame(1.0 / 60.0);
}

pub(super) fn assert_rects_inside<S>(rt: &Runtime<S>, w: f32, h: f32, label: &str) {
    // The landing body is a scroll container: its children legitimately extend
    // below a 960x640 window and are reached by scrolling (the A1 layout rule).
    // Pin horizontal containment for every node and full containment for the
    // scroll root itself, which must never be wider or taller than the window.
    let mut outside = Vec::new();
    for e in rt.elements() {
        let r = e.rect;
        let key = e.key.unwrap_or(e.path);
        let horizontal = r[0] < -0.5 || r[0] + r[2] > w + 0.5;
        let root = key == "connection-list";
        if horizontal || (root && (r[1] < -0.5 || r[1] + r[3] > h + 0.5)) {
            outside.push(format!("{key} {r:?}"));
        }
    }
    assert!(
        outside.is_empty(),
        "{label}: {} node(s) outside {w}x{h}: {outside:?}",
        outside.len()
    );
}
