
use rune::{Cx, El, Env, Runtime};

use datazen_ui::views::onboarding::brand_sidebar::ASIDE_WIDTH;
use datazen_ui::views::onboarding::onboarding_layout::WIZARD_FOOTER_HEIGHT;
use datazen_ui::views::onboarding::onboarding_window::OnboardingWindow;
use datazen_ui::views::onboarding::onboarding_wizard::{
    OnboardingWizard, SAMPLE_PRESET_SQL,
    Step, Entry, visible_step_number,
};

const W: f32 = 960.0;
const H: f32 = 720.0;

#[derive(Clone)]
struct Scene {
    step: Step,
    entry: Entry,
    feed: bool,
    dark: bool,
}

fn base() -> Scene {
    Scene {
        step: Step::S0,
        entry: Entry::Manual,
        feed: false,
        dark: true,
    }
}

fn view(s: &Scene, _cx: &mut Cx<Scene>) -> El {
    let mut wizard = OnboardingWizard::new()
        .step(s.step)
        .entry(s.entry);
    if s.feed {
        wizard = wizard
            .welcome(rune::col().key("probe-welcome").w(200.0).h(80.0))
            .manual(rune::col().key("probe-manual").w(200.0).h(80.0))
            .import(rune::col().key("probe-import").w(200.0).h(80.0))
            .sample(rune::col().key("probe-sample").w(200.0).h(80.0))
            .ai(rune::col().key("probe-ai").w(200.0).h(80.0))
            .done(rune::col().key("probe-done").w(200.0).h(80.0))
            .footer(rune::col().key("probe-footer").w_full().h(WIZARD_FOOTER_HEIGHT));
    }
    OnboardingWindow::new().wizard(wizard.build()).build(s.dark)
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


#[test]
fn exactly_one_step_seat_renders_per_step_and_entry() {
    let cases = [
        (Step::S0, Entry::Manual, "onboarding-wizard-step-s0"),
        (Step::S0, Entry::Import, "onboarding-wizard-step-s0"),
        (Step::S1, Entry::Manual, "onboarding-wizard-step-s1-manual"),
        (Step::S1, Entry::Import, "onboarding-wizard-step-s1-import"),
        (Step::S1, Entry::Sample, "onboarding-wizard-step-s1-sample"),
        (Step::S2, Entry::Manual, "onboarding-wizard-step-s2"),
        (Step::S2, Entry::Import, "onboarding-wizard-step-s2"),
        (Step::S3, Entry::Sample, "onboarding-wizard-step-s3"),
    ];
    let all = [
        "onboarding-wizard-step-s0",
        "onboarding-wizard-step-s1-manual",
        "onboarding-wizard-step-s1-import",
        "onboarding-wizard-step-s1-sample",
        "onboarding-wizard-step-s2",
        "onboarding-wizard-step-s3",
    ];
    for (step, entry, expected) in cases {
        let rt = rt(Scene { step, entry, ..base() });
        for key in all {
            let present = has(&rt, key);
            assert_eq!(
                present,
                key == expected,
                "{step:?}/{entry:?}: {key} {}",
                if present { "should not render" } else { "is missing" }
            );
        }
    }
}

#[test]
fn the_fed_step_lands_inside_its_seat_under_the_content_padding() {
    let rt = rt(Scene { step: Step::S1, entry: Entry::Import, feed: true, ..base() });
    let content = maybe(&rt, "onboarding-wizard-content").expect("the content area is keyed");
    let [cx, cy, cw, _] = content.rect;
    let seat = maybe(&rt, "onboarding-wizard-step-s1-import").expect("the import seat is keyed");
    let [sx, sy, sw, _] = seat.rect;
    assert_eq!((sy - cy, sx - cx), (40.0, 48.0), "content insets in logical pixels at 1×");
    assert_eq!(sw, cw - 96.0, "the seat fills the width between the 48px paddings");
    let probe = maybe(&rt, "probe-import").expect("the fed step is mounted in its seat");
    let [px, py, pw, ph] = probe.rect;
    assert_eq!((px, py), (sx, sy), "the fed step starts at the seat's top-left");
    assert_eq!((pw, ph), (200.0, 80.0), "the fed step keeps its own size");
}

#[test]
fn the_wizard_body_fills_the_windows_main_column() {
    for dark in [true, false] {
        let rt = rt(Scene { step: Step::S2, dark, ..base() });
        let main = maybe(&rt, "onboarding-window-main").expect("the <main> column is keyed");
        let body = maybe(&rt, "onboarding-wizard-body")
            .unwrap_or_else(|| panic!("the body is keyed (dark={dark})"));
        assert_eq!(body.rect, main.rect, "the body fills the main column (dark={dark})");
        assert_eq!(main.rect, [ASIDE_WIDTH, 0.0, W - ASIDE_WIDTH, H]);
    }
}

#[test]
fn the_footer_seat_shares_the_chrome_height_and_ends_on_the_bottom_line() {
    let rt = rt(Scene { step: Step::S1, entry: Entry::Import, feed: true, ..base() });
    let footer = maybe(&rt, "onboarding-wizard-footer").expect("the footer seat is keyed");
    let [fx, fy, fw, fh] = footer.rect;
    assert_eq!(fh, WIZARD_FOOTER_HEIGHT, "React h-[56px] at 1×");
    assert_eq!(fy + fh, H, "ends on the window's bottom line");
    assert_eq!((fx, fw), (ASIDE_WIDTH, W - ASIDE_WIDTH), "fills the main column");
    let sidebar_foot = maybe(&rt, "onboarding-sidebar-foot").expect("the T021 version row");
    assert_eq!(sidebar_foot.rect[1] + sidebar_foot.rect[3], H);
    let content = maybe(&rt, "onboarding-wizard-content").expect("the content area is keyed");
    assert_eq!(content.rect[1] + content.rect[3], fy);
    assert!(has(&rt, "probe-footer"), "the fed footer is mounted in its seat");
}

#[test]
fn the_done_screen_has_no_footer() {
    let rt = rt(Scene { step: Step::S3, feed: true, ..base() });
    assert!(
        !has(&rt, "onboarding-wizard-footer"),
        "the footer is not rendered on the done screen"
    );
    assert!(!has(&rt, "probe-footer"), "the fed footer stays unmounted too");
    let content = maybe(&rt, "onboarding-wizard-content").expect("the content area is keyed");
    assert_eq!(content.rect[1] + content.rect[3], H, "the content takes the full height");
}

#[test]
fn every_part_stays_inside_the_window() {
    for dark in [true, false] {
        let rt = rt(Scene { step: Step::S1, entry: Entry::Sample, feed: true, dark, ..base() });
        let mut outside = Vec::new();
        for element in rt.elements() {
            let Some(key) = &element.key else { continue };
            let [x, y, w, h] = element.rect;
            if x < -0.5 || y < -0.5 || x + w > W + 0.5 || y + h > H + 0.5 {
                outside.push(format!("{key} [{x}, {y}, {w}, {h}]"));
            }
        }
        assert!(
            outside.is_empty(),
            "dark={dark}: parts leave the window: {outside:?}"
        );
    }
}







#[test]
fn the_preset_sql_is_reacts_literal() {
    assert_eq!(
        SAMPLE_PRESET_SQL,
        "SELECT region, SUM(amount) AS total\nFROM demo_sales\nGROUP BY region\nORDER BY total DESC;"
    );
}


#[test]
fn visible_step_number_matches_the_react_helper() {
    assert_eq!(visible_step_number(Step::S0), None);
    assert_eq!(visible_step_number(Step::S1), Some(1));
    assert_eq!(visible_step_number(Step::S2), Some(2));
    assert_eq!(visible_step_number(Step::S3), None);
}
