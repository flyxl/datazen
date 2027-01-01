//! Test inputs for the actual shared refresh button, not a second state model.
use datazen_ui::views::query::toolbar::refresh_completion_button::{
    build, RefreshCompletionState, BUTTON_KEY,
};
use rune::{col, Cx, El, Env, Runtime};

pub(super) const MIN: (f32, f32) = (960.0, 640.0);
pub(super) const DESIGN: (f32, f32) = (1440.0, 816.0);

pub(super) struct Scene {
    pub(super) refresh: RefreshCompletionState,
    pub(super) connection: Option<String>,
    pub(super) blocked: bool,
    pub(super) icon_only: bool,
    pub(super) dark: bool,
    pub(super) actions: usize,
}

impl Scene {
    pub(super) fn new(dark: bool) -> Self {
        Self {
            refresh: RefreshCompletionState::default(),
            connection: Some("connection-1".into()),
            blocked: false,
            icon_only: true,
            dark,
            actions: 0,
        }
    }
}

fn view(s: &Scene, _cx: &mut Cx<Scene>) -> El {
    col().w_full().h_full().child(build(
        &s.refresh,
        s.connection.as_deref().filter(|_| !s.blocked),
        s.icon_only,
        |scene: &mut Scene| {
            if let Some(connection) = scene.connection.as_deref().filter(|_| !scene.blocked) {
                if scene.refresh.begin_refresh(connection) {
                    scene.actions += 1;
                }
            }
        },
        s.dark,
    ))
}

pub(super) fn runtime(scene: Scene, size: (f32, f32)) -> Runtime<Scene> {
    let dark = scene.dark;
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
    rt
}

pub(super) fn element(rt: &Runtime<Scene>) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(BUTTON_KEY))
        .expect("the actual refresh control is laid out")
}

pub(super) fn click(rt: &mut Runtime<Scene>) {
    let (x, y) = rt
        .find(BUTTON_KEY)
        .expect("the actual refresh control is mounted");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}
