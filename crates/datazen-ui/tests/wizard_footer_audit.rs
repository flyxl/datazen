
use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::i18n::t;
use datazen_ui::views::onboarding::onboarding_layout::WIZARD_FOOTER_HEIGHT;
use datazen_ui::views::onboarding::onboarding_window::OnboardingWindow;
use datazen_ui::views::onboarding::onboarding_wizard::{OnboardingWizard, Step};
use datazen_ui::views::onboarding::wizard_footer::WizardFooter;

const W: f32 = 960.0;
const H: f32 = 720.0;

#[derive(Clone)]
struct Scene {
    step: Step,
    can_continue: bool,
    show_continue: bool,
    show_finish: bool,
    busy: bool,
    standalone: bool,
    dark: bool,
    skip_fired: usize,
    back_fired: usize,
    continue_fired: usize,
    finish_fired: usize,
}

fn base() -> Scene {
    Scene {
        step: Step::S0,
        can_continue: false,
        show_continue: false,
        show_finish: false,
        busy: false,
        standalone: false,
        dark: true,
        skip_fired: 0,
        back_fired: 0,
        continue_fired: 0,
        finish_fired: 0,
    }
}

fn footer(s: &Scene) -> El {
    WizardFooter::<Scene>::new(s.step)
        .can_continue(s.can_continue)
        .show_continue(s.show_continue)
        .show_finish(s.show_finish)
        .busy(s.busy)
        .on_skip(|s: &mut Scene| s.skip_fired += 1)
        .on_back(|s: &mut Scene| s.back_fired += 1)
        .on_continue(|s: &mut Scene| s.continue_fired += 1)
        .on_finish(|s: &mut Scene| s.finish_fired += 1)
        .build(s.dark)
}

fn view(s: &Scene, _cx: &mut Cx<Scene>) -> El {
    let footer = footer(s);
    if s.standalone {
        return col().key("footer-standalone").w_full().child(footer);
    }
    let wizard = OnboardingWizard::<Scene>::new().step(s.step).footer(footer);
    OnboardingWindow::<Scene>::new().wizard(wizard.build()).build(s.dark)
}

fn rt(scene: Scene) -> Runtime<Scene> {
    let mut rt = Runtime::new(
        scene,
        view,
        (W, H),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt.frame(0.0);
    rt
}

fn maybe(rt: &Runtime<Scene>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn has(rt: &Runtime<Scene>, key: &str) -> bool {
    maybe(rt, key).is_some()
}

fn text_of(rt: &Runtime<Scene>, key: &str) -> String {
    maybe(rt, key).and_then(|e| e.text).unwrap_or_default()
}

fn label_under(rt: &Runtime<Scene>, key: &str) -> String {
    let Some(el) = maybe(rt, key) else {
        return String::new();
    };
    let prefix = el.path;
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "text" && e.path.starts_with(&prefix))
        .and_then(|e| e.text)
        .unwrap_or_default()
}

fn settle(rt: &mut Runtime<Scene>) {
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
}

fn press(rt: &mut Runtime<Scene>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}


#[test]
fn the_footer_shares_the_chrome_height_with_the_sidebar() {
    for dark in [true, false] {
        let mut rt = rt(Scene { dark, ..base() });
        settle(&mut rt);
        let footer = maybe(&rt, "onboarding-footer").expect("the footer root");
        assert!(
            (footer.rect[3] - WIZARD_FOOTER_HEIGHT).abs() < 0.5,
            "dark={dark}: the footer is the shared {}pt chrome row (got {})",
            WIZARD_FOOTER_HEIGHT,
            footer.rect[3]
        );
        let sidebar_foot = maybe(&rt, "onboarding-sidebar-foot").expect("the sidebar's version row");
        let footer_bottom = footer.rect[1] + footer.rect[3];
        let sidebar_bottom = sidebar_foot.rect[1] + sidebar_foot.rect[3];
        assert!(
            (footer_bottom - sidebar_bottom).abs() < 0.5,
            "dark={dark}: both chrome rows end on the same bottom line (footer {footer_bottom} vs sidebar {sidebar_bottom})"
        );
        let indicator = maybe(&rt, "onboarding-step-indicator").expect("the step indicator");
        assert!(
            (indicator.rect[0] - (footer.rect[0] + 48.0)).abs() < 0.5,
            "dark={dark}: the indicator starts at the footer's 48px left padding"
        );
    }
}

#[test]
fn every_part_stays_inside_the_window_horizontally() {
    for dark in [true, false] {
        let mut rt = rt(Scene { step: Step::S1, show_continue: true, dark, ..base() });
        settle(&mut rt);
        let mut outside = Vec::new();
        for element in rt.elements() {
            let Some(key) = &element.key else { continue };
            let [x, _y, w, _h] = element.rect;
            if x < -0.5 || x + w > W + 0.5 {
                outside.push(format!("{key} [{x}, {w}]"));
            }
        }
        assert!(outside.is_empty(), "dark={dark}: parts leave the window: {outside:?}");
    }
}


#[test]
fn the_step_indicator_hides_but_lays_out_on_s0_and_s3() {
    {
        let mut rt = rt(Scene { ..base() });
        settle(&mut rt);
        let indicator = maybe(&rt, "onboarding-step-indicator").expect("the indicator is laid out on S0");
        assert!(
            (indicator.opacity - 0.0).abs() < 0.01,
            "S0: the indicator paints at opacity 0 (invisible), got {}",
            indicator.opacity
        );
        assert!(indicator.rect[2] > 0.0, "S0: the indicator keeps its geometry");
        let label = maybe(&rt, "onboarding-step-label").expect("the label is laid out on S0");
        assert!(
            label.rect[0] >= indicator.rect[0]
                && label.rect[0] + label.rect[2] <= indicator.rect[0] + indicator.rect[2] + 0.5,
            "S0: the label rides inside the hidden indicator"
        );
    }

    {
        let mut rt = rt(Scene { step: Step::S3, standalone: true, ..base() });
        settle(&mut rt);
        let indicator = maybe(&rt, "onboarding-step-indicator").expect("the indicator is laid out at S3");
        assert!(
            (indicator.opacity - 0.0).abs() < 0.01,
            "S3: the indicator paints at opacity 0 (invisible), got {}",
            indicator.opacity
        );
    }
}

#[test]
fn the_dots_mark_the_current_and_passed_steps() {
    for (step, wide, narrow) in [(Step::S1, "onboarding-footer-dot-1", "onboarding-footer-dot-2"), (Step::S2, "onboarding-footer-dot-2", "onboarding-footer-dot-1")] {
        let mut rt = rt(Scene { step, ..base() });
        settle(&mut rt);
        let current = maybe(&rt, wide).unwrap_or_else(|| panic!("{step:?}'s current dot"));
        let other = maybe(&rt, narrow).unwrap_or_else(|| panic!("{step:?}'s other dot"));
        assert!(
            (current.rect[2] - 20.0).abs() < 0.5,
            "{step:?}: the current dot is w-5 (15pt), got {}",
            current.rect[2]
        );
        assert!(
            (other.rect[2] - 7.0).abs() < 0.5,
            "{step:?}: the other dot is w-[7px] (5.25pt), got {}",
            other.rect[2]
        );
        for dot in [current, other] {
            assert!(
                (dot.rect[3] - 7.0).abs() < 0.5,
                "{step:?}: every dot is h-[7px] (5.25pt), got {}",
                dot.rect[3]
            );
            assert!(dot.radius >= dot.rect[3] / 2.0, "{step:?}: rounded-full (a pill)");
        }
    }
    {
        let rt = rt(Scene { step: Step::S1, ..base() });
        let future = maybe(&rt, "onboarding-footer-dot-2").expect("S1's future dot");
        assert!(
            (future.fill.a - 1.0).abs() < 0.02,
            "S1's future dot is the opaque bg-edge pin (got alpha {})",
            future.fill.a
        );
    }
    {
        let rt = rt(Scene { step: Step::S2, ..base() });
        let passed = maybe(&rt, "onboarding-footer-dot-1").expect("S2's passed dot");
        assert!(
            (passed.fill.a - 0.40).abs() < 0.02,
            "S2's passed dot is bg-accent/40 (got alpha {})",
            passed.fill.a
        );
    }
}

#[test]
fn the_label_reads_the_steps_own_pack_entry() {
    {
        let rt = rt(Scene { step: Step::S1, ..base() });
        assert_eq!(text_of(&rt, "onboarding-step-label"), t("onboarding.s1.stepLabel"));
    }
    {
        let rt = rt(Scene { step: Step::S2, ..base() });
        assert_eq!(text_of(&rt, "onboarding-step-label"), t("onboarding.s2.stepLabel"));
    }
    {
        let rt = rt(Scene { ..base() });
        assert_eq!(text_of(&rt, "onboarding-step-label"), t("onboarding.s1.stepLabel"));
    }
}


#[test]
fn skip_and_back_follow_their_step_guards() {
    {
        let rt = rt(Scene { ..base() });
        assert!(has(&rt, "onboarding-skip"), "S0 shows skip");
        assert!(!has(&rt, "onboarding-back"), "S0 hides back");
    }
    for step in [Step::S1, Step::S2] {
        let rt = rt(Scene { step, ..base() });
        assert!(has(&rt, "onboarding-skip"), "{step:?} shows skip");
        assert!(has(&rt, "onboarding-back"), "{step:?} shows back");
    }
    {
        let rt = rt(Scene { step: Step::S3, standalone: true, ..base() });
        assert!(!has(&rt, "onboarding-skip"), "S3 hides skip (the component's own guard)");
        assert!(!has(&rt, "onboarding-back"), "S3 hides back");
    }
    let mut rt = rt(Scene { ..base() });
    settle(&mut rt);
    let x = maybe(&rt, "onboarding-footer-skip-icon").expect("the skip X glyph");
    let skip = maybe(&rt, "onboarding-skip").expect("the skip button");
    let label = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "text" && e.path.starts_with(&skip.path))
        .expect("the skip label");
    assert!(x.rect[0] < label.rect[0], "the X glyph leads the label");
    assert_eq!(label.text.as_deref(), Some(t("onboarding.common.skip")));
    assert!((x.rect[3] - 12.0).abs() < 0.5, "the glyph is h-3 (12px = 9pt), got {}", x.rect[3]);
    assert_eq!(label.text_color, Some(datazen_ui::ui::kit::kit(true).c.text_faint), "text-fg-muted");
}

#[test]
fn continue_shows_and_unlocks_with_the_step() {
    {
        let rt = rt(Scene { ..base() });
        assert!(!has(&rt, "onboarding-continue"), "S0 shows no continue");
    }
    {
        let mut rt = rt(Scene { step: Step::S1, show_continue: true, can_continue: false, ..base() });
        settle(&mut rt);
        let continue_ = maybe(&rt, "onboarding-continue").expect("S1 shows continue");
        assert!(
            !continue_.focusable,
            "an incomplete step 1 keeps Continue disabled (not focusable)"
        );
        press(&mut rt, "onboarding-continue");
        assert_eq!(rt.state.continue_fired, 0, "the disabled Continue never fires");
    }
    {
        let mut rt = rt(Scene { step: Step::S1, show_continue: true, can_continue: true, ..base() });
        settle(&mut rt);
        let continue_ = maybe(&rt, "onboarding-continue").expect("S1 shows continue");
        assert!(continue_.focusable, "a complete step 1 unlocks Continue");
        press(&mut rt, "onboarding-continue");
        assert_eq!(rt.state.continue_fired, 1, "the unlocked Continue fires the host action");
        assert_eq!(
            label_under(&rt, "onboarding-continue"),
            t("onboarding.common.continue"),
            "the button's label is the pack entry"
        );
    }
}

#[test]
fn finish_replaces_continue_on_s2() {
    {
        let mut rt = rt(Scene { step: Step::S2, show_finish: true, ..base() });
        settle(&mut rt);
        let finish = maybe(&rt, "onboarding-finish").expect("S2 shows finish");
        assert!(!has(&rt, "onboarding-continue"), "S2 shows no continue");
        assert!(finish.focusable, "the idle Finish is enabled");
        press(&mut rt, "onboarding-finish");
        assert_eq!(rt.state.finish_fired, 1, "the enabled Finish fires the host action");
    }
    {
        let mut rt = rt(Scene { step: Step::S2, show_finish: true, busy: true, ..base() });
        settle(&mut rt);
        let finish = maybe(&rt, "onboarding-finish").expect("S2 shows finish");
        assert!(!finish.focusable, "the busy Finish is disabled (not focusable)");
        press(&mut rt, "onboarding-finish");
        assert_eq!(rt.state.finish_fired, 0, "the busy Finish never fires");
        assert_eq!(
            label_under(&rt, "onboarding-finish"),
            t("onboarding.common.finish"),
            "the button's label is the pack entry"
        );
    }
}

#[test]
fn back_and_skip_fire_their_actions() {
    let mut rt = rt(Scene { step: Step::S1, ..base() });
    press(&mut rt, "onboarding-skip");
    assert_eq!(rt.state.skip_fired, 1, "skip fires");
    press(&mut rt, "onboarding-back");
    assert_eq!(rt.state.back_fired, 1, "back fires");
    assert_eq!(
        label_under(&rt, "onboarding-back"),
        t("onboarding.common.back"),
        "the button's label is the pack entry"
    );
}

#[test]
fn the_actions_push_to_the_right_edge() {
    let mut rt = rt(Scene { step: Step::S1, show_continue: true, ..base() });
    settle(&mut rt);
    let footer = maybe(&rt, "onboarding-footer").expect("the footer root");
    let actions = maybe(&rt, "onboarding-footer-actions").expect("the actions row");
    let spacer = maybe(&rt, "onboarding-footer-spacer").expect("the ml-auto spacer");
    assert!(spacer.rect[2] > 0.0, "the spacer consumes the free width: {:?}", spacer.rect);
    assert!(
        (actions.rect[0] + actions.rect[2] - (footer.rect[0] + footer.rect[2] - 48.0)).abs() < 0.5,
        "the actions end at the footer's 48px right padding (got {})",
        actions.rect[0] + actions.rect[2]
    );
}
