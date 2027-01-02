
use rune::{col, Env, El, Key, KeyEvent, Mods, Runtime, TextEdit};

use datazen_ui::views::schema_diff::schema_diff_saved_setup_dialogs::{
    SavedSetupDialogsVm, SchemaDiffSavedSetupDialogs,
};

#[derive(Clone)]
struct AuditState {
    import_open: bool,
    import_text: TextEdit,
    import_error: Option<String>,
    profile_open: bool,
    profile_name: TextEdit,
    profile_error: Option<String>,
    dark: bool,
    import_closes: usize,
    import_text_cleared: usize,
    import_error_cleared: usize,
    applies: usize,
    profile_closes: usize,
    profile_error_cleared: usize,
    saves: usize,
}

impl AuditState {
    fn scene() -> Self {
        Self {
            import_open: false,
            import_text: TextEdit::new(String::new()),
            import_error: None,
            profile_open: false,
            profile_name: TextEdit::new(String::new()),
            profile_error: None,
            dark: true,
            import_closes: 0,
            import_text_cleared: 0,
            import_error_cleared: 0,
            applies: 0,
            profile_closes: 0,
            profile_error_cleared: 0,
            saves: 0,
        }
    }

    fn vm(&self) -> SavedSetupDialogsVm<'_> {
        SavedSetupDialogsVm {
            import_config_open: self.import_open,
            import_config_text: &self.import_text,
            import_config_error: self.import_error.as_deref(),
            profile_dialog_open: self.profile_open,
            profile_name: &self.profile_name,
            profile_error: self.profile_error.as_deref(),
        }
    }
}

fn view(s: &AuditState, _cx: &mut rune::Cx<AuditState>) -> El {
    let mut layer = Vec::new();
    let vm = s.vm();
    SchemaDiffSavedSetupDialogs::<AuditState>::over(vm)
        .on_close_import(|s: &mut AuditState| {
            s.import_closes += 1;
            if !s.import_text.text.is_empty() {
                s.import_text_cleared += 1;
            }
            if s.import_error.is_some() {
                s.import_error_cleared += 1;
            }
            s.import_open = false;
            s.import_text = TextEdit::new(String::new());
            s.import_error = None;
        })
        .on_import_text_edit(|s: &mut AuditState| {
            if s.import_error.is_some() {
                s.import_error = None;
            }
            &mut s.import_text
        })
        .on_apply_import(|s: &mut AuditState| s.applies += 1)
        .on_close_profile(|s: &mut AuditState| {
            s.profile_closes += 1;
            if s.profile_error.is_some() {
                s.profile_error_cleared += 1;
            }
            s.profile_open = false;
            s.profile_error = None;
        })
        .on_profile_name_edit(|s: &mut AuditState| {
            if s.profile_error.is_some() {
                s.profile_error = None;
            }
            &mut s.profile_name
        })
        .on_save_profile(|s: &mut AuditState| s.saves += 1)
        .build(s.dark, &mut layer);
    col().max_w(640.0).h_full().children(layer)
}

fn rt(scene: AuditState) -> Runtime<AuditState> {
    let mut rt =
        Runtime::new(scene, view, (960.0, 640.0), Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    rt
}

fn has(rt: &Runtime<AuditState>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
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
fn closed_dialogs_mount_nothing() {
    let rt = rt(AuditState::scene());
    assert!(!has(&rt, "schema-diff-import-config-dialog"));
    assert!(!has(&rt, "schema-diff-profile-dialog"));
}

#[test]
fn the_import_dialog_gates_its_confirm_on_non_blank_text() {
    let mut scene = AuditState::scene();
    scene.import_open = true;
    scene.import_error = Some("invalid JSON".to_owned());
    let opened = rt(scene);
    assert!(has(&opened, "schema-diff-import-config-dialog"));
    assert!(has(&opened, "schema-diff-import-config-text"));
    assert!(has(&opened, "schema-diff-import-config-error"));
    let confirm = opened
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("schema-diff-import-config-confirm"));
    assert!(confirm.is_some(), "the confirm mounts");

    let mut scene = AuditState::scene();
    scene.import_open = true;
    scene.import_text = TextEdit::new(r#"{"source":{"id":"a"}}"#.to_owned());
    let mut rt = rt(scene);
    assert!(!has(&rt, "schema-diff-import-config-error"), "no error, no line");
    press(&mut rt, "schema-diff-import-config-confirm");
    assert_eq!(rt.state.applies, 1, "the confirm applies the pasted config");
}

#[test]
fn the_profile_dialog_gates_its_confirm_on_a_name() {
    {
        let mut scene = AuditState::scene();
        scene.profile_open = true;
        let opened = rt(scene);
        assert!(has(&opened, "schema-diff-profile-dialog"));
        assert!(has(&opened, "schema-diff-profile-name"));
    }
    {
        let mut scene = AuditState::scene();
        scene.profile_open = true;
        scene.profile_name = TextEdit::new("nightly-audit".to_owned());
        let mut rt = rt(scene);
        press(&mut rt, "schema-diff-profile-save-confirm");
        assert_eq!(rt.state.saves, 1);
    }
    {
        let mut blank_scene = AuditState::scene();
        blank_scene.profile_open = true;
        blank_scene.profile_name = TextEdit::new("   ".to_owned());
        let blank = rt(blank_scene);
        let confirm = blank
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("schema-diff-profile-save-confirm"));
        assert!(confirm.is_some());
    }
}

#[test]
fn the_cancel_buttons_clear_text_and_error() {
    {
        let mut scene = AuditState::scene();
        scene.import_open = true;
        scene.import_text = TextEdit::new("{\"a\":1}".to_owned());
        scene.import_error = Some("stale failure".to_owned());
        let mut rt = rt(scene);
        press(&mut rt, "schema-diff-import-config-dialog-cancel");
        let state = rt.state.clone();
        assert_eq!(state.import_closes, 1);
        assert!(state.import_text.text.is_empty(), "the pasted text clears");
        assert!(state.import_error.is_none(), "the error clears");
        assert!(!state.import_open);
        assert!(!has(&rt, "schema-diff-import-config-dialog"));
    }
    {
        let mut scene = AuditState::scene();
        scene.profile_open = true;
        scene.profile_error = Some("name taken".to_owned());
        let mut rt = rt(scene);
        press(&mut rt, "schema-diff-profile-dialog-cancel");
        let state = rt.state.clone();
        assert_eq!(state.profile_closes, 1);
        assert!(state.profile_error.is_none(), "the error clears");
        assert!(!state.profile_open);
        assert!(!has(&rt, "schema-diff-profile-dialog"));
    }
}

#[test]
fn editing_a_field_clears_its_error() {
    {
        let mut scene = AuditState::scene();
        scene.import_open = true;
        scene.import_error = Some("invalid JSON".to_owned());
        let mut rt = rt(scene);
        assert!(has(&rt, "schema-diff-import-config-error"));
        let point = rt.find("schema-diff-import-config-text").expect("the area");
        rt.pointer_move(point.0, point.1);
        rt.frame(1.0 / 60.0);
        rt.pointer_down(point.0, point.1);
        rt.pointer_up(point.0, point.1);
        for ch in ["{", "}"] {
            rt.key(KeyEvent { key: Key::Text(ch.to_owned()), mods: Mods::default() });
            rt.frame(1.0 / 60.0);
        }
        settle(&mut rt);
        assert!(rt.state.import_error.is_none(), "an edit clears the error");
        assert!(rt.state.import_text.text.contains("{}"));
    }
    {
        let mut scene = AuditState::scene();
        scene.profile_open = true;
        scene.profile_error = Some("name taken".to_owned());
        let mut rt = rt(scene);
        let point = rt.find("schema-diff-profile-name").expect("the name field");
        rt.pointer_move(point.0, point.1);
        rt.frame(1.0 / 60.0);
        rt.pointer_down(point.0, point.1);
        rt.pointer_up(point.0, point.1);
        rt.key(KeyEvent { key: Key::Text("n".to_owned()), mods: Mods::default() });
        settle(&mut rt);
        assert!(rt.state.profile_error.is_none());
    }
}
