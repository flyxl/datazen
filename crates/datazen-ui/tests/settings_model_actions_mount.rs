//! App-backed Light test. No real provider, filesystem profile, credentials or networking.
use datazen_ui::{AppState, Section};
use datazen_ui_api::{
    native_ai_profiles::{
        LocalModelAction as Action, LocalModelDelivery, LocalModelReply as Reply, NativeAiProfiles,
    },
    AiSettingsConfig, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::mpsc::{channel, Sender},
};

#[derive(Default)]
struct Probe {
    actions: Vec<String>,
    delivery: Option<Sender<Reply>>,
}
struct Host(Rc<RefCell<Probe>>);
datazen_ui_api::default_desktop_ports!(Host, except AiPort);

impl datazen_ui_api::ports::AiPort for Host {
    fn supports_local_model_actions(&self) -> bool {
        true
    }

    fn supports_native_ai_profiles(&self) -> bool {
        true
    }

    fn read_native_ai_profiles(&self) -> NativeAiProfiles {
        Ok(AiSettingsConfig {
            active_profile_id: String::new(),
            profiles: vec![],
            global_instructions: String::new(),
            prompt_templates: vec![],
            memory: Default::default(),
            skills: None,
        })
    }

    fn begin_local_model_action(&mut self, action: Action) -> Option<LocalModelDelivery> {
        let (tx, rx) = channel();
        let mut p = self.0.borrow_mut();
        p.actions.push(match action {
            Action::Fetch => "fetch".into(),
            Action::Validate(model) => format!("validate:{model}"),
        });
        p.delivery = Some(tx);
        Some(rx)
    }
}

impl datazen_ui_api::ports::ConnectionPort for Host {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(vec![])
    }
}

impl datazen_ui_api::ports::TablePort for Host {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err("unused".into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err("unused".into())
    }
}

impl DesktopAdapter for Host {}
fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.frame(0.02);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}
fn key(rt: &mut Runtime<AppState>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.02);
}
const FETCH: &str = "ai-profile-form-fetch-models";
const VALIDATE: &str = "ai-profile-validate";
#[test]
fn draft_clicks_are_independent_and_old_replies_cannot_reach_edited_or_closed_forms() {
    let p = Rc::new(RefCell::new(Probe::default()));
    let mut state = datazen_ui::start_shared_app_state(Some(Box::new(Host(p.clone()))));
    state.active = Section::Settings;
    state.set_settings_section("ai");
    let mut rt = Runtime::new(
        state,
        datazen_ui::view,
        (1440., 900.),
        Env {
            system_dark: false,
            scale: 1.,
        },
    );
    rt.poll = Some(datazen_ui::app_poll);
    rt.frame(0.);
    rt.frame(0.05);
    click(&mut rt, "add-ai-model-button");
    click(&mut rt, "ai-provider-select-trigger");
    click(&mut rt, "option6"); // Canonical API provider order: Ollama.
                               // Ollama React preset pre-fills a literal six-letter placeholder. Explicitly clear it.
    click(&mut rt, "ai-profile-form-api-key");
    key(&mut rt, Key::End);
    for _ in 0..6 {
        key(&mut rt, Key::Backspace);
    }
    assert!(p.borrow().actions.is_empty());
    click(&mut rt, FETCH);
    assert_eq!(p.borrow().actions, ["fetch"]);
    click(&mut rt, "ai-profile-form-endpoint"); // Focusing without editing must not drop the reply.
    assert!(p
        .borrow_mut()
        .delivery
        .take()
        .unwrap()
        .send(Reply::Models(vec!["fixture:local".into()]))
        .is_ok());
    rt.frame(0.1);
    rt.frame(0.1);
    assert!(rt.find("ai-profile-validate-check").is_none());
    click(&mut rt, "ai-profile-form-model-select-trigger");
    click(&mut rt, "option0");
    assert!(rt.elements().into_iter().any(|el| el
        .path
        .contains("ai-profile-form-model-select-trigger/value")
        && el.text.as_deref() == Some("fixture:local")));
    // The modal clips the actions row at this size until its body is scrolled.
    let (x, y) = rt.find("ai-profile-form-model-select-trigger").unwrap();
    rt.wheel(x, y, -480.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let (x, y) = rt.find(VALIDATE).expect("Validate is rendered");
    assert!(
        rt.element_at(x, y)
            .is_some_and(|hit| hit.path().contains(VALIDATE)),
        "Validate must be visible and clickable"
    );
    click(&mut rt, VALIDATE);
    assert_eq!(p.borrow().actions, ["fetch", "validate:fixture:local"]);
    assert!(p
        .borrow_mut()
        .delivery
        .take()
        .unwrap()
        .send(Reply::CatalogReachable)
        .is_ok());
    rt.frame(0.1);
    rt.frame(0.1);
    assert!(rt.find("ai-profile-validate-check").is_some());
    assert!(rt.elements().into_iter().any(|el| matches!(
        el.text.as_deref(),
        Some("Model catalog reachable" | "模型目录可访问")
    )));

    rt.wheel(x, y, 480.0);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    click(&mut rt, FETCH);
    let old = p.borrow_mut().delivery.take().unwrap();
    click(&mut rt, "ai-profile-form-endpoint");
    key(&mut rt, Key::End);
    key(&mut rt, Key::Backspace);
    assert!(old.send(Reply::Models(vec!["stale".into()])).is_err());
    assert!(rt.find(FETCH).is_none());
    assert!(rt.find("ai-profile-validate-check").is_none());
    rt.paste("1");
    rt.frame(0.05);
    click(&mut rt, FETCH);
    let dismissed = p.borrow_mut().delivery.take().unwrap();
    key(&mut rt, Key::Escape);
    rt.frame(0.1);
    assert!(dismissed.send(Reply::Models(vec!["stale".into()])).is_err());
    click(&mut rt, "add-ai-model-button");
    assert!(rt.find("ai-profile-form-model-select-trigger").is_none());
    assert!(rt.find("ai-profile-validate-check").is_none());
    assert_eq!(
        p.borrow().actions,
        ["fetch", "validate:fixture:local", "fetch", "fetch"]
    );
}
