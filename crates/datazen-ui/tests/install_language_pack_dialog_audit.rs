
use std::rc::Rc;

use rune::{col, Env, El, Runtime};

use datazen_ui::views::install_language_pack_dialog::{
    InstallLanguagePackDialog, InstallLanguagePackDialogState,
};
use datazen_ui_api::{NativeLanguagePackInstallReview, NativeLanguagePackPreview};

fn preview() -> (NativeLanguagePackInstallReview, String) {
    (NativeLanguagePackInstallReview {
        token: "pick-token-1".to_owned(),
        preview: NativeLanguagePackPreview {
            code: "ja-JP".to_owned(),
            label: "日本語".to_owned(),
            version: "1.2.0".to_owned(),
            author: Some("Acme".to_owned()),
            messages: 120,
            domains: vec![("core".to_owned(), 7), ("settings".to_owned(), 113)],
            sha256: "ab".repeat(32),
        },
    }, "lang-pack.zip".to_owned())
}

#[derive(Clone)]
struct AuditState {
    dialog: InstallLanguagePackDialogState,
    open: bool,
    dark: bool,
    pick_answer: Option<Option<(NativeLanguagePackInstallReview, String)>>,
    pick_error: Option<String>,
    install_error: Option<String>,
    closes: usize,
    installs: usize,
    installs_with: Vec<String>,
}

impl AuditState {
    fn scene() -> Self {
        Self {
            dialog: InstallLanguagePackDialogState::new(),
            open: true,
            dark: true,
            pick_answer: None,
            pick_error: None,
            install_error: None,
            closes: 0,
            installs: 0,
            installs_with: Vec::new(),
        }
    }
}

fn view(s: &AuditState, _cx: &mut rune::Cx<AuditState>) -> El {
    let mut layer = Vec::new();
    InstallLanguagePackDialog::<AuditState>::new(&s.dialog, s.open)
        .on_close(|s: &mut AuditState| s.closes += 1)
        .on_pick(|s: &mut AuditState| {
            if !s.dialog.begin_pick() {
                return;
            }
            if let Some(error) = s.pick_error.clone() {
                s.dialog.note_pick_error(error);
            } else {
                s.dialog.note_pick(s.pick_answer.take().flatten());
            }
        })
        .on_back(|s: &mut AuditState| s.dialog.back_to_select())
        .on_install(|s: &mut AuditState| {
            let token = s.dialog.pick_token().unwrap_or_default().to_owned();
            if !s.dialog.begin_install() {
                return;
            }
            s.installs += 1;
            s.installs_with.push(token);
            match s.install_error.clone() {
                Some(error) => s.dialog.note_install_error(error),
                None => {
                    s.dialog = InstallLanguagePackDialogState::default();
                    s.closes += 1;
                }
            }
        })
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

fn text_of(rt: &Runtime<AuditState>, key: &str) -> String {
    let elements = rt.elements();
    let Some(root) = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)) else {
        return String::new();
    };
    let path = format!("{}/", root.path);
    elements.iter()
        .filter(|e| !e.exiting && (e.path == root.path || e.path.starts_with(&path)))
        .filter_map(|e| e.text.as_deref())
        .collect::<Vec<_>>().join(" ")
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
fn a_cancelled_picker_stays_on_select() {
    let mut scene = AuditState::scene();
    scene.pick_answer = Some(None);
    let mut rt = rt(scene);
    press(&mut rt, "language-pack-install-pick");
    let state = rt.state.clone();
    assert!(state.dialog.review.is_none());
    assert!(state.dialog.pick_token().is_none());
    assert!(state.dialog.error.is_none(), "a cancel is silent");
    assert_eq!(state.closes, 0);
    assert!(has(&rt, "language-pack-install-pick"));
}

#[test]
fn the_review_shows_manifest_domains_and_file() {
    let mut scene = AuditState::scene();
    scene.pick_answer = Some(Some(preview()));
    let mut rt = rt(scene);
    press(&mut rt, "language-pack-install-pick");
    let state = rt.state.clone();
    assert_eq!(state.dialog.review.as_ref(), Some(&preview()));
    assert_eq!(state.dialog.pick_token(), Some("pick-token-1"));
    assert_eq!(state.installs, 0);
    assert!(!rt.state.dialog.clone().begin_pick());
    assert!(has(&rt, "language-pack-review"));
    assert!(has(&rt, "language-pack-review-domains"));
    assert!(text_of(&rt, "language-pack-domain-core").contains('7'));
    assert_eq!(text_of(&rt, "language-pack-review-file"), "lang-pack.zip");
    assert!(text_of(&rt, "language-pack-review").contains("120"));
    assert!(text_of(&rt, "language-pack-review").contains("Acme"));
    assert!(text_of(&rt, "language-pack-domain-settings").contains("113"));
    assert!(!text_of(&rt, "language-pack-review").contains(preview().0.preview.sha256.as_str()));
    assert!(!text_of(&rt, "language-pack-review").contains("pick-token-1"));
    let mut oversized = preview();
    oversized.0.preview.messages = usize::MAX;
    oversized.0.preview.domains[0].1 = usize::MAX;
    let mut scene = AuditState::scene();
    scene.pick_answer = Some(Some(oversized.clone()));
    let mut large = self::rt(scene);
    press(&mut large, "language-pack-install-pick");
    assert_eq!(large.state.dialog.review.as_ref(), Some(&oversized));
    assert!(text_of(&large, "language-pack-review").contains(u32::MAX.to_string().as_str()));
    assert_eq!(text_of(&large, "language-pack-domain-core"), format!("core · {}", u32::MAX));
    assert!(text_of(&rt, "language-pack-review-code").contains("ja-JP"));
    assert!(text_of(&rt, "language-pack-review-version").contains("1.2.0"));
}

#[test]
fn the_confirm_installs_with_the_token_and_closes() {
    let mut scene = AuditState::scene();
    scene.pick_answer = Some(Some(preview()));
    let mut rt = rt(scene);
    press(&mut rt, "language-pack-install-pick");
    press(&mut rt, "language-pack-install-confirm");
    let state = rt.state.clone();
    assert_eq!(state.installs, 1);
    assert_eq!(state.installs_with, vec!["pick-token-1".to_owned()]);
    assert!(state.closes >= 1, "the host closed on success");
    assert!(state.dialog.review.is_none(), "the owner retires the review on success");
}

#[test]
fn a_rejected_inspection_shows_the_error_inline() {
    let mut scene = AuditState::scene();
    scene.pick_error = Some("invalid language pack: empty label".to_owned());
    let mut rt = rt(scene);
    press(&mut rt, "language-pack-install-pick");
    let state = rt.state.clone();
    assert!(state.dialog.review.is_none());
    assert!(state.dialog.error.as_deref().unwrap_or_default().contains("empty label"));
    assert!(has(&rt, "language-pack-install-pick"), "the pick button remains");
    assert!(rt
        .elements()
        .into_iter()
        .any(|e| !e.exiting
            && e.key.as_deref() == Some("language-pack-install-error")));
}

#[test]
fn a_rejected_install_returns_to_select_with_the_error() {
    let mut scene = AuditState::scene();
    scene.pick_answer = Some(Some(preview()));
    scene.install_error = Some("conflicts with built-in".to_owned());
    let mut rt = rt(scene);
    press(&mut rt, "language-pack-install-pick");
    press(&mut rt, "language-pack-install-confirm");
    let state = rt.state.clone();
    assert!(state.dialog.review.is_none());
    assert!(state.dialog.error.as_deref().unwrap_or_default().contains("conflicts with built-in"));
    assert_eq!(state.closes, 0, "the dialog stays open");
    assert!(has(&rt, "language-pack-install-pick"));
}

#[test]
fn the_back_press_resets_everything() {
    let mut scene = AuditState::scene();
    scene.pick_answer = Some(Some(preview()));
    let mut rt = rt(scene);
    press(&mut rt, "language-pack-install-pick");
    press(&mut rt, "language-pack-install-back");
    let state = rt.state.clone();
    assert!(state.dialog.review.is_none());
    assert!(state.dialog.pick_token().is_none());
    assert!(state.dialog.review.as_ref().map(|(_, label)| label.as_str()).unwrap_or_default().is_empty());
    assert!(state.dialog.error.is_none());
}

#[test]
fn closed_mounts_nothing() {
    let mut scene = AuditState::scene();
    scene.open = false;
    let rt = rt(scene);
    assert!(!has(&rt, "language-pack-install-pick"));
    assert!(rt.elements().into_iter().all(|e| e.key != Some("install-language-pack-dialog".to_string().into())));
    let _ = Rc::new(0);
}
