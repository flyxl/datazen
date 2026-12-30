//! Native SkillsSection mount, save, browse and refresh wiring.
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::mpsc::{channel, Receiver},
};

use datazen_ui::{AppState, Section};
use datazen_ui_api::{
    native_ai_profiles::{NativeAiProfileEdit, NativeAiProfileError},
    AiSettingsConfig, AiSkillSource, AiSkillSummary, AiSkillsSettings, ColumnFilter, ColumnSort,
    ConnectionProfile, DesktopAdapter, TablePage, DEFAULT_AI_SKILLS_SETTINGS,
};
use rune::{Env, Runtime};

struct Host {
    calls: Rc<Cell<usize>>,
    config: Rc<RefCell<AiSettingsConfig>>,
}

datazen_ui_api::default_desktop_ports!(Host, except AiPort);

impl datazen_ui_api::ports::AiPort for Host {
    fn supports_native_ai_profiles(&self) -> bool {
        true
    }

    fn read_native_ai_profiles(&self) -> datazen_ui_api::native_ai_profiles::NativeAiProfiles {
        Ok(self.config.borrow().clone())
    }

    fn edit_native_ai_profiles(
        &mut self,
        edit: NativeAiProfileEdit,
    ) -> datazen_ui_api::native_ai_profiles::NativeAiProfiles {
        let mut config = self.config.borrow_mut();
        match edit {
            NativeAiProfileEdit::SaveSkills {
                expected_skills,
                skills,
            } if config.skills == expected_skills => {
                config.skills = Some(skills);
                Ok(config.clone())
            }
            NativeAiProfileEdit::SaveSkills { .. } => Err(NativeAiProfileError::Stale),
            _ => Err(NativeAiProfileError::Unsupported),
        }
    }

    fn supports_native_skill_inventory(&self) -> bool {
        true
    }

    fn begin_native_skill_inventory(
        &self,
        settings: AiSkillsSettings,
    ) -> Option<Receiver<Result<Vec<AiSkillSummary>, ()>>> {
        self.calls.set(self.calls.get() + 1);
        let (tx, rx) = channel();
        let rows = if settings.enabled {
            vec![AiSkillSummary {
                id: "user:fixture".into(),
                name: "Fixture Skill".into(),
                description: "Synthetic fixture".into(),
                source: AiSkillSource::User,
                path: "fixture".into(),
                version: None,
            }]
        } else {
            Vec::new()
        };
        let _ = tx.send(Ok(rows));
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
        _connection_id: &str,
        _page: u32,
        _page_size: u32,
        _sort: Option<&ColumnSort>,
        _filter: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err("unused".into())
    }

    fn commit_cells(
        &mut self,
        _table_id: &str,
        _rows: &[(u32, String, String)],
    ) -> Result<u32, String> {
        Err("unused".into())
    }
}

impl DesktopAdapter for Host {}

fn press(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.frame(0.02);
    rt.pointer_up(x, y);
    rt.frame(0.02);
    rt.frame(0.05);
}

#[test]
fn native_skills_section_persists_options_and_refreshes_only_when_enabled() {
    let calls = Rc::new(Cell::new(0));
    let config = Rc::new(RefCell::new(AiSettingsConfig {
        active_profile_id: String::new(),
        profiles: vec![],
        global_instructions: String::new(),
        prompt_templates: vec![],
        memory: Default::default(),
        skills: Some(DEFAULT_AI_SKILLS_SETTINGS),
    }));
    let mut state = datazen_ui::start_shared_app_state(Some(Box::new(Host {
        calls: calls.clone(),
        config: config.clone(),
    })));
    state.active = Section::Settings;
    state.set_settings_section("ai");
    let mut rt = Runtime::new(
        state,
        datazen_ui::view,
        (1440.0, 900.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.poll = Some(datazen_ui::app_poll);
    rt.frame(0.0);
    rt.frame(0.05);
    assert_eq!(calls.get(), 0, "disabled settings do not scan skill roots");
    assert!(rt.find("ai-skills-disabled").is_some());

    press(&mut rt, "ai-skills-enabled-switch");
    rt.frame(0.05);
    rt.frame(0.05);
    assert_eq!(calls.get(), 1);
    assert!(rt.find("ai-skills-row-user:fixture").is_some());
    assert_eq!(
        config.borrow().skills.as_ref().map(|skills| skills.enabled),
        Some(true)
    );

    press(&mut rt, "ai-skills-select-user:fixture");
    assert_eq!(
        config
            .borrow()
            .skills
            .as_ref()
            .map(|skills| skills.selected.clone()),
        Some(vec!["user:fixture".into()])
    );

    press(&mut rt, "ai-skills-auto-use-switch");
    assert_eq!(
        config
            .borrow()
            .skills
            .as_ref()
            .map(|skills| skills.auto_use),
        Some(true)
    );
    assert!(rt.find("ai-skills-select-user:fixture").is_some());

    press(&mut rt, "ai-skills-enabled-switch");
    rt.frame(0.05);
    assert_eq!(
        config.borrow().skills.as_ref().map(|skills| skills.enabled),
        Some(false)
    );
    assert_eq!(calls.get(), 1, "disabling clears without another scan");
    assert!(rt.find("ai-skills-disabled").is_some());

    press(&mut rt, "ai-skills-dir-browse");
    assert_eq!(
        rt.file_dialog().map(|(kind, _)| kind),
        Some(rune::FileDialogKind::Folder)
    );
    rt.resolve_file_dialog(Some(PathBuf::from("/fixture/custom")))
        .unwrap();
    rt.frame(0.05);
    press(&mut rt, "ai-skills-save-dir");
    assert_eq!(
        config
            .borrow()
            .skills
            .as_ref()
            .and_then(|skills| skills.custom_dir.as_deref()),
        Some("/fixture/custom")
    );
    assert_eq!(
        calls.get(),
        1,
        "the disabled panel does not scan after save"
    );
}
