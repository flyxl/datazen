//! T369 audit: the PromptSettingsSection port, verified against the
//! React source re-read line by line
//! (`windows/settings/PromptSettingsSection.tsx` — no React test file;
//! the expectations are re-derived from its JSX and handlers).
//! Element evidence comes from `Runtime::elements()`, presses go
//! through real pointer events (the `ai_settings_section_audit`
//! harness pattern).

use std::rc::Rc;

use datazen_ui::commands::ai::wire::{
    prompt_list_request, prompt_remove_override_request, prompt_set_override_request,
    PromptOverrideEntry,
};
use datazen_ui::hooks::confirm_dialog::ConfirmDialogHost;
use datazen_ui_api::native_prompts::{
    NativePromptChange, NativePromptRequest, NativePromptView, PromptInfo, PromptScenario,
    PromptSource,
};
use rune::{col, El, Env, Runtime, TextEdit};

use datazen_ui::views::prompt_settings_section::{
    scenario_variables, PromptSettingsSection, PromptSettingsSectionState, PROMPT_ALL_DRIVERS,
    PROMPT_FEEDBACK_WINDOW, PROMPT_PREVIEW_CUT,
};

fn info(scenario: PromptScenario, source: PromptSource, system: &str) -> PromptInfo {
    PromptInfo {
        scenario,
        label: format!("{scenario:?}"),
        source,
        system: system.to_owned(),
        default_system: "default".to_owned(),
    }
}

// A component audit supplies a host reply with explicitly authored fixture
// scopes. No production state infers reset rights from a preview badge.
fn fixture_view(prompts: Vec<PromptInfo>) -> NativePromptView {
    let resettable = prompts
        .iter()
        .filter(|prompt| prompt.source == PromptSource::User)
        .map(|prompt| prompt.scenario)
        .collect();
    NativePromptView {
        prompts,
        resettable,
    }
}

fn deliver_fixture_prompts(section: &mut PromptSettingsSectionState, prompts: Vec<PromptInfo>) {
    section.accept_delivery(fixture_view(prompts), None, 0.0);
}

fn accept_fixture_reply(
    section: &mut PromptSettingsSectionState,
    request: NativePromptRequest,
    now: f64,
) {
    assert_eq!(request.driver, section.driver_type);
    let mut prompts = std::mem::take(&mut section.prompts);
    let key = match request.change {
        NativePromptChange::Save { scenario, system } => {
            let prompt = prompts
                .iter_mut()
                .find(|prompt| prompt.scenario == scenario)
                .unwrap();
            prompt.system = system;
            prompt.source = PromptSource::User;
            "settings.prompts.saved"
        }
        NativePromptChange::Reset { scenario } => {
            let prompt = prompts
                .iter_mut()
                .find(|prompt| prompt.scenario == scenario)
                .unwrap();
            prompt.system = prompt.default_system.clone();
            prompt.source = PromptSource::Default;
            "settings.prompts.resetDone"
        }
        NativePromptChange::List => panic!("fixture reply requires a save or reset"),
    };
    // The same real state reducer handles a typed accepted reply. This test
    // fixture is not a second production save/reset implementation.
    section.accept_delivery(fixture_view(prompts), Some(key), now);
}

#[derive(Clone)]
struct AuditState {
    section: PromptSettingsSectionState,
    dark: bool,
    now: f64,
    // the host's records
    driver_types: Vec<String>,
    edit_begun: Vec<usize>,
    saves: usize,
    resets_begun: Vec<usize>,
    resets_resolved: Vec<bool>,
    // the seeded system text the host's "typing" produces
    typed_system: String,
}

impl AuditState {
    fn empty() -> Self {
        Self {
            section: PromptSettingsSectionState::new(),
            dark: true,
            now: 100.0,
            driver_types: Vec::new(),
            edit_begun: Vec::new(),
            saves: 0,
            resets_begun: Vec::new(),
            resets_resolved: Vec::new(),
            typed_system: String::new(),
        }
    }
}

fn view(s: &AuditState, _cx: &mut rune::Cx<AuditState>) -> El {
    let mut layer = Vec::new();
    let drivers: Vec<(String, String)> = vec![
        ("postgres".to_owned(), "PostgreSQL".to_owned()),
        ("mysql".to_owned(), "MySQL".to_owned()),
    ];
    let section = PromptSettingsSection::<AuditState>::new(
        &s.section,
        s.dark,
        s.now,
        &drivers,
        |s: &mut AuditState| &mut s.section.edit_system,
    )
    .on_set_driver_type(|s, value| {
        s.driver_types.push(value.clone());
        s.section.set_driver_type(&value);
    })
    .on_toggle_driver_select(|s| s.section.open_driver_select = !s.section.open_driver_select)
    .on_close_driver_select(|s| s.section.open_driver_select = false)
    .on_begin_edit(|s, idx| {
        s.edit_begun.push(idx);
        s.section.begin_edit(idx);
    })
    .on_resize_draft(|s, idx, height| s.section.resize_draft(idx, height))
    .on_save(|s| {
        if let Some(request) = s.section.save_request() {
            s.saves += 1;
            accept_fixture_reply(&mut s.section, request, s.now);
        }
    })
    .on_begin_reset(|s, idx| {
        s.resets_begun.push(idx);
        let _ = s.section.begin_reset(idx);
    })
    .build(&mut layer);
    // The component no longer mounts a competing dialog; this audit uses the
    // shared modal host as an outer layer, as the real Settings owner does.
    let id = s.section.confirm.pending_id;
    ConfirmDialogHost::<AuditState>::new(&s.section.confirm)
        .on_resolved(move |s, ok| {
            s.resets_resolved.push(ok);
            if let Some(request) = s.section.answer_reset_plan(id, ok) {
                accept_fixture_reply(&mut s.section, request, s.now);
            }
        })
        .build(s.dark, &mut layer);
    col().max_w(720.0).h_full().child(section).children(layer)
}

fn rt(scene: AuditState) -> Runtime<AuditState> {
    let mut rt = Runtime::new(
        scene,
        view,
        (960.0, 1600.0),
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

// ---- the pure rules ----------------------------------------------------------

/// `SCENARIO_VARIABLES`, verbatim.
#[test]
fn the_scenario_variables_table_is_verbatim() {
    use PromptScenario as P;
    assert_eq!(
        scenario_variables(P::Nl2sql),
        ["db_type", "version", "schema", "recent"]
    );
    assert_eq!(scenario_variables(P::Diagnose), ["db_type", "schema"]);
    assert_eq!(scenario_variables(P::NlFilter), ["db_type", "columns"]);
    assert_eq!(
        scenario_variables(P::SchemaDocSelectTables),
        ["db_type", "table_names"]
    );
    assert_eq!(scenario_variables(P::SchemaDoc), ["db_type", "schema"]);
    assert_eq!(
        scenario_variables(P::ConnectionDiagnose),
        Vec::<&str>::new()
    );
    assert_eq!(scenario_variables(P::QuerySummary), Vec::<&str>::new());
    assert_eq!(scenario_variables(P::ExplainAnalysis), ["db_type"]);
    assert_eq!(scenario_variables(P::Chat), Vec::<&str>::new());
    assert_eq!(
        scenario_variables(P::WorkflowGenerate),
        ["db_type", "schema", "connections"]
    );
    assert_eq!(PROMPT_PREVIEW_CUT, 260);
    assert_eq!(PROMPT_FEEDBACK_WINDOW, 2.0);
    assert_eq!(PROMPT_ALL_DRIVERS, "*");
}

/// The list request: the `*` sentinel rides as `null`.
#[test]
fn the_list_request_maps_the_sentinel_to_null() {
    let state = PromptSettingsSectionState::new();
    assert_eq!(state.driver_type, "*");
    let request = state.native_request(NativePromptChange::List);
    assert_eq!(request.driver, "*");
    assert_eq!(request.change, NativePromptChange::List);
    assert_eq!(
        prompt_list_request(None).value["driverType"],
        serde_json::Value::Null
    );
    let mut state = PromptSettingsSectionState::new();
    state.set_driver_type("postgres");
    let request = state.native_request(NativePromptChange::List);
    assert_eq!(request.driver, "postgres");
    assert_eq!(
        prompt_list_request(Some(&request.driver)).value["driverType"],
        "postgres"
    );
}

/// `handleSave`'s entry build and the 2s feedback window.
#[test]
fn the_save_builds_the_entry_and_arms_the_feedback() {
    let mut state = PromptSettingsSectionState::new();
    state.set_driver_type("mysql");
    deliver_fixture_prompts(
        &mut state,
        vec![info(PromptScenario::Nl2sql, PromptSource::Default, "base")],
    );
    state.begin_edit(0);
    state.edit_system = TextEdit::new("my override".to_owned());
    let request = state.save_request().expect("the save builds");
    let NativePromptChange::Save { scenario, system } = &request.change else {
        panic!("the typed request is a save");
    };
    assert_eq!(request.driver, "mysql", "the CURRENT filter rides");
    assert_eq!(*scenario, PromptScenario::Nl2sql);
    assert_eq!(system, "my override");
    // Preserve the old wire oracle independently of the real native request.
    let wire = prompt_set_override_request(&PromptOverrideEntry {
        driver_type: request.driver.clone(),
        scenario: *scenario,
        system: system.clone(),
    });
    assert_eq!(wire.value["entry"]["driverType"], "mysql");
    assert_eq!(wire.value["entry"]["scenario"], "nl2sql");
    assert_eq!(state.editing_idx, Some(0), "no optimistic close");
    assert_eq!(state.feedback(100.0), None, "no optimistic success");
    accept_fixture_reply(&mut state, request, 100.0);
    assert_eq!(state.editing_idx, None, "the form closed on accepted reply");
    assert_eq!(state.feedback_key, Some("settings.prompts.saved"));
    assert_eq!(state.feedback(101.9), Some("settings.prompts.saved"));
    assert_eq!(state.feedback(102.0), None, "the window closes at +2s");
    // No open edit: nothing saves.
    assert!(state.save_request().is_none());
}

/// `handleReset`: the confirm gates the removal; a non-user source
/// never resets.
#[test]
fn the_reset_gates_on_the_confirm() {
    let mut state = PromptSettingsSectionState::new();
    state.set_driver_type("postgres");
    deliver_fixture_prompts(
        &mut state,
        vec![
            info(PromptScenario::Chat, PromptSource::User, "mine"),
            info(PromptScenario::Diagnose, PromptSource::Default, "stock"),
        ],
    );
    // A default source never resets (the button's rule).
    assert!(!state.begin_reset(1));
    assert!(!state.confirm.is_open(), "no dialog for a non-user source");
    // A user source opens the warning confirm.
    assert!(state.begin_reset(0), "the dialog opens, no request yet");
    assert!(state.confirm.is_open());
    assert_eq!(
        state.pending_reset,
        Some(NativePromptRequest {
            driver: "postgres".into(),
            change: NativePromptChange::Reset {
                scenario: PromptScenario::Chat
            },
        })
    );
    // A cancelled confirm removes nothing.
    assert!(state
        .answer_reset_plan(state.confirm.pending_id, false)
        .is_none());
    assert!(state.pending_reset.is_none());
    assert!(!state.confirm.is_open());
    assert_eq!(state.feedback(100.5), None, "no feedback on cancel");
    // A confirmed one proceeds with the removal + the resetDone line.
    assert!(state.begin_reset(0));
    // The old standalone contract captured scope before confirmation.
    state.set_driver_type("mysql");
    let request = state
        .answer_reset_plan(state.confirm.pending_id, true)
        .expect("the typed removal is authorized for the original scope");
    assert_eq!(request.driver, "postgres");
    assert_eq!(
        request.change,
        NativePromptChange::Reset {
            scenario: PromptScenario::Chat
        }
    );
    let wire = prompt_remove_override_request(&request.driver, PromptScenario::Chat);
    assert_eq!(wire.value["driverType"], "postgres");
    assert_eq!(wire.value["scenario"], "chat");
    assert_eq!(state.feedback(200.0), None, "no optimistic reset success");
    state.set_driver_type("postgres");
    accept_fixture_reply(&mut state, request, 200.0);
    assert_eq!(state.feedback(200.5), Some("settings.prompts.resetDone"));
}

/// The load answer closes any open edit.
#[test]
fn the_load_answer_closes_the_edit() {
    let mut state = PromptSettingsSectionState::new();
    deliver_fixture_prompts(
        &mut state,
        vec![info(PromptScenario::Chat, PromptSource::User, "x")],
    );
    state.begin_edit(0);
    assert_eq!(state.editing_idx, Some(0));
    deliver_fixture_prompts(
        &mut state,
        vec![info(PromptScenario::Chat, PromptSource::User, "x")],
    );
    assert_eq!(state.editing_idx, None, "loadPrompts resets the edit");
}

#[test]
fn inherited_user_preview_has_no_reset_authority_without_the_exact_host_scope() {
    let mut scene = AuditState::empty();
    scene.section.accept_delivery(
        NativePromptView {
            prompts: vec![info(PromptScenario::Chat, PromptSource::User, "inherited")],
            resettable: vec![],
        },
        None,
        0.0,
    );
    assert!(!scene.section.begin_reset(0));
    assert!(scene.section.pending_reset.is_none());
    let rt = rt(scene);
    assert!(has(&rt, "prompt-card-chat-preview"));
    assert!(!has(&rt, "prompt-card-chat-reset"));
}

#[test]
fn outer_modal_cancel_and_confirm_share_the_typed_reset_plan() {
    let mut scene = AuditState::empty();
    deliver_fixture_prompts(
        &mut scene.section,
        vec![info(PromptScenario::Chat, PromptSource::User, "mine")],
    );
    let mut rt = rt(scene);
    press(&mut rt, "prompt-card-chat-reset");
    assert!(has(&rt, "confirm-dialog-ok"));
    assert_eq!(rt.state.section.prompts[0].system, "mine");
    press(&mut rt, "confirm-dialog-cancel");
    assert!(rt.state.section.pending_reset.is_none());
    assert_eq!(rt.state.section.prompts[0].system, "mine");
    assert!(!has(&rt, "prompt-settings-feedback"));
    press(&mut rt, "prompt-card-chat-reset");
    press(&mut rt, "confirm-dialog-ok");
    assert!(rt.state.section.pending_reset.is_none());
    assert_eq!(rt.state.section.prompts[0].system, "default");
    assert_eq!(rt.state.resets_resolved, [false, true]);
    assert!(has(&rt, "prompt-settings-feedback"));
}

// ---- the element evidence ------------------------------------------------------

/// The mount shape: the driver row, the cards with their badges, the
/// user-only reset button, the preview cut.
#[test]
fn mount_renders_the_cards_by_source() {
    let mut scene = AuditState::empty();
    deliver_fixture_prompts(
        &mut scene.section,
        vec![
            info(
                PromptScenario::Nl2sql,
                PromptSource::Default,
                "default text",
            ),
            info(PromptScenario::Chat, PromptSource::User, "user text"),
            info(
                PromptScenario::ExplainAnalysis,
                PromptSource::Driver,
                "driver text",
            ),
        ],
    );
    let rt = rt(scene);
    assert!(has(&rt, "prompt-settings-section"));
    assert!(has(&rt, "prompt-settings-driver-trigger"));
    for scenario in ["nl2sql", "chat", "explain_analysis"] {
        assert!(has(&rt, &format!("prompt-card-{scenario}")));
        assert!(has(&rt, &format!("prompt-card-{scenario}-source")));
        assert!(has(&rt, &format!("prompt-card-{scenario}-preview")));
    }
    // Only the user source carries the reset button.
    assert!(has(&rt, "prompt-card-chat-reset"));
    assert!(!has(&rt, "prompt-card-nl2sql-reset"));
    assert!(!has(&rt, "prompt-card-explain_analysis-reset"));
    // Every card has the edit button.
    for scenario in ["nl2sql", "chat", "explain_analysis"] {
        assert!(has(&rt, &format!("prompt-card-{scenario}-edit")));
    }
}

/// The original card's box includes its border; badges use the translated
/// label rather than the translation key shown by the old generic badge.
#[test]
fn source_pills_are_localized_and_card_border_reserves_layout() {
    let rows = [
        (
            PromptScenario::Nl2sql,
            PromptSource::Default,
            "nl2sql",
            "default",
        ),
        (PromptScenario::Chat, PromptSource::User, "chat", "user"),
        (
            PromptScenario::ExplainAnalysis,
            PromptSource::Driver,
            "explain_analysis",
            "driver",
        ),
    ];
    for dark in [false, true] {
        let mut scene = AuditState::empty();
        scene.dark = dark;
        deliver_fixture_prompts(
            &mut scene.section,
            rows.iter()
                .map(|&(scenario, source, _, _)| info(scenario, source, "preview line"))
                .collect(),
        );
        let rt = rt(scene);
        let elements = rt.elements();
        let element = |key: &str| {
            elements
                .iter()
                .find(|el| !el.exiting && el.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
        };
        let mut previous_bottom: Option<f32> = None;
        for &(_, _, scenario, source) in &rows {
            let base = format!("prompt-card-{scenario}");
            let source_label = format!("settings.prompts.source.{source}");
            let badge = element(&format!("{base}-source")).rect;
            let label = element(&format!("{base}-source-text"));
            let expected = datazen_ui::i18n::t(&source_label);
            assert_ne!(expected, source_label.as_str());
            assert_eq!(label.text.as_deref(), Some(expected));
            assert!((badge[3] - 19.0).abs() <= 0.25, "{badge:?}");

            let card = element(&base).rect;
            let head = element(&format!("{base}-head")).rect;
            let preview = element(&format!("{base}-preview-box")).rect;
            assert!(
                (head[0] - card[0] - 13.0).abs() <= 0.25,
                "{head:?} {card:?}"
            );
            assert!(
                (head[1] - card[1] - 13.0).abs() <= 0.25,
                "{head:?} {card:?}"
            );
            assert!(
                (card[1] + card[3] - preview[1] - preview[3] - 13.0).abs() <= 0.25,
                "{preview:?} {card:?}"
            );
            if let Some(previous_bottom) = previous_bottom {
                assert!((card[1] - previous_bottom - 8.0).abs() <= 0.25, "{card:?}");
            }
            previous_bottom = Some(card[1] + card[3]);
        }
    }
}

/// The edit flow: pencil → form with the seeded field → save.
#[test]
fn the_edit_flow_renders_and_saves() {
    let mut scene = AuditState::empty();
    deliver_fixture_prompts(
        &mut scene.section,
        vec![info(
            PromptScenario::Nl2sql,
            PromptSource::Default,
            "base template",
        )],
    );
    let mut rt = rt(scene);
    assert!(!has(&rt, "prompt-card-nl2sql-form"));
    press(&mut rt, "prompt-card-nl2sql-edit");
    assert!(has(&rt, "prompt-card-nl2sql-form"));
    assert!(has(&rt, "prompt-edit-system"));
    assert!(has(&rt, "prompt-edit-save"));
    assert!(has(&rt, "prompt-edit-cancel"));
    assert_eq!(
        rt.state.section.edit_system.text, "base template",
        "the seed"
    );
    press(&mut rt, "prompt-edit-save");
    assert_eq!(rt.state.saves, 1);
    assert!(!has(&rt, "prompt-card-nl2sql-form"), "the form closed");
    assert!(has(&rt, "prompt-settings-feedback"), "the saved line shows");
}

#[test]
fn overflowing_preview_has_its_own_idle_thumb_and_fitting_preview_has_no_gutter() {
    fn rect(rt: &Runtime<AuditState>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
            .rect
    }
    for dark in [false, true] {
        let mut scene = AuditState::empty();
        scene.dark = dark;
        deliver_fixture_prompts(
            &mut scene.section,
            vec![
                info(
                    PromptScenario::Nl2sql,
                    PromptSource::Default,
                    &"a line\n".repeat(18),
                ),
                info(PromptScenario::Chat, PromptSource::Default, "one line"),
            ],
        );
        let mut rt = rt(scene);
        rt.set_system_scroll_bars(rune::ScrollBars::WhenScrolling);
        settle(&mut rt);
        let outer = rect(&rt, "prompt-card-nl2sql-preview-box");
        let thumb = rect(&rt, "prompt-card-nl2sql-preview-box-scrollbar-thumb");
        let start = rect(&rt, "prompt-card-nl2sql-preview");
        let short_box = rect(&rt, "prompt-card-chat-preview-box");
        let short = rect(&rt, "prompt-card-chat-preview");
        assert_eq!(outer[3], 96.0);
        assert_eq!(start[2], outer[2] - 16.0 - 9.0);
        assert_eq!(thumb[2], 5.0);
        assert!(thumb[3] >= 20.0 && thumb[3] < outer[3] - 4.0);
        assert_eq!(
            rect(&rt, "prompt-card-chat-preview-box-scrollbar")[2..],
            [0.0, 0.0]
        );
        assert_eq!(short[2], short_box[2] - 16.0);
        assert!(short_box[3] < 96.0);

        let x = thumb[0] + 2.0;
        let y = thumb[1] + thumb[3] / 2.0;
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(x, outer[1] + outer[3] - 1.0);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x, outer[1] + outer[3] - 1.0);
        settle(&mut rt);
        assert!(rect(&rt, "prompt-card-nl2sql-preview")[1] < start[1] - 20.0);
        assert_eq!(
            rect(&rt, "prompt-card-chat-preview"),
            short,
            "only the touched preview moves"
        );
    }
}

#[test]
fn resizing_the_light_prompt_draft_keeps_focus_and_resets_for_the_next_edit() {
    fn one(rt: &Runtime<AuditState>, key: &str) -> rune::ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
    }
    fn drag(rt: &mut Runtime<AuditState>, dy: f32) {
        let [x, y, w, h] = one(rt, "prompt-edit-system-resize").rect;
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_move(x, y + dy);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x, y + dy);
        settle(rt);
    }
    let mut scene = AuditState::empty();
    scene.dark = false;
    let original = "example 模板\n".repeat(28);
    deliver_fixture_prompts(
        &mut scene.section,
        vec![
            info(PromptScenario::Nl2sql, PromptSource::Default, &original),
            info(PromptScenario::Chat, PromptSource::Default, "another draft"),
        ],
    );
    let mut rt = Runtime::new(scene, view, (960.0, 900.0), Env::new(false, 1.0));
    rt.frame(0.0);
    press(&mut rt, "prompt-card-nl2sql-edit");
    let before = one(&rt, "prompt-edit-system-scroll").rect;
    let save_before = one(&rt, "prompt-edit-save").rect;
    assert_eq!(before[3], 146.0);
    // Click visible input ink rather than the center of its full hidden
    // text extent; this is the same target a real user can reach.
    rt.pointer_down(before[0] + 30.0, before[1] + 30.0);
    rt.pointer_up(before[0] + 30.0, before[1] + 30.0);
    settle(&mut rt);
    assert!(one(&rt, "prompt-edit-system").focused);
    drag(&mut rt, 97.0);
    let after = one(&rt, "prompt-edit-system-scroll").rect;
    assert_eq!(after, [before[0], before[1], before[2], 243.0]);
    assert_eq!(one(&rt, "prompt-edit-save").rect[1] - save_before[1], 97.0);
    assert!(one(&rt, "prompt-edit-system").focused);
    assert_eq!(rt.state.section.edit_system.text, original);
    assert_eq!(rt.state.saves, 0);
    drag(&mut rt, -180.0);
    assert_eq!(one(&rt, "prompt-edit-system-scroll").rect[3], 120.0);
    assert_eq!(rt.state.section.edit_system.text, original);
    rt.update(|s, _| s.section.cancel_edit());
    settle(&mut rt);
    assert!(!has(&rt, "prompt-edit-system-resize"));
    press(&mut rt, "prompt-card-chat-edit");
    assert_eq!(one(&rt, "prompt-edit-system-scroll").rect[3], 146.0);
    assert_eq!(rt.state.section.edit_system.text, "another draft");
    assert_eq!(rt.state.saves, 0);
}

#[test]
fn preview_cuts_at_a_unicode_character_and_keeps_the_full_edit() {
    let base = "数".repeat(PROMPT_PREVIEW_CUT - 1) + "😀";
    for tail in ["", "余下的内容"] {
        let system = base.clone() + tail;
        let mut scene = AuditState::empty();
        deliver_fixture_prompts(
            &mut scene.section,
            vec![info(PromptScenario::Nl2sql, PromptSource::User, &system)],
        );
        let mut rt = rt(scene);
        let preview = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("prompt-card-nl2sql-preview"))
            .and_then(|e| e.text);
        let expected = if tail.is_empty() {
            base.clone()
        } else {
            base.clone() + "…"
        };
        assert_eq!(preview, Some(expected));
        press(&mut rt, "prompt-card-nl2sql-edit");
        assert_eq!(rt.state.section.edit_system.text, system);
    }
}
