
use datazen_ui_api::{AiModelProfile, AiProviderType, AiSettingsConfig};
use rune::{col, El, Env, Runtime};

use datazen_ui::views::ai::use_model_profile_draft::{default_safety_gate, SafetyPresetKey};
use datazen_ui::views::ai_settings_section::{
    AiSettingsSection, AiSettingsSectionState, EgressToggle, CONTEXT_DIR_SAVED_WINDOW,
};

fn profile(id: &str, name: &str, model: &str, is_default: Option<bool>) -> AiModelProfile {
    AiModelProfile {
        id: id.to_owned(),
        name: name.to_owned(),
        provider_type: AiProviderType::OpenAi,
        api_key: None,
        endpoint: None,
        model: model.to_owned(),
        max_tokens: None,
        extra: None,
        safety_gate: default_safety_gate(SafetyPresetKey::CloudStrict),
        is_default,
    }
}

fn config(profiles: Vec<AiModelProfile>, active: &str) -> AiSettingsConfig {
    AiSettingsConfig {
        active_profile_id: active.to_owned(),
        profiles,
        global_instructions: String::new(),
        prompt_templates: Vec::new(),
        memory: Default::default(),
        skills: None,
    }
}

#[derive(Clone)]
struct AuditState {
    section: AiSettingsSectionState,
    dark: bool,
    context_dir: String,
    ai_strict_egress: Option<bool>,
    settings_config: Option<AiSettingsConfig>,
    is_configured: bool,
    config_error: Option<String>,
    now: f64,
    saved_dirs: Vec<String>,
    opened_dir: usize,
    browsed: usize,
    adds: usize,
    edits: Vec<String>,
    duplicates: Vec<String>,
    set_defaults: Vec<String>,
    actives_set: Vec<String>,
    deleted: Vec<String>,
    egress_writes: Vec<bool>,
}

impl AuditState {
    fn empty() -> Self {
        Self {
            section: AiSettingsSectionState::new(),
            dark: true,
            context_dir: String::new(),
            ai_strict_egress: None,
            settings_config: None,
            is_configured: false,
            config_error: None,
            now: 100.0,
            saved_dirs: Vec::new(),
            opened_dir: 0,
            browsed: 0,
            adds: 0,
            edits: Vec::new(),
            duplicates: Vec::new(),
            set_defaults: Vec::new(),
            actives_set: Vec::new(),
            deleted: Vec::new(),
            egress_writes: Vec::new(),
        }
    }
}

fn view(s: &AuditState, _cx: &mut rune::Cx<AuditState>) -> El {
    let mut layer = Vec::new();
    let section = AiSettingsSection::<AuditState>::new("ai-settings-section", &s.section)
        .settings_config(s.settings_config.as_ref())
        .is_configured(s.is_configured)
        .config_error(s.config_error.as_deref())
        .strict_egress(s.ai_strict_egress)
        .context_dir_saved(s.section.context_dir_saved(s.now))
        .context_settings(Some(col().key("audit-context-settings")))
        .skills_section(Some(col().key("audit-skills")))
        .memory_section(Some(col().key("audit-memory")))
        .tool_bridge_section(Some(col().key("audit-tool-bridge")))
        .model_dialog(|_s: &AuditState, _dark: bool, layer: &mut Vec<El>| {
            layer.push(col().key("audit-model-dialog"));
        })
        .context_dir_edit(|s: &mut AuditState| &mut s.section.context_dir_draft)
        .on_save_context_dir(|s: &mut AuditState, tx: &mut rune::Tx| {
            let dir = s.section.begin_save_context_dir(tx.clock());
            s.saved_dirs.push(dir);
            s.context_dir = s.saved_dirs.last().cloned().unwrap_or_default();
        })
        .on_browse_context_dir(|s: &mut AuditState, _tx: &mut rune::Tx| s.browsed += 1)
        .on_open_context_dir(|s: &mut AuditState| s.opened_dir += 1)
        .on_add_model(|s: &mut AuditState| {
            s.adds += 1;
            s.section.begin_add_model();
        })
        .on_edit_model(|s: &mut AuditState, profile: AiModelProfile| {
            s.edits.push(profile.id.clone());
            s.section.begin_edit_model(profile);
        })
        .on_duplicate_model(|s: &mut AuditState, id: String| {
            s.duplicates.push(id);
        })
        .on_set_default(|s: &mut AuditState, id: String| {
            s.set_defaults.push(id.clone());
            s.actives_set.push(id);
        })
        .on_delete_model(|s: &mut AuditState, id: String| s.deleted.push(id))
        .on_toggle_strict_egress(|s: &mut AuditState, enabled: bool, _title, _message| {
            match s.section.toggle_strict_egress(enabled, s.ai_strict_egress) {
                EgressToggle::NeedsConfirm(_) => {}
                EgressToggle::Apply(value) => {
                    s.egress_writes.push(value);
                    s.ai_strict_egress = Some(value);
                }
            }
        })
        .on_egress_confirm_resolved(|s: &mut AuditState, result: bool| {
            if s.section.resolve_egress_confirm(result) {
                s.egress_writes.push(false);
                s.ai_strict_egress = Some(false);
            }
        })
        .build(s, s.dark, &mut layer);
    col().max_w(640.0).h_full().child(section).children(layer)
}

fn rt(scene: AuditState) -> Runtime<AuditState> {
    let mut rt = Runtime::new(
        scene,
        view,
        (960.0, 640.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

fn has(rt: &Runtime<AuditState>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn text_of(rt: &Runtime<AuditState>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
        .unwrap_or_default()
}

fn settle(rt: &mut Runtime<AuditState>) {
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
}

fn press(rt: &mut Runtime<AuditState>, key: &str) {
    let point = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key} is laid out and pressable"));
    rt.pointer_move(point.0, point.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(point.0, point.1);
    rt.pointer_up(point.0, point.1);
    settle(rt);
}


#[test]
fn context_dir_resync_follows_the_persisted_value() {
    let mut state = AiSettingsSectionState::new();
    state.resync_context_dir("/home/ctx");
    assert_eq!(state.context_dir_draft.text, "/home/ctx");
    state.context_dir_draft = rune::TextEdit::new("/custom".to_owned());
    state.resync_context_dir("/home/ctx");
    assert_eq!(state.context_dir_draft.text, "/custom");
    state.resync_context_dir("/moved");
    assert_eq!(state.context_dir_draft.text, "/moved");
    assert_eq!(state.resynced_context_dir, "/moved");
}

#[test]
fn saved_feedback_window_is_two_seconds() {
    assert_eq!(CONTEXT_DIR_SAVED_WINDOW, 2.0);
    let mut state = AiSettingsSectionState::new();
    assert!(!state.context_dir_saved(100.0));
    assert_eq!(state.begin_save_context_dir(100.0), "");
    assert!(state.context_dir_saved(100.0));
    assert!(state.context_dir_saved(101.9));
    assert!(!state.context_dir_saved(102.0), "the window closes at +2s");
}

#[test]
fn add_and_edit_drive_the_dialog_state() {
    let mut state = AiSettingsSectionState::new();
    assert!(!state.dialog_open);
    state.begin_add_model();
    assert!(state.dialog_open);
    assert!(state.editing_profile.is_none(), "add carries no profile");
    let p = profile("p1", "GPT", "gpt-4", None);
    let owned_strings = (p.id.as_ptr(), p.name.as_ptr(), p.model.as_ptr());
    state.begin_edit_model(p);
    assert!(state.dialog_open);
    let edited = state.editing_profile.as_ref().unwrap();
    assert_eq!(
        (edited.id.as_ptr(), edited.name.as_ptr(), edited.model.as_ptr()),
        owned_strings,
        "the original profile owner moves into the editor without copying its strings"
    );
    assert_eq!(
        state.editing_profile.as_ref().map(|p| p.id.as_str()),
        Some("p1")
    );
    state.close_model_dialog();
    assert!(!state.dialog_open);
    assert!(state.editing_profile.is_some());
}

#[test]
fn egress_toggle_confirms_only_the_true_to_false_edge() {
    let mut state = AiSettingsSectionState::new();
    assert!(matches!(
        state.toggle_strict_egress(false, Some(true)),
        EgressToggle::NeedsConfirm(_)
    ));
    assert_eq!(
        state.toggle_strict_egress(false, None),
        EgressToggle::Apply(false)
    );
    assert_eq!(
        state.toggle_strict_egress(false, Some(false)),
        EgressToggle::Apply(false)
    );
    assert_eq!(
        state.toggle_strict_egress(true, Some(false)),
        EgressToggle::Apply(true)
    );
    assert_eq!(
        state.toggle_strict_egress(true, None),
        EgressToggle::Apply(true)
    );

    let mut state = AiSettingsSectionState::new();
    if let EgressToggle::NeedsConfirm(id) = state.toggle_strict_egress(false, Some(true)) {
        let _ = id;
    }
    assert!(
        !state.resolve_egress_confirm(false),
        "cancel resolves, writes nothing"
    );
    assert!(state.egress_confirm.pending.is_none());
    if let EgressToggle::NeedsConfirm(_) = state.toggle_strict_egress(false, Some(true)) {}
    assert!(state.resolve_egress_confirm(true), "OK applies the write");
}


#[test]
fn mount_without_config_shows_the_empty_state() {
    let mut scene = AuditState::empty();
    scene.is_configured = false;
    let rt = rt(scene);

    assert!(has(&rt, "ai-settings-section"));
    assert!(has(&rt, "ai-models-empty"));
    assert!(!has(&rt, "ai-models-list"));
    assert!(has(&rt, "audit-tool-bridge"));
    assert!(!has(&rt, "audit-context-settings"));
    assert!(!has(&rt, "audit-skills"));
    assert!(!has(&rt, "audit-memory"));
    assert_eq!(text_of(&rt, "ai-settings-section-configured"), "未配置");
    assert!(has(&rt, "add-ai-model-button"));
    assert!(has(&rt, "ai-settings-section-egress"));
}

#[test]
fn mount_with_config_lists_the_profiles() {
    let mut scene = AuditState::empty();
    scene.settings_config = Some(config(
        vec![
            profile("p1", "GPT", "gpt-4", Some(true)),
            profile("p2", "Local", "llama", None),
        ],
        "p1",
    ));
    scene.is_configured = true;
    scene.config_error = Some("provider rejected the key".to_owned());
    let rt = rt(scene);

    assert!(has(&rt, "ai-models-list"));
    assert!(!has(&rt, "ai-models-empty"));
    assert!(has(&rt, "model-profile-item-p1"));
    assert!(has(&rt, "model-profile-item-p2"));
    assert_eq!(text_of(&rt, "ai-settings-section-configured"), "已配置");
    assert_eq!(
        text_of(&rt, "ai-settings-section-error"),
        "provider rejected the key"
    );
    assert!(has(&rt, "audit-context-settings"));
    assert!(has(&rt, "audit-skills"));
    assert!(has(&rt, "audit-memory"));
}

#[test]
fn add_press_opens_the_dialog_layer() {
    let scene = AuditState::empty();
    let mut rt = rt(scene);
    assert!(!has(&rt, "audit-model-dialog"));
    press(&mut rt, "add-ai-model-button");
    assert!(has(&rt, "audit-model-dialog"));
    let state = rt.state.clone();
    assert!(state.section.dialog_open);
    assert_eq!(state.adds, 1);
    rt.update(|s: &mut AuditState, _| s.section.close_model_dialog());
    rt.frame(0.0);
    assert!(!has(&rt, "audit-model-dialog"));
}

#[test]
fn egress_disable_needs_the_warning_confirm() {
    let mut scene = AuditState::empty();
    scene.ai_strict_egress = Some(true);
    let mut rt = rt(scene);
    assert!(!has(&rt, "confirm-dialog"));
    press(&mut rt, "ai-settings-section-egress-switch");
    assert!(has(&rt, "confirm-dialog"), "the warning confirm mounts");
    assert!(rt.state.egress_writes.is_empty());
    press(&mut rt, "confirm-dialog-cancel");
    assert!(!has(&rt, "confirm-dialog"));
    assert!(rt.state.egress_writes.is_empty());
    press(&mut rt, "ai-settings-section-egress-switch");
    assert!(has(&rt, "confirm-dialog"));
    press(&mut rt, "confirm-dialog-ok");
    assert!(!has(&rt, "confirm-dialog"));
    let state = rt.state.clone();
    assert_eq!(state.egress_writes, vec![false]);
    assert_eq!(state.ai_strict_egress, Some(false));
}

#[test]
fn egress_enable_applies_directly() {
    let mut scene = AuditState::empty();
    scene.ai_strict_egress = Some(false);
    let mut rt = rt(scene);
    press(&mut rt, "ai-settings-section-egress-switch");
    assert!(!has(&rt, "confirm-dialog"));
    assert_eq!(rt.state.egress_writes, vec![true]);
    assert_eq!(rt.state.ai_strict_egress, Some(true));
}

#[test]
fn egress_disable_from_undefined_applies_directly() {
    let mut scene = AuditState::empty();
    scene.ai_strict_egress = None;
    let mut rt = rt(scene);
    press(&mut rt, "ai-settings-section-egress-switch");
    assert!(!has(&rt, "confirm-dialog"));
    assert_eq!(rt.state.egress_writes, vec![false]);
}

#[test]
fn context_dir_row_saves_and_flips_the_label() {
    let mut scene = AuditState::empty();
    scene.section.resync_context_dir("/ctx");
    scene.section.context_dir_draft = rune::TextEdit::new("/new-ctx".to_owned());
    let mut rt = rt(scene);
    press(&mut rt, "ai-settings-section-dir-save");
    let state = rt.state.clone();
    assert_eq!(state.saved_dirs, vec!["/new-ctx".to_owned()]);
    assert_eq!(state.context_dir, "/new-ctx");
    rt.update(|s: &mut AuditState, _| {
        s.now = 100.5;
    });
    settle(&mut rt);
    press(&mut rt, "ai-settings-section-dir-open");
    assert_eq!(rt.state.opened_dir, 1);
    press(&mut rt, "ai-settings-section-dir-browse");
    assert_eq!(rt.state.browsed, 1);
}

#[test]
fn long_unicode_context_dir_preserves_full_input_and_all_controls_in_the_row() {
    let path = format!("/tmp/{}/{}", "目录".repeat(30), "long-path".repeat(14));
    let geometry = |rt: &Runtime<AuditState>| {
        let rect = |key| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing actual control {key}"))
                .rect
        };
        let row = rect("ai-settings-section-dir");
        let mut right = row[0];
        for key in [
            "ai-settings-section-dir-input",
            "ai-settings-section-dir-browse",
            "ai-settings-section-dir-save",
            "ai-settings-section-dir-open",
        ] {
            let r = rect(key);
            assert!(r[2] > 0.0 && r[3] > 0.0, "{key}: {r:?}");
            assert!(r[0] >= right - 0.5, "{key}: {r:?}, previous right {right}");
            assert!(
                r[0] + r[2] <= row[0] + row[2] + 0.5
                    && r[1] >= row[1] - 0.5
                    && r[1] + r[3] <= row[1] + row[3] + 0.5,
                "{key}: {r:?} outside actual row {row:?}"
            );
            right = r[0] + r[2];
        }
    };

    for dark in [false, true] {
        let mut scene = AuditState::empty();
        scene.dark = dark;
        let mut rt = rt(scene);
        press(&mut rt, "ai-settings-section-dir-input");
        rt.paste(&path);
        settle(&mut rt);
        assert_eq!(rt.state.section.context_dir_draft.text, path);
        assert!(rt.state.saved_dirs.is_empty());
        geometry(&rt);

        press(&mut rt, "ai-settings-section-dir-save");
        assert_eq!(rt.state.saved_dirs, vec![path.clone()]);
        assert_eq!(rt.state.context_dir, path);
        geometry(&rt);
        press(&mut rt, "ai-settings-section-dir-browse");
        press(&mut rt, "ai-settings-section-dir-open");
        assert_eq!(rt.state.browsed, 1);
        assert_eq!(rt.state.opened_dir, 1);
    }
}

#[test]
fn default_dir_lands_in_the_placeholder() {
    let mut scene = AuditState::empty();
    scene
        .section
        .note_default_context_dir(Some("/default/ctx".to_owned()));
    let rt = rt(scene);
    let field = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("ai-settings-section-dir-input"));
    assert!(field.is_some(), "the context-dir input mounts");
    assert!(rt.state.section.default_context_dir.as_deref() == Some("/default/ctx"));
}

#[test]
fn row_actions_route_to_the_host() {
    let mut scene = AuditState::empty();
    scene.settings_config = Some(config(
        vec![
            profile("p1", "GPT", "gpt-4", Some(true)),
            profile("p2", "Local", "llama", None),
        ],
        "p1",
    ));
    let mut rt = rt(scene);
    press(&mut rt, "model-profile-item-p2-set-default");
    let state = rt.state.clone();
    assert_eq!(state.set_defaults, vec!["p2".to_owned()]);
    assert_eq!(state.actives_set, vec!["p2".to_owned()]);
    press(&mut rt, "model-profile-item-p2-duplicate");
    assert_eq!(rt.state.duplicates, vec!["p2".to_owned()]);
    press(&mut rt, "model-profile-item-p1-delete");
    assert_eq!(rt.state.deleted, vec!["p1".to_owned()]);
    press(&mut rt, "model-profile-item-p1-edit");
    let state = rt.state.clone();
    assert!(state.section.dialog_open);
    assert_eq!(state.edits, vec!["p1".to_owned()]);
    assert!(has(&rt, "audit-model-dialog"));
}
