//! T510: `QueryTransactionModals` — exact dialog copy, modal options/actions,
//! busy/empty gating and rect geometry at both window sizes in both themes.
//! Every control invokes the same live Tx-bound component the real owners mount.

use std::cell::RefCell;
use std::rc::Rc;

use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::i18n::t;
use datazen_ui::views::query::query_transaction_modals::{
    build_aborted, build_favorite, build_unclosed, can_save_favorite, LiveAction,
    QueryTransactionModalAction as Action, ABORTED_KEY, BODY_KEY, CANCEL_KEY, CONFIRM_KEY,
    DETAIL_KEY, FAVORITE_CANCEL_KEY, FAVORITE_KEY, ROLLBACK_KEY, SAVE_KEY, SKIP_KEY, SQL_KEY,
    TITLE_INPUT_KEY, UNCLOSED_KEY,
};

const MIN: (f32, f32) = (960.0, 640.0);
const NARROW: (f32, f32) = (640.0, 480.0);
const DESIGN: (f32, f32) = (1440.0, 816.0);

// Fixture inputs only; the live renderers do not stage or own a duplicate form.
#[derive(Clone, Default)]
struct TransactionScenario {
    tx_unclosed_open: bool,
    tx_aborted_open: bool,
    tx_aborted_detail: Option<String>,
    tx_busy: bool,
}

#[derive(Clone, Default)]
struct FavoriteScenario {
    open: bool,
    favorite_name: rune::TextEdit,
    favorite_dialog_sql: String,
}

#[derive(Clone)]
struct Scene {
    vm: TransactionScenario,
    favorite: Option<FavoriteScenario>,
    actions: Rc<RefCell<Vec<Action>>>,
    dark: bool,
}

fn vm() -> TransactionScenario {
    TransactionScenario {
        tx_unclosed_open: true,
        tx_aborted_open: true,
        tx_aborted_detail: Some("transaction aborted".to_owned()),
        tx_busy: false,
    }
}

fn favorite() -> FavoriteScenario {
    FavoriteScenario {
        open: true,
        favorite_name: rune::TextEdit::new("My query".to_owned()),
        favorite_dialog_sql: "SELECT 1".to_owned(),
    }
}

fn scene(vm: TransactionScenario, favorite: Option<FavoriteScenario>, dark: bool) -> Scene {
    Scene {
        vm,
        favorite,
        actions: Rc::new(RefCell::new(Vec::new())),
        dark,
    }
}

fn view(s: &Scene, _cx: &mut Cx<Scene>) -> El {
    let mut layer = Vec::new();
    let actions = s.actions.clone();
    let action: LiveAction<Scene> = Rc::new(move |_s, action, _tx| {
        actions.borrow_mut().push(action);
    });
    if s.vm.tx_unclosed_open {
        build_unclosed(s.dark, &mut layer, action.clone());
    }
    if s.vm.tx_aborted_open {
        build_aborted(
            s.vm.tx_aborted_detail.as_deref().unwrap_or_default(),
            s.vm.tx_busy,
            s.dark,
            &mut layer,
            action.clone(),
        );
    }
    if let Some(favorite) = s.favorite.as_ref().filter(|favorite| favorite.open) {
        build_favorite(
            &favorite.favorite_name,
            &favorite.favorite_dialog_sql,
            Rc::new(|s: &mut Scene| &mut s.favorite.as_mut().unwrap().favorite_name),
            0,
            false,
            s.dark,
            &mut layer,
            action,
        );
    }
    col().w_full().h_full().children(layer)
}

fn settle(rt: &mut Runtime<Scene>) {
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
}

fn runtime(scene: Scene, size: (f32, f32)) -> Runtime<Scene> {
    let dark = scene.dark;
    let mut rt = Runtime::new(
        scene,
        view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

fn has_key(rt: &Runtime<Scene>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn text_of(rt: &Runtime<Scene>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text)
        .unwrap_or_default()
}

fn label_of(rt: &Runtime<Scene>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.label)
        .unwrap_or_default()
}

fn click(rt: &mut Runtime<Scene>, key: &str) {
    settle(rt);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn dialog_copy_is_the_exact_react_text() {
    let rt = runtime(scene(vm(), Some(favorite()), true), DESIGN);
    for key in [UNCLOSED_KEY, ABORTED_KEY, FAVORITE_KEY] {
        assert!(has_key(&rt, key), "{key} is mounted");
    }
    assert_eq!(label_of(&rt, UNCLOSED_KEY), t("query.txUnclosedTitle"));
    assert_eq!(label_of(&rt, ABORTED_KEY), t("query.txAbortedTitle"));
    assert_eq!(label_of(&rt, FAVORITE_KEY), t("common.addToFavorites"));
    let rendered: Vec<String> = rt
        .elements()
        .iter()
        .filter_map(|e| e.text.clone())
        .collect();
    for key in ["query.txUnclosedBody", "query.txAbortedBody"] {
        assert!(
            rendered.iter().any(|text| text == t(key)),
            "{key}: exact description copy"
        );
    }
    assert_eq!(text_of(&rt, BODY_KEY), t("query.inTransaction"));
    assert_eq!(text_of(&rt, DETAIL_KEY), "transaction aborted");
    assert_eq!(text_of(&rt, SQL_KEY), "SELECT 1");
    assert_eq!(label_of(&rt, CANCEL_KEY), t("query.txUnclosedCancel"));
    assert_eq!(label_of(&rt, CONFIRM_KEY), t("query.txUnclosedConfirm"));
    assert_eq!(label_of(&rt, SKIP_KEY), t("query.txAbortedSkip"));
    assert_eq!(label_of(&rt, ROLLBACK_KEY), t("query.txAbortedRollback"));
    assert_eq!(label_of(&rt, FAVORITE_CANCEL_KEY), t("common.cancel"));
    assert_eq!(label_of(&rt, SAVE_KEY), t("common.save"));
}

#[test]
fn each_modal_option_routes_through_the_host() {
    // Unclosed: confirm and cancel.
    let mut plan = vm();
    plan.tx_aborted_open = false;
    let mut rt = runtime(scene(plan, None, true), DESIGN);
    click(&mut rt, CONFIRM_KEY);
    assert_eq!(*rt.state.actions.borrow(), [Action::ConfirmUnclosed]);

    let mut plan = vm();
    plan.tx_aborted_open = false;
    let mut rt = runtime(scene(plan, None, true), DESIGN);
    click(&mut rt, CANCEL_KEY);
    assert_eq!(*rt.state.actions.borrow(), [Action::CancelUnclosed]);

    // Aborted: rollback and skip.
    let mut plan = vm();
    plan.tx_unclosed_open = false;
    let mut rt = runtime(scene(plan, None, true), DESIGN);
    click(&mut rt, ROLLBACK_KEY);
    assert_eq!(*rt.state.actions.borrow(), [Action::AbortedRollback]);

    let mut plan = vm();
    plan.tx_unclosed_open = false;
    let mut rt = runtime(scene(plan, None, true), DESIGN);
    click(&mut rt, SKIP_KEY);
    assert_eq!(*rt.state.actions.borrow(), [Action::AbortedSkip]);

    // Favorite: save and cancel.
    let mut rt = runtime(
        scene(TransactionScenario::default(), Some(favorite()), true),
        DESIGN,
    );
    click(&mut rt, SAVE_KEY);
    assert_eq!(*rt.state.actions.borrow(), [Action::FavoriteSave]);

    let mut rt = runtime(
        scene(TransactionScenario::default(), Some(favorite()), true),
        DESIGN,
    );
    click(&mut rt, FAVORITE_CANCEL_KEY);
    assert_eq!(*rt.state.actions.borrow(), [Action::FavoriteCancel]);
}

#[test]
fn busy_abort_actions_and_blank_favorite_are_gated() {
    let mut plan = vm();
    plan.tx_unclosed_open = false;
    plan.tx_busy = true;
    let mut rt = runtime(scene(plan, None, false), MIN);
    assert!(has_key(&rt, SKIP_KEY));
    assert!(has_key(&rt, ROLLBACK_KEY));
    click(&mut rt, ROLLBACK_KEY);
    click(&mut rt, SKIP_KEY);
    assert!(
        rt.state.actions.borrow().is_empty(),
        "txBusy disables the abort actions"
    );

    let mut plan = vm();
    plan.tx_unclosed_open = false;
    plan.tx_aborted_detail = None;
    let rt = runtime(scene(plan, None, true), MIN);
    assert!(
        !has_key(&rt, DETAIL_KEY),
        "a null detail renders no pre block"
    );

    assert!(can_save_favorite("My query"));
    assert!(!can_save_favorite("   "), "blank names cannot be saved");
    let mut blank = favorite();
    blank.favorite_name = rune::TextEdit::new("   ".to_owned());
    let mut rt = runtime(
        scene(TransactionScenario::default(), Some(blank), true),
        MIN,
    );
    assert!(has_key(&rt, TITLE_INPUT_KEY));
    click(&mut rt, SAVE_KEY);
    assert!(
        rt.state.actions.borrow().is_empty(),
        "Save is disabled for a blank title"
    );
}

#[test]
fn closed_dialogs_mount_nothing() {
    let rt = runtime(
        scene(
            TransactionScenario::default(),
            Some(FavoriteScenario::default()),
            true,
        ),
        MIN,
    );
    for key in [UNCLOSED_KEY, ABORTED_KEY, FAVORITE_KEY, DETAIL_KEY] {
        assert!(!has_key(&rt, key), "{key} is not mounted while closed");
    }
}

#[test]
fn geometry_stays_inside_both_windows_in_both_themes() {
    for (width, height) in [NARROW, MIN, DESIGN] {
        for dark in [true, false] {
            let mut plan = vm();
            plan.tx_aborted_detail = Some("x".repeat(400));
            let rt = runtime(scene(plan, Some(favorite()), dark), (width, height));
            for element in rt.elements().into_iter().filter(|e| !e.exiting) {
                let [x, y, w, h] = element.rect;
                assert!(
                    x >= -0.5 && x + w <= width + 0.5,
                    "{width}x{height} dark={dark}: {:?} {:?} overflows horizontally",
                    element.key,
                    element.rect
                );
                assert!(
                    y >= -0.5 && y + h <= height + 0.5,
                    "{width}x{height} dark={dark}: {:?} {:?} overflows vertically",
                    element.key,
                    element.rect
                );
            }
        }
    }
}

#[test]
fn transaction_dialog_widths_match_react_max_w_xl() {
    for size in [NARROW, MIN, DESIGN] {
        let rt = runtime(scene(vm(), None, false), size);
        for key in [UNCLOSED_KEY, ABORTED_KEY] {
            let width = rt
                .elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
                .unwrap_or_else(|| panic!("{key} is laid out at {size:?}"))
                .rect[2];
            assert!(
                (width - 576.0).abs() < 0.5,
                "{key} at {size:?} must match React max-w-xl 576px; got {width}"
            );
        }
    }
}

// ── T510 independent audit (appended; reuses this module's Scene) ────────

use rune::{Key, KeyEvent, Mods};

/// React's FavoriteNameDialog binds `onKeyDown` Enter with the same
/// non-whitespace guard as the Save button (`QueryTransactionModals.tsx:311-313`),
/// and `query.modules.test.tsx` pins "saves on Enter". The coder suite only
/// clicks the Save button; Enter-to-save is untested here.
#[test]
fn audit_enter_in_favorite_title_saves() {
    let mut rt = runtime(
        scene(TransactionScenario::default(), Some(favorite()), true),
        DESIGN,
    );
    let (x, y) = rt
        .find(TITLE_INPUT_KEY)
        .unwrap_or_else(|| panic!("title input laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(
        *rt.state.actions.borrow(),
        [Action::FavoriteSave],
        "Enter in the title field must save, like React's onKeyDown"
    );
}

/// The Enter guard uses `favoriteName.trim()` in React; a whitespace-only title
/// must not fire the save action from the keyboard either.
#[test]
fn audit_enter_in_blank_favorite_title_does_not_save() {
    let mut blank = favorite();
    blank.favorite_name = rune::TextEdit::new("   ".to_owned());
    let mut rt = runtime(
        scene(TransactionScenario::default(), Some(blank), true),
        DESIGN,
    );
    let (x, y) = rt
        .find(TITLE_INPUT_KEY)
        .unwrap_or_else(|| panic!("title input laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(
        rt.state.actions.borrow().is_empty(),
        "a whitespace-only title must not save on Enter; actions {:?}",
        rt.state.actions.borrow()
    );
}

/// React renders the aborted `<pre>` only for a truthy detail string, so an
/// empty string is treated like null (`QueryTransactionModals.tsx:250-254`).
#[test]
fn audit_empty_aborted_detail_renders_no_pre() {
    let mut plan = vm();
    plan.tx_unclosed_open = false;
    plan.tx_aborted_detail = Some(String::new());
    let rt = runtime(scene(plan, None, true), MIN);
    assert!(
        !has_key(&rt, DETAIL_KEY),
        "an empty detail must not mount the pre block"
    );
}

/// React wires each Dialog's `onClose` to the cancel/skip callback
/// (`QueryTransactionModals.tsx:221,238,283`). The port wires `.on_close(...)`;
/// the header close controls are the observable route and were not exercised.
#[test]
fn audit_dialog_close_controls_route_to_cancel_actions() {
    let mut plan = vm();
    plan.tx_aborted_open = false;
    let mut rt = runtime(scene(plan, None, true), DESIGN);
    let key = format!("{UNCLOSED_KEY}-close");
    click(&mut rt, &key);
    assert_eq!(*rt.state.actions.borrow(), [Action::CancelUnclosed]);

    let mut plan = vm();
    plan.tx_unclosed_open = false;
    let mut rt = runtime(scene(plan, None, true), DESIGN);
    let key = format!("{ABORTED_KEY}-close");
    click(&mut rt, &key);
    assert_eq!(*rt.state.actions.borrow(), [Action::AbortedSkip]);

    let mut rt = runtime(
        scene(TransactionScenario::default(), Some(favorite()), true),
        DESIGN,
    );
    let key = format!("{FAVORITE_KEY}-close");
    click(&mut rt, &key);
    assert_eq!(*rt.state.actions.borrow(), [Action::FavoriteCancel]);
}
