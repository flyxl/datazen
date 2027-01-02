
use rune::{Cx, El, Env, Runtime};

use datazen_ui::i18n::t;
use datazen_ui::ui::kit::kit;
use datazen_ui::views::onboarding::onboarding_window::OnboardingWindow;
use datazen_ui::views::onboarding::onboarding_wizard::{Entry, OnboardingWizard, Step};
use datazen_ui::views::onboarding::steps::done_step::{
    ConnectionSummary, DoneStep, connection_summary, imported_count,
};
use datazen_ui::views::onboarding::steps::import_step::ImportSummary;

const W: f32 = 960.0;
const H: f32 = 720.0;

const CONTENT_CENTER_X: f32 = 352.0 + 48.0 + 412.0 / 2.0;

#[derive(Clone)]
struct Scene {
    step: Step,
    entry: Entry,
    dark: bool,
    import_result: Option<ImportSummary>,
    connection_name: Option<String>,
    ai_label: Option<String>,
    ai_configured: bool,
    open_fired: usize,
}

fn base() -> Scene {
    Scene {
        step: Step::S3,
        entry: Entry::Manual,
        dark: true,
        import_result: None,
        connection_name: None,
        ai_label: None,
        ai_configured: false,
        open_fired: 0,
    }
}

fn view(s: &Scene, _cx: &mut Cx<Scene>) -> El {
    let mut step = DoneStep::<Scene>::new()
        .entry(s.entry)
        .ai_configured(s.ai_configured)
        .on_open(|s: &mut Scene| s.open_fired += 1);
    if let Some(result) = &s.import_result {
        step = step.import_result(result.clone());
    }
    if let Some(name) = &s.connection_name {
        step = step.connection_name(name.clone());
    }
    if let Some(label) = &s.ai_label {
        step = step.ai_label(label.clone());
    }
    let wizard = OnboardingWizard::<Scene>::new().step(s.step).done(step.build(s.dark));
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

fn text_under(rt: &Runtime<Scene>, key: &str) -> String {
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

fn icon_under(rt: &Runtime<Scene>, key: &str) -> Option<rune::ElementInfo> {
    let el = maybe(rt, key)?;
    let prefix = el.path;
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "icon" && e.path.starts_with(&prefix))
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

fn same_color(a: rune::Color, b: rune::Color) -> bool {
    (a.r - b.r).abs() < 0.01
        && (a.g - b.g).abs() < 0.01
        && (a.b - b.b).abs() < 0.01
        && (a.a - b.a).abs() < 0.01
}

fn plain_next_hint() -> String {
    t("onboarding.s3.nextHint").replace("<b>", "").replace("</b>", "")
}


#[test]
fn the_step_renders_only_on_s3() {
    for step in [Step::S0, Step::S1, Step::S2] {
        let rt = rt(Scene { step, ..base() });
        assert!(!has(&rt, "onboarding-step-s3"), "{step:?} does not mount the done step");
        assert!(
            !has(&rt, "onboarding-summary-connection"),
            "{step:?} does not mount the summary rows either"
        );
    }
    {
        let rt = rt(Scene { ..base() });
        let root = maybe(&rt, "onboarding-step-s3").expect("S3 mounts the done step");
        let seat = maybe(&rt, "onboarding-wizard-step-s3").expect("the wizard's done seat");
        assert!(
            root.path.starts_with(&seat.path),
            "the step is mounted inside the wizard's S3 seat"
        );
    }
}


#[test]
fn the_done_column_centers_its_children() {
    for dark in [true, false] {
        let mut rt = rt(Scene { dark, ..base() });
        settle(&mut rt);
        for key in [
            "onboarding-step-s3-check",
            "onboarding-step-s3-heading",
            "onboarding-step-s3-summary",
        ] {
            let el = maybe(&rt, key).unwrap_or_else(|| panic!("{key} renders"));
            assert!(
                (el.rect[0] + el.rect[2] / 2.0 - CONTENT_CENTER_X).abs() < 0.5,
                "dark={dark}: {key} centers on the column (got center {})",
                el.rect[0] + el.rect[2] / 2.0
            );
        }
        let card = maybe(&rt, "onboarding-step-s3-summary").expect("the summary card");
        assert!(
            (card.rect[2] - 412.0).abs() < 0.5,
            "dark={dark}: the card fits the 412px panel, not {}",
            card.rect[2]
        );
    }
}

#[test]
fn the_check_well_and_the_header_pack() {
    for dark in [true, false] {
        let mut rt = rt(Scene { dark, ..base() });
        settle(&mut rt);
        let k = kit(dark);
        let well = maybe(&rt, "onboarding-step-s3-check").expect("the check well");
        assert!(
            (well.rect[2] - 64.0).abs() < 0.5 && (well.rect[3] - 64.0).abs() < 0.5,
            "dark={dark}: the well is h-16 w-16 (48pt), got {}×{}",
            well.rect[2],
            well.rect[3]
        );
        assert!(
            well.radius >= well.rect[2] / 2.0,
            "dark={dark}: rounded-full covers half the side, got {} for {}",
            well.radius,
            well.rect[2]
        );
        assert!(
            same_color(well.fill, k.c.success.fg.alpha(0.10)),
            "dark={dark}: bg-green/10 (got {:?})",
            well.fill
        );
        let glyph = icon_under(&rt, "onboarding-step-s3-check").expect("the check glyph");
        assert!(
            (glyph.rect[2] - 28.0).abs() < 0.5 && (glyph.rect[3] - 28.0).abs() < 0.5,
            "dark={dark}: the glyph is h-7 w-7 (21pt), got {}×{}",
            glyph.rect[2],
            glyph.rect[3]
        );
        assert_eq!(glyph.text_color, Some(k.c.success.fg), "dark={dark}: text-green");
        assert_eq!(text_of(&rt, "onboarding-step-s3-title"), t("onboarding.s3.title"));
        assert_eq!(
            text_of(&rt, "onboarding-step-s3-subtitle"),
            t("onboarding.s3.subtitle")
        );
        let title = maybe(&rt, "onboarding-step-s3-title").expect("the heading");
        let subtitle = maybe(&rt, "onboarding-step-s3-subtitle").expect("the subtitle");
        assert_eq!(title.text_color, Some(k.c.text_base), "dark={dark}: text-fg");
        assert_eq!(subtitle.text_color, Some(k.c.text_muted), "dark={dark}: text-fg-secondary");
        assert!(
            (title.rect[1] - (well.rect[1] + well.rect[3]) - 24.0).abs() < 0.5,
            "dark={dark}: the heading starts gap-6 (18pt) below the well"
        );
        assert!(
            (subtitle.rect[1] - (title.rect[1] + title.rect[3]) - 10.0).abs() < 0.5,
            "dark={dark}: the subtitle starts mb-2.5 (7.5pt) below the heading"
        );
    }
}


#[test]
fn the_summary_rows_carry_the_react_values() {
    for dark in [true, false] {
        let k = kit(dark);
        {
            let mut rt = rt(Scene { dark, ..base() });
            settle(&mut rt);
            assert_eq!(
                text_of(&rt, "onboarding-summary-connection-value"),
                t("onboarding.s3.notConfigured"),
                "no connection reads the not-configured line"
            );
            assert_eq!(
                text_of(&rt, "onboarding-summary-ai-value"),
                t("onboarding.s3.aiNotConfigured"),
                "AI unconfigured reads its optional line"
            );
            assert_eq!(
                text_of(&rt, "onboarding-summary-storage-value"),
                t("onboarding.s3.storageValue"),
                "the storage row is fixed"
            );
            for row in ["onboarding-summary-connection", "onboarding-summary-ai"] {
                assert_eq!(
                    maybe(&rt, &format!("{row}-check")).expect("the check").text_color,
                    Some(k.c.text_muted),
                    "dark={dark}: {row} is skipped — the muted ink"
                );
            }
            assert_eq!(
                maybe(&rt, "onboarding-summary-storage-check").expect("the check").text_color,
                Some(k.c.success.fg),
                "dark={dark}: the storage row is never skipped — the green ink"
            );
        }
        {
            let mut rt = rt(Scene {
                entry: Entry::Import,
                import_result: Some(ImportSummary {
                    imported: 3,
                    overwritten: 2,
                    source: "DBeaver".to_owned(),
                }),
                ..Scene { dark, ..base() }
            });
            settle(&mut rt);
            assert_eq!(
                text_of(&rt, "onboarding-summary-connection-value"),
                t("onboarding.s3.importedValue")
                    .replace("{count}", "3")
                    .replace("{source}", "DBeaver"),
                "imported > 0 reads the imported entry"
            );
            rt.update(|s, _| {
                s.import_result = Some(ImportSummary {
                    imported: 0,
                    overwritten: 4,
                    source: "Navicat".to_owned(),
                })
            });
            settle(&mut rt);
            assert_eq!(
                text_of(&rt, "onboarding-summary-connection-value"),
                t("onboarding.s3.updatedValue")
                    .replace("{count}", "4")
                    .replace("{source}", "Navicat"),
                "imported == 0 reads the updated entry"
            );
        }
        {
            let mut rt = rt(Scene {
                connection_name: Some("Warehouse".to_owned()),
                ai_label: Some("deepseek-chat".to_owned()),
                ai_configured: true,
                ..Scene { dark, ..base() }
            });
            settle(&mut rt);
            assert_eq!(
                text_of(&rt, "onboarding-summary-connection-value"),
                "Warehouse",
                "a created connection reads its name"
            );
            assert_eq!(
                text_of(&rt, "onboarding-summary-ai-value"),
                "deepseek-chat",
                "a configured provider reads its label"
            );
            for row in ["onboarding-summary-connection", "onboarding-summary-ai"] {
                assert_eq!(
                    maybe(&rt, &format!("{row}-check")).expect("the check").text_color,
                    Some(k.c.success.fg),
                    "dark={dark}: {row} is configured — the green ink"
                );
            }
        }
        {
            let mut rt = rt(Scene { dark, ..base() });
            settle(&mut rt);
            assert_eq!(
                text_of(&rt, "onboarding-summary-connection-label"),
                t("onboarding.s3.connLabel")
            );
            assert_eq!(text_of(&rt, "onboarding-summary-ai-label"), t("onboarding.s3.aiLabel"));
            assert_eq!(
                text_of(&rt, "onboarding-summary-storage-label"),
                t("onboarding.s3.storageLabel")
            );
            let label = maybe(&rt, "onboarding-summary-connection-label").expect("the label cell");
            assert!(
                (label.rect[2] - 112.0).abs() < 0.5,
                "dark={dark}: the label cell is w-[112px] (84pt), got {}",
                label.rect[2]
            );
            let value = maybe(&rt, "onboarding-summary-connection-value").expect("the value cell");
            assert!(
                value.rect[0] > label.rect[0] + label.rect[2],
                "dark={dark}: the value cell follows the label cell"
            );
            let rows = ["onboarding-summary-connection", "onboarding-summary-ai", "onboarding-summary-storage"];
            for pair in rows.windows(2) {
                let top = maybe(&rt, pair[0]).expect("a row");
                let bottom = maybe(&rt, pair[1]).expect("the next row");
                assert!(
                    (bottom.rect[1] - (top.rect[1] + top.rect[3])).abs() < 0.5,
                    "dark={dark}: {} stacks directly on {} (got a {}pt seam)",
                    pair[1],
                    pair[0],
                    bottom.rect[1] - (top.rect[1] + top.rect[3])
                );
            }
        }
    }
}


#[test]
fn the_sample_hint_gates_on_the_sample_entry() {
    for entry in [Entry::Manual, Entry::Import] {
        let rt = rt(Scene { entry, ..base() });
        assert!(!has(&rt, "onboarding-step-s3-hint"), "{entry:?} shows no hint");
    }
    let mut rt = rt(Scene { entry: Entry::Sample, ..base() });
    settle(&mut rt);
    let hint = maybe(&rt, "onboarding-step-s3-hint").expect("the sample hint");
    assert_eq!(text_of(&rt, "onboarding-step-s3-hint"), format!("💡 {}", plain_next_hint()));
    assert_eq!(hint.text_color, Some(kit(true).c.text_accent), "text-accent");
    let rendered = text_of(&rt, "onboarding-step-s3-hint");
    assert!(!rendered.contains("<b>"), "the raw tags never reach the screen");
}


#[test]
fn the_open_button_fires_the_open_action() {
    for dark in [true, false] {
        let mut rt = rt(Scene { dark, ..base() });
        settle(&mut rt);
        assert_eq!(
            text_under(&rt, "onboard-open-datazen"),
            t("onboarding.s3.openBtn"),
            "dark={dark}: the open button's label"
        );
        assert_eq!(rt.state.open_fired, 0);
        press(&mut rt, "onboard-open-datazen");
        assert_eq!(rt.state.open_fired, 1, "dark={dark}: one press, one open");
    }
}


#[test]
fn the_connection_summary_follows_the_wizard_state() {
    let imported = ImportSummary {
        imported: 3,
        overwritten: 2,
        source: "DBeaver".to_owned(),
    };
    assert_eq!(imported_count(Some(&imported)), 5, "new plus replaced");
    assert_eq!(imported_count(None), 0, "no import, no count");
    assert_eq!(
        connection_summary(Entry::Import, Some(&imported), None),
        ConnectionSummary::Imported {
            imported: 3,
            overwritten: 2,
            source: "DBeaver".to_owned(),
        }
    );
    let reimport = ImportSummary { imported: 0, overwritten: 4, source: "Navicat".to_owned() };
    assert_eq!(
        connection_summary(Entry::Import, Some(&reimport), Some("Old")),
        ConnectionSummary::Imported { imported: 0, overwritten: 4, source: "Navicat".to_owned() },
        "the import summary wins over a stale connection name"
    );
    let empty = ImportSummary { imported: 0, overwritten: 0, source: String::new() };
    assert_eq!(
        connection_summary(Entry::Import, Some(&empty), Some("Warehouse")),
        ConnectionSummary::Connection { name: "Warehouse".to_owned() }
    );
    assert_eq!(
        connection_summary(Entry::Import, Some(&empty), None),
        ConnectionSummary::None
    );
    assert_eq!(
        connection_summary(Entry::Manual, Some(&imported), Some("Warehouse")),
        ConnectionSummary::Connection { name: "Warehouse".to_owned() },
        "a non-import entry never reports an import"
    );
    assert_eq!(
        connection_summary(Entry::Sample, None, Some("Sample Playground")),
        ConnectionSummary::Connection { name: "Sample Playground".to_owned() }
    );
    assert_eq!(connection_summary(Entry::Manual, None, None), ConnectionSummary::None);
}


#[test]
fn every_part_stays_inside_the_window_horizontally() {
    for dark in [true, false] {
        for state in 0..3 {
            let mut scene = Scene { dark, ..base() };
            match state {
                0 => {
                    scene.entry = Entry::Import;
                    scene.import_result = Some(ImportSummary {
                        imported: 12,
                        overwritten: 7,
                        source: "DBeaver".to_owned(),
                    });
                }
                1 => {
                    scene.entry = Entry::Sample;
                    scene.connection_name =
                        Some("Sample Playground — a deliberately long connection name".to_owned());
                }
                _ => {
                    scene.ai_configured = true;
                    scene.ai_label = Some("a-deliberately-long-provider-label".to_owned());
                }
            }
            let mut rt = rt(scene);
            settle(&mut rt);
            let mut outside = Vec::new();
            for element in rt.elements() {
                let Some(key) = &element.key else { continue };
                let [x, _y, w, _h] = element.rect;
                if x < -0.5 || x + w > W + 0.5 {
                    outside.push(format!("{key} [{x}, {w}]"));
                }
            }
            assert!(
                outside.is_empty(),
                "dark={dark}, state={state}: parts leave the window: {outside:?}"
            );
        }
    }
}
