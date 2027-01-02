
use rune::{Cx, El, Env, Runtime};

use datazen_ui::components::connection::connection_import_fields::ImportVm;
use datazen_ui::i18n::t;
use datazen_ui::ui::kit::kit;
use datazen_ui::views::onboarding::onboarding_window::OnboardingWindow;
use datazen_ui::views::onboarding::onboarding_wizard::{
    Entry, ImportApp, ImportSource, OnboardingWizard, Step,
};
use datazen_ui::views::onboarding::steps::import_step::{
    import_summary, source_id, ImportOutcome, ImportStep, ImportStepVm, ImportSummary, SOURCE_ORDER,
};

const W: f32 = 960.0;
const H: f32 = 720.0;

#[derive(Clone)]
struct Scene {
    step: Step,
    entry: Entry,
    dark: bool,
    vm: ImportStepVm,
    imp: ImportVm,
    detecting: bool,
    import_result: Option<ImportSummary>,
    detected_apps: Vec<ImportApp>,
    submitted: usize,
}

fn base() -> Scene {
    let mut imp = ImportVm::default();
    imp.app_import = true;
    imp.path_found = true;
    Scene {
        step: Step::S1,
        entry: Entry::Import,
        dark: true,
        vm: ImportStepVm::default(),
        imp,
        detecting: false,
        import_result: None,
        detected_apps: Vec::new(),
        submitted: 0,
    }
}

fn view(s: &Scene, _cx: &mut Cx<Scene>) -> El {
    let mut step = ImportStep::<Scene>::new(s.vm.clone(), s.imp.clone())
        .detecting(s.detecting)
        .detected_apps(s.detected_apps.clone())
        .on_step(|s: &mut Scene| &mut s.vm)
        .on_vm(|s: &mut Scene| &mut s.imp)
        .on_submit(|s: &mut Scene| s.submitted += 1);
    if let Some(result) = &s.import_result {
        step = step.import_result(result.clone());
    }
    let wizard = OnboardingWizard::<Scene>::new()
        .step(s.step)
        .entry(s.entry)
        .import(step.build(s.dark));
    OnboardingWindow::<Scene>::new()
        .wizard(wizard.build())
        .build(s.dark)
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


#[test]
fn the_step_renders_only_on_s1_import() {
    for (step, entry) in [
        (Step::S0, Entry::Import),
        (Step::S1, Entry::Manual),
        (Step::S1, Entry::Sample),
        (Step::S2, Entry::Import),
        (Step::S3, Entry::Import),
    ] {
        let rt = rt(Scene {
            step,
            entry,
            ..base()
        });
        assert!(
            !has(&rt, "onboarding-step-s1-import"),
            "{step:?}/{entry:?} does not mount the import step"
        );
        assert!(
            !has(&rt, "onboarding-import-form"),
            "{step:?}/{entry:?} does not mount the form card either"
        );
    }
    {
        let rt = rt(Scene { ..base() });
        let root = maybe(&rt, "onboarding-step-s1-import").expect("S1-import mounts the step");
        let seat =
            maybe(&rt, "onboarding-wizard-step-s1-import").expect("the wizard's import seat");
        assert!(
            root.path.starts_with(&seat.path),
            "the step is mounted inside the wizard's S1-import seat"
        );
    }
}


#[test]
fn the_header_reads_the_s1_import_pack() {
    for dark in [true, false] {
        let mut rt = rt(Scene { dark, ..base() });
        settle(&mut rt);
        let k = kit(dark);
        assert_eq!(
            text_under(&rt, "onboarding-step-tag-pill"),
            t("onboarding.s1.stepLabel").to_uppercase()
        );
        assert_eq!(
            text_of(&rt, "onboarding-step-s1-import-title"),
            t("onboarding.s1.importTitle")
        );
        assert_eq!(
            text_of(&rt, "onboarding-step-s1-import-subtitle"),
            t("onboarding.s1.importSubtitle")
        );
        let title = maybe(&rt, "onboarding-step-s1-import-title").expect("the heading");
        let subtitle = maybe(&rt, "onboarding-step-s1-import-subtitle").expect("the subtitle");
        let picker = maybe(&rt, "onboarding-import-sources").expect("the picker row");
        let card = maybe(&rt, "onboarding-import-form").expect("the form card");
        assert_eq!(
            title.text_color,
            Some(k.c.text_base),
            "dark={dark}: text-fg"
        );
        assert_eq!(
            subtitle.text_color,
            Some(k.c.text_muted),
            "dark={dark}: text-fg-secondary"
        );
        assert!(
            (subtitle.rect[1] - (title.rect[1] + title.rect[3]) - 10.0).abs() < 0.5,
            "dark={dark}: the subtitle starts mb-2.5 (7.5pt) below the heading"
        );
        assert!(
            (picker.rect[1] - (subtitle.rect[1] + subtitle.rect[3]) - 20.0).abs() < 0.5,
            "dark={dark}: the picker starts mb-5 (15pt) below the subtitle"
        );
        assert!(
            (card.rect[1] - (picker.rect[1] + picker.rect[3]) - 16.0).abs() < 0.5,
            "dark={dark}: the card starts mb-4 (12pt) below the picker"
        );
        assert!(
            subtitle.rect[2] <= 420.5 && subtitle.rect[2] < card.rect[2],
            "dark={dark}: the 56ch cap binds well below the card (subtitle {} vs card {})",
            subtitle.rect[2],
            card.rect[2]
        );
    }
}


#[test]
fn the_picker_shows_six_sources_in_react_order() {
    let mut rt = rt(Scene { ..base() });
    settle(&mut rt);
    let expected_labels = [
        t("onboarding.s1.importFileSource"),
        "DBeaver",
        "DataGrip",
        "Navicat",
        "TablePlus",
        "DBX",
    ];
    for (i, source) in SOURCE_ORDER.iter().enumerate() {
        let id = source_id(*source);
        let button = maybe(&rt, &format!("onboarding-import-source-{id}"))
            .unwrap_or_else(|| panic!("source {id} renders"));
        assert_eq!(
            text_of(&rt, &format!("onboarding-import-source-{id}-label")),
            expected_labels[i],
            "source {id} carries its label"
        );
        assert_eq!(button.role, "button", "source {id} is a button");
        assert!(button.focusable, "source {id} is focusable");
    }
    let mut placed: Vec<(f32, f32, &'static str)> = SOURCE_ORDER
        .iter()
        .map(|s| {
            let id = source_id(*s);
            let button = maybe(&rt, &format!("onboarding-import-source-{id}"))
                .unwrap_or_else(|| panic!("source {id} renders"));
            (button.rect[1], button.rect[0], id)
        })
        .collect();
    placed.sort_by(|a, b| {
        a.0.partial_cmp(&b.0)
            .unwrap()
            .then(a.1.partial_cmp(&b.1).unwrap())
    });
    let order: Vec<&str> = placed.iter().map(|p| p.2).collect();
    let want: Vec<&str> = SOURCE_ORDER.iter().map(|s| source_id(*s)).collect();
    assert_eq!(
        order, want,
        "the six sources render in React's SOURCE_ORDER"
    );
    assert!(
        !has(&rt, "onboarding-import-source-vscode"),
        "no seventh source exists"
    );
}

#[test]
fn the_detected_checkmarks_ride_only_detected_clients() {
    let mut rt = rt(Scene {
        detected_apps: vec![ImportApp::Dbeaver, ImportApp::Navicat],
        ..base()
    });
    settle(&mut rt);
    let k = kit(true);
    for id in ["dbeaver", "navicat"] {
        let check = maybe(&rt, &format!("onboarding-import-found-{id}"))
            .unwrap_or_else(|| panic!("detected {id} shows the check"));
        assert_eq!(check.text_color, Some(k.c.success.fg), "text-green");
        assert!(
            (check.rect[2] - 6.75).abs() < 0.5 && (check.rect[3] - 6.75).abs() < 0.5,
            "h-3 w-3 (6.75pt), got {}×{}",
            check.rect[2],
            check.rect[3]
        );
    }
    for id in ["datagrip", "tableplus", "dbx", "file"] {
        assert!(
            !has(&rt, &format!("onboarding-import-found-{id}")),
            "undetected {id} shows no check"
        );
    }
}

#[test]
fn pressing_a_source_button_selects_it() {
    let mut rt = rt(Scene { ..base() });
    settle(&mut rt);
    let k = kit(true);
    assert_eq!(rt.state.vm.source, ImportSource::File);
    assert!(
        same_color(
            maybe(&rt, "onboarding-import-source-file")
                .expect("the file button")
                .fill,
            k.c.bg_accent.alpha(0.10)
        ),
        "the initial source wears bg-accent/10"
    );
    press(&mut rt, "onboarding-import-source-navicat");
    assert_eq!(
        rt.state.vm.source,
        ImportSource::App(ImportApp::Navicat),
        "the press writes setSource(navicat)"
    );
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
    let pressed_fill = maybe(&rt, "onboarding-import-source-navicat")
        .expect("the navicat button")
        .fill;
    assert!(
        same_color(pressed_fill, k.c.bg_accent.alpha(0.10)),
        "the pressed source takes bg-accent/10"
    );
    assert!(
        same_color(
            maybe(&rt, "onboarding-import-source-file")
                .expect("the file button")
                .fill,
            k.c.surface_base
        ),
        "the previous source returns to bg-surface"
    );
    assert_eq!(
        maybe(&rt, "onboarding-import-source-navicat-label")
            .expect("the label")
            .text_color,
        Some(k.c.text_base),
        "selected text-fg"
    );
    assert_eq!(
        maybe(&rt, "onboarding-import-source-file-label")
            .expect("the label")
            .text_color,
        Some(k.c.text_muted),
        "unselected text-fg-secondary"
    );
}


#[test]
fn the_success_banner_gates_on_written_and_the_count_split() {
    {
        let mut rt = rt(Scene { ..base() });
        settle(&mut rt);
        assert!(has(&rt, "onboarding-import-form"), "the form card renders");
        assert!(
            has(&rt, "import-data-path"),
            "the app flow's data-path field renders"
        );
        assert!(
            !has(&rt, "onboarding-import-success"),
            "no banner before an import"
        );
    }
    {
        let mut rt = rt(Scene {
            imp: ImportVm {
                app_import: false,
                ..ImportVm::default()
            },
            ..base()
        });
        settle(&mut rt);
        assert!(
            has(&rt, "import-formats-hint"),
            "the file flow's hint renders"
        );
        assert!(
            !has(&rt, "import-data-path"),
            "no data-path field in the file flow"
        );
    }
    {
        let mut rt = rt(Scene {
            import_result: Some(ImportSummary {
                imported: 3,
                overwritten: 2,
                source: "DBeaver".to_owned(),
            }),
            ..base()
        });
        settle(&mut rt);
        let k = kit(true);
        let banner = maybe(&rt, "onboarding-import-success").expect("the banner after a run");
        assert!(
            same_color(banner.fill, k.c.success.fg.alpha(0.10)),
            "bg-green/10 (got {:?})",
            banner.fill
        );
        assert_eq!(
            text_of(&rt, "onboarding-import-success-text"),
            t("onboarding.s1.importSuccess")
                .replace("{count}", "3")
                .replace("{source}", "DBeaver"),
            "imported > 0 reads the imported entry"
        );
        assert!(
            !has(&rt, "onboarding-summary-connection"),
            "the done step's rows do not leak into the import step"
        );
    }
    {
        let rt = rt(Scene {
            import_result: Some(ImportSummary {
                imported: 0,
                overwritten: 4,
                source: "Navicat".to_owned(),
            }),
            ..base()
        });
        assert_eq!(
            text_of(&rt, "onboarding-import-success-text"),
            t("onboarding.s1.importUpdated")
                .replace("{count}", "4")
                .replace("{source}", "Navicat"),
            "imported == 0 reads the updated entry"
        );
    }
    {
        let mut rt = rt(Scene {
            import_result: Some(ImportSummary {
                imported: 0,
                overwritten: 0,
                source: String::new(),
            }),
            ..base()
        });
        settle(&mut rt);
        assert!(
            !has(&rt, "onboarding-import-success"),
            "written == 0 hides the banner"
        );
    }
}


#[test]
fn the_submit_button_label_and_disabled_rule() {
    {
        let mut rt = rt(Scene { ..base() });
        settle(&mut rt);
        assert_eq!(
            text_under(&rt, "onboarding-import-submit"),
            t("connShare.importAction"),
            "the app flow's primary label"
        );
        assert!(
            maybe(&rt, "onboarding-import-submit")
                .expect("the submit button")
                .focusable,
            "idle submit is focusable"
        );
        assert_eq!(
            text_of(&rt, "onboarding-import-detecting"),
            "",
            "no detecting line while idle"
        );
    }
    {
        let rt = rt(Scene {
            imp: ImportVm {
                app_import: false,
                ..ImportVm::default()
            },
            ..base()
        });
        assert_eq!(
            text_under(&rt, "onboarding-import-submit"),
            t("connShare.chooseImportFile"),
            "the file flow's pick-file label"
        );
    }
    {
        let rt = rt(Scene {
            imp: ImportVm {
                app_import: false,
                selected_file: Some("/tmp/connections.datazenconnections".to_owned()),
                ..ImportVm::default()
            },
            ..base()
        });
        assert_eq!(
            text_under(&rt, "onboarding-import-submit"),
            t("connShare.importAction"),
            "a chosen file returns the import label"
        );
    }
    {
        let mut rt = rt(Scene {
            imp: ImportVm {
                busy: true,
                ..ImportVm::default()
            },
            detecting: true,
            ..base()
        });
        settle(&mut rt);
        assert_eq!(
            text_under(&rt, "onboarding-import-submit"),
            t("onboarding.s1.importing"),
            "busy reads the importing entry"
        );
        assert!(
            !maybe(&rt, "onboarding-import-submit")
                .expect("the submit button")
                .focusable,
            "busy locks the submit button"
        );
        assert_eq!(
            text_of(&rt, "onboarding-import-detecting"),
            t("onboarding.s1.importDetecting"),
            "detecting reads its own line"
        );
    }
}

#[test]
fn pressing_submit_fires_the_action() {
    let mut rt = rt(Scene { ..base() });
    settle(&mut rt);
    assert_eq!(rt.state.submitted, 0);
    press(&mut rt, "onboarding-import-submit");
    assert_eq!(rt.state.submitted, 1, "one press, one submit");
    press(&mut rt, "onboarding-import-submit");
    assert_eq!(rt.state.submitted, 2, "and it keeps firing");
}


#[test]
fn the_summary_seam_maps_the_result() {
    let outcome = ImportOutcome {
        imported: 5,
        overwritten: 1,
        source_format: Some("SQLite 连接文件".to_owned()),
    };
    assert_eq!(
        import_summary(ImportSource::App(ImportApp::Dbeaver), &outcome),
        ImportSummary {
            imported: 5,
            overwritten: 1,
            source: "SQLite 连接文件".to_owned(),
        }
    );
    let no_format = ImportOutcome {
        imported: 2,
        overwritten: 0,
        source_format: None,
    };
    assert_eq!(
        import_summary(ImportSource::File, &no_format).source,
        t("onboarding.s1.importFileSource")
    );
    assert_eq!(
        import_summary(ImportSource::App(ImportApp::Datagrip), &no_format).source,
        "DataGrip"
    );
    assert_eq!(import_summary(ImportSource::File, &no_format).imported, 2);
    assert_eq!(
        import_summary(ImportSource::File, &no_format).overwritten,
        0
    );
}


#[test]
fn every_part_stays_inside_the_window_horizontally() {
    for dark in [true, false] {
        for state in 0..3 {
            let mut scene = Scene {
                dark,
                detected_apps: vec![
                    ImportApp::Dbeaver,
                    ImportApp::Datagrip,
                    ImportApp::Navicat,
                    ImportApp::Tableplus,
                    ImportApp::Dbx,
                ],
                ..base()
            };
            match state {
                0 => {}
                1 => {
                    scene.import_result = Some(ImportSummary {
                        imported: 3,
                        overwritten: 2,
                        source: "DBeaver".to_owned(),
                    });
                }
                _ => {
                    scene.imp = ImportVm {
                        app_import: false,
                        selected_file: Some(
                            "/tmp/a-very-long-connections-file.datazenconnections".to_owned(),
                        ),
                        ..ImportVm::default()
                    };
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
