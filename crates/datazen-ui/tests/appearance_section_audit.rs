
use rune::{col, El, Env, Runtime};

use datazen_ui::views::appearance_section::{
    collect_theme_options, encode_wapp_theme_pack_id, parse_wapp_theme_pack_id,
    resolve_pack_choice, AppearanceSection, AppearanceWappTheme, PackChoice,
    ThemeMode, ThemePreference, BUILTIN_PACK_VALUE,
};
use datazen_ui_api::types::wapp::{WappSummary, WAPP_API_VERSION};

fn wapp(id: &str, enabled: bool, themes: &[(&str, &str)]) -> WappSummary {
    WappSummary {
        id: id.to_owned(),
        name: id.to_owned(),
        version: "1.0.0".into(),
        api_version: WAPP_API_VERSION,
        author: None,
        description: None,
        icon: None,
        enabled,
        permissions: Vec::new(),
        pages: Vec::new(),
        themes: themes
            .iter()
            .map(|(id, name)| AppearanceWappTheme {
                id: id.to_string(),
                name: name.to_string(),
                modes: vec!["light".into(), "dark".into()],
            })
            .collect(),
        ai_tools: None,
    }
}

fn acme() -> WappSummary {
    wapp(
        "acme.bill-audit",
        true,
        &[("midnight-blue", "Midnight Blue"), ("solar", "Solar")],
    )
}

#[derive(Clone)]
struct AuditState {
    theme: ThemePreference,
    wapps: Vec<WappSummary>,
    error: Option<String>,
    open: Option<usize>,
    dark: bool,
    pack_adapter_enabled: bool,
    mode_writes: Vec<ThemeMode>,
    pack_writes: Vec<PackChoice>,
}

impl AuditState {
    fn scene() -> Self {
        Self {
            theme: ThemePreference::default(),
            wapps: vec![acme()],
            error: None,
            open: None,
            dark: true,
            pack_adapter_enabled: true,
            mode_writes: Vec::new(),
            pack_writes: Vec::new(),
        }
    }
}

fn view(s: &AuditState, _cx: &mut rune::Cx<AuditState>) -> El {
    let mut layer = Vec::new();
    let section = AppearanceSection::<AuditState>::new(&s.theme, &s.wapps)
        .error(s.error.as_deref())
        .show_theme_packs(s.pack_adapter_enabled)
        .on_mode_change(|s: &mut AuditState, mode| {
            s.theme.mode = mode;
            s.mode_writes.push(mode);
        })
        .on_pack_change(|s: &mut AuditState, choice| {
            match &choice {
                PackChoice::Builtin => s.theme.pack_id = None,
                PackChoice::Pack(id) => s.theme.pack_id = Some(id.clone()),
            }
            s.pack_writes.push(choice);
        })
        .listbox(
            |s: &AuditState| s.open,
            |s: &mut AuditState, open| s.open = open,
        )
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

fn option_text(rt: &Runtime<AuditState>, needle: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text == needle))
}


#[test]
fn pack_ids_encode_and_parse_strictly() {
    let encoded = encode_wapp_theme_pack_id("acme.bill-audit", "midnight-blue");
    assert_eq!(encoded, "wapp:acme.bill-audit:midnight-blue");
    assert_eq!(
        parse_wapp_theme_pack_id(Some(&encoded)),
        Some(("acme.bill-audit".to_owned(), "midnight-blue".to_owned()))
    );
    assert_eq!(parse_wapp_theme_pack_id(None), None);
    assert_eq!(parse_wapp_theme_pack_id(Some("acme:x")), None);
    assert_eq!(parse_wapp_theme_pack_id(Some("wapp:nosep")), None);
    assert_eq!(parse_wapp_theme_pack_id(Some("wapp::theme")), None);
    assert_eq!(parse_wapp_theme_pack_id(Some("wapp:wapp:")), None);
    let nested = encode_wapp_theme_pack_id("a:b", "t");
    assert_eq!(
        parse_wapp_theme_pack_id(Some(&nested)),
        Some(("a".to_owned(), "b:t".to_owned()))
    );
    let unicode = encode_wapp_theme_pack_id("扩展", "主题:蓝");
    assert_eq!(unicode, "wapp:扩展:主题:蓝");
    assert_eq!(
        parse_wapp_theme_pack_id(Some(&unicode)),
        Some(("扩展".to_owned(), "主题:蓝".to_owned()))
    );
}


#[test]
fn only_enabled_wapps_contribute_options() {
    let wapps = vec![
        acme(),
        wapp("acme.disabled-themes", false, &[("ghost", "Ghost")]),
    ];
    let options = collect_theme_options(&wapps);
    let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, vec!["Midnight Blue", "Solar"]);
    assert_eq!(
        options[0].pack_id,
        encode_wapp_theme_pack_id("acme.bill-audit", "midnight-blue")
    );
    assert!(
        !labels.contains(&"Ghost"),
        "a disabled wapp's themes are hidden"
    );
}


#[test]
fn the_pack_guard_collapses_the_sentinel_and_rejects_no_ops() {
    let builtin = ThemePreference {
        mode: ThemeMode::Dark,
        pack_id: None,
    };
    assert_eq!(resolve_pack_choice(BUILTIN_PACK_VALUE, &builtin), None);
    assert_eq!(resolve_pack_choice(BUILTIN_PACK_VALUE, &builtin), None);
    let solar = encode_wapp_theme_pack_id("acme.bill-audit", "solar");
    let with_pack = ThemePreference {
        mode: ThemeMode::Dark,
        pack_id: Some(solar.clone()),
    };
    assert_eq!(
        resolve_pack_choice(BUILTIN_PACK_VALUE, &with_pack),
        Some(PackChoice::Builtin)
    );
    assert_eq!(resolve_pack_choice(&solar, &with_pack), None);
    let blue = encode_wapp_theme_pack_id("acme.bill-audit", "midnight-blue");
    assert_eq!(
        resolve_pack_choice(&blue, &with_pack),
        Some(PackChoice::Pack(blue.clone()))
    );
    assert_eq!(
        resolve_pack_choice(&blue, &builtin),
        Some(PackChoice::Pack(blue))
    );
}


#[test]
fn mount_shows_both_selects_with_the_builtin_default() {
    let rt = rt(AuditState::scene());
    assert!(has(&rt, "appearance-section"));
    assert!(has(&rt, "appearance-color-scheme-select-trigger"));
    assert!(has(&rt, "appearance-theme-select-trigger"));
    assert!(
        option_text(&rt, "深色"),
        "the scheme trigger shows 深色 (theme.dark)"
    );
    assert!(
        option_text(&rt, "内置默认"),
        "the pack trigger shows the builtin default"
    );
}

#[test]
fn appearance_trigger_matches_field_size_inset_and_theme_tokens_without_a_fake_pack_select() {
    for (dark, inset, ink, chevron_ink) in [
        (false, "#ffffffff", "#26364dff", "#8498afff"),
        (true, "#0a0d14ff", "#e6eaf2ff", "#5f6879ff"),
    ] {
        let mut scene = AuditState::scene();
        scene.pack_adapter_enabled = false;
        scene.dark = dark;
        scene.theme.mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        let rt = rt(scene);
        let elements = rt.elements();
        let find = |key: &str| {
            elements
                .iter()
                .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .unwrap_or_else(|| panic!("missing {key}"))
        };
        let scheme = find("appearance-color-scheme-select-trigger");
        let status = find("appearance-builtin-theme-status");
        let label = elements
            .iter()
            .find(|e| e.path.starts_with(&format!("{}/", scheme.path)) && e.text.is_some())
            .unwrap();
        assert_eq!(scheme.rect[3], 36.0);
        assert_eq!(scheme.radius, 9.0);
        assert_eq!(scheme.fill.hex(), inset);
        assert_eq!(label.rect[0] - scheme.rect[0], 11.0);
        assert_eq!(label.rect[3], 20.0);
        assert_eq!(label.text_color.unwrap().hex(), ink);
        assert_eq!(find("chevron").text_color.unwrap().hex(), chevron_ink);
        assert_eq!(scheme.role, "combobox");
        assert!(scheme.focusable);
        assert_eq!(status.fill.hex(), inset);
        assert!(!status.focusable);
        assert!(!has(&rt, "appearance-theme-select-trigger"));
    }
}

#[test]
fn scheme_popup_uses_the_original_surface_alt_without_repainting_other_selects() {
    use rune::{Key, KeyEvent, Mods};

    const SCHEME: &str = "appearance-color-scheme-select-trigger";
    const SCHEME_POPUP: &str = "appearance-color-scheme-select-content";
    const PACK: &str = "appearance-theme-select-trigger";
    const PACK_POPUP: &str = "appearance-theme-select-content";

    for (dark, mode, option, inset, open_field, popup, page) in [
        (
            false,
            ThemeMode::Light,
            "option0",
            "#ffffffff",
            "#e8eef6ff",
            "#f1f5f9ff",
            "#f6f8fbff",
        ),
        (
            true,
            ThemeMode::Dark,
            "option1",
            "#0a0d14ff",
            "#161b28ff",
            "#0e121bff",
            "#0b0e14ff",
        ),
    ] {
        let mut scene = AuditState::scene();
        scene.dark = dark;
        scene.theme.mode = mode;
        let mut rt = rt(scene);
        let bounds = |rt: &Runtime<AuditState>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
        };
        let escape = |rt: &mut Runtime<AuditState>| {
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            settle(rt);
        };
        let closed_rect = bounds(&rt, SCHEME).rect;
        assert_eq!(bounds(&rt, SCHEME).fill.hex(), inset);

        press(&mut rt, SCHEME);
        rt.pointer_move(900.0, 620.0);
        settle(&mut rt);
        assert_eq!(rt.state.open, Some(0));
        let frame = bounds(&rt, SCHEME_POPUP);
        assert_eq!(frame.fill.hex(), popup);
        assert_eq!(bounds(&rt, SCHEME).rect, closed_rect);
        assert_eq!(bounds(&rt, SCHEME).fill.hex(), open_field);
        assert!(bounds(&rt, option).focused);
        assert!(!has(&rt, PACK_POPUP));

        escape(&mut rt);
        assert_eq!(rt.state.open, None);
        assert!(!has(&rt, SCHEME_POPUP));
        assert!(bounds(&rt, SCHEME).focused);
        assert_eq!(bounds(&rt, SCHEME).fill.hex(), inset);

        press(&mut rt, PACK);
        assert_eq!(rt.state.open, Some(1));
        assert_eq!(bounds(&rt, PACK_POPUP).fill.hex(), page);
        escape(&mut rt);
        assert_eq!(rt.state.theme.mode, mode);
        assert!(rt.state.mode_writes.is_empty());
        assert!(rt.state.pack_writes.is_empty());
    }
}

#[test]
fn keyboard_opens_the_appearance_field_commits_one_mode_and_returns_focus() {
    use rune::{Key, KeyEvent, Mods};

    for dark in [false, true] {
        let mut scene = AuditState::scene();
        scene.pack_adapter_enabled = false;
        scene.dark = dark;
        scene.theme.mode = ThemeMode::Light;
        let mut rt = rt(scene);
        const TRIGGER: &str = "appearance-color-scheme-select-trigger";
        let focused = |rt: &Runtime<AuditState>| {
            rt.elements()
                .into_iter()
                .find(|e| e.focused && !e.exiting)
                .and_then(|e| e.key)
        };
        let key = |rt: &mut Runtime<AuditState>, key| {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            settle(rt);
        };

        for _ in 0..8 {
            if focused(&rt).as_deref() == Some(TRIGGER) {
                break;
            }
            key(&mut rt, Key::Tab);
        }
        assert_eq!(focused(&rt).as_deref(), Some(TRIGGER));
        key(&mut rt, Key::Enter);
        assert_eq!(rt.state.open, Some(0));
        assert!(has(&rt, "appearance-color-scheme-select-content"));
        assert_eq!(focused(&rt).as_deref(), Some("option0"));
        assert!(rt.state.mode_writes.is_empty());
        key(&mut rt, Key::Down);
        assert_eq!(focused(&rt).as_deref(), Some("option1"));
        key(&mut rt, Key::Enter);
        assert_eq!(rt.state.theme.mode, ThemeMode::Dark);
        assert_eq!(rt.state.mode_writes, vec![ThemeMode::Dark]);
        assert_eq!(rt.state.open, None);
        assert_eq!(focused(&rt).as_deref(), Some(TRIGGER));
        key(&mut rt, Key::Down);
        assert_eq!(rt.state.open, Some(0));
        key(&mut rt, Key::Escape);
        assert_eq!(rt.state.open, None);
        assert_eq!(focused(&rt).as_deref(), Some(TRIGGER));
        assert_eq!(rt.state.mode_writes, vec![ThemeMode::Dark]);
        assert!(rt.state.pack_writes.is_empty());
    }
}

#[test]
fn mounted_appearance_title_hint_uses_original_muted_ink_only() {
    for (dark, muted, secondary) in [
        (false, "#8498afff", "#58708dff"),
        (true, "#5f6879ff", "#8b94a7ff"),
    ] {
        let mut scene = AuditState::scene();
        scene.dark = dark;
        scene.pack_adapter_enabled = false;
        let rt = rt(scene);
        let nodes = rt.elements();
        let mark = nodes
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("appearance-section-title-hint-mark"))
            .expect("live Appearance heading help mark");
        let ink_under = |root: &str, value: &str| {
            nodes
                .iter()
                .find(|e| {
                    !e.exiting && e.path.starts_with(root) && e.text.as_deref() == Some(value)
                })
                .and_then(|e| e.text_color)
                .expect("rendered foreground")
                .hex()
        };
        assert_eq!([mark.rect[2], mark.rect[3]], [16.0, 16.0]);
        assert_eq!(ink_under(&(mark.path.clone() + "/"), "?"), muted);
        let scheme = nodes
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("appearance-section-scheme-row-label"))
            .expect("live scheme setting label");
        let scheme_label = datazen_ui::i18n::t("settings.colorScheme");
        assert_eq!(
            ink_under(&(scheme.path.clone() + "/"), scheme_label),
            secondary
        );
        assert!(rt.state.mode_writes.is_empty() && rt.state.pack_writes.is_empty());
    }
}

#[test]
fn reserved_appearance_help_is_real_and_keeps_the_settings_row_stable() {
    let mut scene = AuditState::scene();
    scene.pack_adapter_enabled = false;
    let mut rt = rt(scene);
    let bounds = |rt: &Runtime<AuditState>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
    };
    let title = bounds(&rt, "appearance-section-more-label");
    let mark = bounds(&rt, "appearance-section-more-mark");
    let pack = bounds(&rt, "appearance-builtin-theme-status");
    assert_eq!(title.rect[3], 20.0);
    assert_eq!([mark.rect[2], mark.rect[3]], [16.0, 16.0]);
    assert!((mark.rect[0] - title.rect[0] - title.rect[2] - 4.0).abs() < 0.51);
    assert!(!mark.focusable);
    let hint = datazen_ui::i18n::t("settings.appearance.morePlaceholder");
    assert_eq!(mark.help.as_deref(), Some(hint));
    assert!(rt.help_tooltip().is_none(), "no hover tooltip while idle");

    let (x, y) = rt.find("appearance-section-more-mark").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.0);
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
    let (tip, tip_rect) = rt
        .help_tooltip()
        .expect("hover shows the real Rune tooltip");
    assert_eq!(tip, hint);
    assert!(
        tip_rect[1] + tip_rect[3] < mark.rect[1],
        "help opens above the reserved row"
    );
    assert_eq!(
        bounds(&rt, "appearance-builtin-theme-status").rect,
        pack.rect
    );
    assert!(rt.state.mode_writes.is_empty());
    assert!(rt.state.pack_writes.is_empty());

    rt.pointer_move(900.0, 620.0);
    settle(&mut rt);
    assert!(rt.help_tooltip().is_none());
}

#[test]
fn builtin_only_host_reports_palette_without_offering_pack_changes() {
    let mut scene = AuditState::scene();
    scene.pack_adapter_enabled = false;
    let mut rt = rt(scene);
    let bounds = |rt: &Runtime<AuditState>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|entry| !entry.exiting && entry.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{key} is laid out"))
    };
    let scheme = bounds(&rt, "appearance-color-scheme-select-trigger");
    let status = bounds(&rt, "appearance-builtin-theme-status");
    let footer = bounds(&rt, "appearance-section-more");
    assert!(!has(&rt, "appearance-theme-select-trigger"));
    assert!(option_text(&rt, "内置默认"));
    assert!(!status.focusable);
    assert_ne!(status.role, "combobox");
    assert_eq!(scheme.rect[3], 36.0);
    assert_eq!(status.rect[3], scheme.rect[3]);
    assert_eq!(status.rect[0], scheme.rect[0]);
    assert_eq!(status.rect[2], scheme.rect[2]);
    assert!((status.rect[1] - scheme.rect[1] - scheme.rect[3] - 16.0).abs() < 0.5);
    assert!((footer.rect[1] - status.rect[1] - status.rect[3] - 32.0).abs() < 0.5);

    press(&mut rt, "appearance-builtin-theme-status");
    assert!(rt.state.open.is_none());
    assert!(rt.state.pack_writes.is_empty());
    press(&mut rt, "appearance-color-scheme-select-trigger");
    press(&mut rt, "option2");
    assert_eq!(rt.state.mode_writes, vec![ThemeMode::System]);
    assert!(rt.state.pack_writes.is_empty());
}

#[test]
fn unsupported_pack_is_not_misrepresented_as_the_builtin_palette() {
    let mut scene = AuditState::scene();
    scene.pack_adapter_enabled = false;
    scene.theme.pack_id = Some(encode_wapp_theme_pack_id("acme.bill-audit", "solar"));
    let rt = rt(scene);
    assert!(!has(&rt, "appearance-builtin-theme-status"));
    assert!(!has(&rt, "appearance-theme-select-trigger"));
    assert!(has(&rt, "appearance-color-scheme-select-trigger"));
}

#[test]
fn the_theme_list_holds_enabled_wapps_themes_only() {
    let mut scene = AuditState::scene();
    scene
        .wapps
        .push(wapp("acme.disabled-themes", false, &[("ghost", "Ghost")]));
    let mut rt = rt(scene);
    press(&mut rt, "appearance-theme-select-trigger");
    assert!(option_text(&rt, "Midnight Blue"));
    assert!(option_text(&rt, "Solar"));
    assert!(
        !option_text(&rt, "Ghost"),
        "disabled wapp themes are hidden"
    );
}

#[test]
fn picking_a_theme_writes_the_encoded_pack_id() {
    let mut rt = rt(AuditState::scene());
    press(&mut rt, "appearance-theme-select-trigger");
    press(&mut rt, "option1");
    let state = rt.state.clone();
    assert_eq!(state.pack_writes.len(), 1);
    match &state.pack_writes[0] {
        PackChoice::Pack(id) => {
            assert_eq!(
                id,
                &encode_wapp_theme_pack_id("acme.bill-audit", "midnight-blue")
            )
        }
        other => panic!("a pack pick, not {other:?}"),
    }
    assert_eq!(state.theme.mode, ThemeMode::Dark);
}

#[test]
fn picking_the_builtin_writes_none() {
    let mut scene = AuditState::scene();
    scene.theme.pack_id = Some(encode_wapp_theme_pack_id("acme.bill-audit", "solar"));
    let mut rt = rt(scene);
    press(&mut rt, "appearance-theme-select-trigger");
    press(&mut rt, "option0");
    let state = rt.state.clone();
    assert_eq!(state.pack_writes, vec![PackChoice::Builtin]);
    assert!(state.theme.pack_id.is_none());
}

#[test]
fn picking_the_active_theme_is_a_no_op() {
    let mut scene = AuditState::scene();
    scene.theme.pack_id = Some(encode_wapp_theme_pack_id("acme.bill-audit", "solar"));
    let mut rt = rt(scene);
    press(&mut rt, "appearance-theme-select-trigger");
    press(&mut rt, "option2");
    assert!(
        rt.state.pack_writes.is_empty(),
        "the guard rejected the no-op"
    );
}

#[test]
fn picking_a_mode_writes_it() {
    let mut scene = AuditState::scene();
    scene.theme.pack_id = Some(encode_wapp_theme_pack_id("acme.bill-audit", "solar"));
    let mut rt = rt(scene);
    press(&mut rt, "appearance-color-scheme-select-trigger");
    press(&mut rt, "option2");
    let state = rt.state.clone();
    assert_eq!(state.mode_writes, vec![ThemeMode::System]);
    assert_eq!(state.theme.mode, ThemeMode::System);
    assert!(state.theme.pack_id.is_some());
}

#[test]
fn an_apply_failure_shows_the_error_line() {
    let mut scene = AuditState::scene();
    scene.error = Some("tokens.css missing".to_owned());
    let errored = rt(scene);
    assert!(has(&errored, "appearance-error"));
    assert!(text_of(&errored, "appearance-error").contains("tokens.css missing"));
    assert!(text_of(&errored, "appearance-error").contains("应用主题失败"));
}

#[test]
fn the_orphan_hint_shows_for_a_missing_theme() {
    let mut scene = AuditState::scene();
    scene.theme.pack_id = Some(encode_wapp_theme_pack_id("acme.gone-plugin", "vanished"));
    let orphan = rt(scene);
    assert!(has(&orphan, "appearance-orphan-hint"));
    assert!(!text_of(&orphan, "appearance-orphan-hint").is_empty());
    let offered = rt(AuditState::scene());
    assert!(!has(&offered, "appearance-orphan-hint"));
}

#[test]
fn the_empty_theme_list_hides_the_pack_hint_tooltip() {
    let mut scene = AuditState::scene();
    scene.wapps = vec![wapp("acme.no-themes", true, &[])];
    let bare = rt(scene);
    assert!(has(&bare, "appearance-section-pack-row-hint-mark"));
    let themed = rt(AuditState::scene());
    assert!(!has(&themed, "appearance-section-pack-row-hint-mark"));
}
