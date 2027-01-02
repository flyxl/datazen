
use std::cell::RefCell;
use std::rc::Rc;

use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::i18n::t;
use datazen_ui::ui::kit::kit;
use datazen_ui::views::wapp_icon::WappIconImages;
use datazen_ui::views::wapp_page_shell::WorkspaceTabVm;
use datazen_ui::views::workspace_tab_bar::WorkspaceTabBar;

const W: f32 = 960.0;
const H: f32 = 640.0;


struct Scene {
    tabs: Vec<WorkspaceTabVm>,
    active_key: Option<String>,
    activates: Vec<String>,
    closes: Vec<String>,
    dark: bool,
    icon_wire: WappIconImages,
    asks: Rc<RefCell<Vec<String>>>,
}

fn tab(key: &str, title: &str, icon: Option<&str>) -> WorkspaceTabVm {
    let (wapp_id, page_id) = key.split_once(':').unwrap();
    WorkspaceTabVm {
        key: key.to_owned(),
        wapp_id: wapp_id.to_owned(),
        page_id: page_id.to_owned(),
        title: title.to_owned(),
        icon: icon.map(str::to_owned),
        version: "1.0.0".to_owned(),
    }
}

fn react_fixture_tabs() -> Vec<WorkspaceTabVm> {
    vec![
        tab("acme.bill-audit:quota-check", "Quota Check", None),
        tab("acme.afi:pricing", "Pricing", Some("assets/icon.svg")),
    ]
}

fn scene(tabs: Vec<WorkspaceTabVm>) -> Scene {
    let asks = Rc::new(RefCell::new(Vec::new()));
    let recorder = Rc::clone(&asks);
    let icon_wire: WappIconImages = Rc::new(move |src: &str| {
        recorder.borrow_mut().push(src.to_owned());
        None
    });
    Scene {
        tabs,
        active_key: None,
        activates: Vec::new(),
        closes: Vec::new(),
        dark: true,
        icon_wire,
        asks,
    }
}

fn view(s: &Scene, _cx: &mut Cx<Scene>) -> El {
    let mut probe = col().key("probe").w_full().h_full();
    if let Some(bar) = WorkspaceTabBar::new(&s.tabs, s.active_key.as_deref())
        .on_activate(Rc::new(|s: &mut Scene, key: &str| {
            s.activates.push(key.to_owned());
        }))
        .on_close(Rc::new(|s: &mut Scene, key: &str| {
            s.closes.push(key.to_owned());
        }))
        .images(Rc::clone(&s.icon_wire))
        .build(s.dark)
    {
        probe = probe.child(bar);
    }
    probe
}

fn rt_with(s: Scene, size: (f32, f32)) -> Runtime<Scene> {
    let dark = s.dark;
    let mut rt = Runtime::new(
        s,
        view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    settle(&mut rt);
    rt
}

fn element(rt: &Runtime<Scene>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn has(rt: &Runtime<Scene>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn settle(rt: &mut Runtime<Scene>) {
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<Scene>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn click_revealed(rt: &mut Runtime<Scene>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_move(x, y);
    settle(rt);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}


#[test]
fn nothing_renders_while_no_tab_is_open() {
    let rt = rt_with(scene(Vec::new()), (W, H));
    assert!(has(&rt, "probe"), "the probe window is laid out");
    assert!(!has(&rt, "workspace-tabbar"), "React returns null");
    assert!(!has(&rt, "workspace-tabbar-strip"));
}


#[test]
fn one_entry_per_open_tab_with_the_tab_keys_and_tooltips() {
    let mut s = scene(react_fixture_tabs());
    s.active_key = Some("acme.afi:pricing".to_owned());
    let rt = rt_with(s, (W, H));
    let e1 = element(&rt, "workspace-tab-acme.bill-audit:quota-check");
    let e2 = element(&rt, "workspace-tab-acme.afi:pricing");
    assert!(e1.rect[0] < e2.rect[0], "the fixture order holds");
    assert!((e1.rect[1] - e2.rect[1]).abs() < 0.5, "one bar line");
    assert!((e1.rect[3] - e2.rect[3]).abs() < 0.5, "same-height entries");
    assert!((e2.rect[0] - (e1.rect[0] + e1.rect[2])).abs() < 0.5, "border-r to border-r");

    assert_eq!(
        element(&rt, "workspace-tab-acme.bill-audit:quota-check-title").text.as_deref(),
        Some("Quota Check")
    );
    assert_eq!(
        element(&rt, "workspace-tab-acme.afi:pricing-title").text.as_deref(),
        Some("Pricing")
    );
    assert_eq!(
        e1.help.as_deref(),
        Some("Quota Check · v1.0.0"),
        "the tooltip template: title, middot, v(version)"
    );
    assert_eq!(e2.help.as_deref(), Some("Pricing · v1.0.0"));

    assert_eq!(element(&rt, "workspace-tab-acme.bill-audit:quota-check-activate").role, "button");
}

#[test]
fn the_bar_chrome_and_entry_geometry_hold() {
    let mut s = scene(react_fixture_tabs());
    s.active_key = Some("acme.afi:pricing".to_owned());
    let rt = rt_with(s, (W, H));
    let k = kit(true);
    let root = element(&rt, "workspace-tabbar");
    assert_eq!((root.rect[0], root.rect[1]), (0.0, 0.0), "the pane's top edge");
    assert!((root.rect[2] - W).abs() < 0.5, "fills the pane at {W}pt");
    assert_eq!(root.fill, k.c.layer_01, "bg-surface-alt");
    let strip = element(&rt, "workspace-tabbar-strip");
    assert!((strip.rect[2] - W).abs() < 0.5, "flex-1");

    let e1 = element(&rt, "workspace-tab-acme.bill-audit:quota-check");
    assert!((root.rect[3] - e1.rect[3]).abs() < 0.5, "the bar wraps the entries");

    let icon = element(&rt, "workspace-tab-acme.bill-audit:quota-check-icon");
    assert_eq!((icon.rect[2], icon.rect[3]), (14.0, 14.0), "h-3.5 w-3.5");
    assert!((icon.rect[0] - 12.0).abs() < 0.5, "px-3");
    assert!((icon.rect[1] - (e1.rect[1] + 8.0) - 1.0).abs() < 0.75, "py-2: icon {:?} e1 {:?}", icon.rect, e1.rect);
    let title = element(&rt, "workspace-tab-acme.bill-audit:quota-check-title");
    assert!((title.rect[0] - (icon.rect[0] + 14.0 + 6.0)).abs() < 0.5, "gap-1.5");
    assert!(title.rect[2] <= 160.5, "max-w-[160px]");

    let close = element(&rt, "workspace-tab-acme.bill-audit:quota-check-close");
    assert!((close.rect[0] - (title.rect[0] + title.rect[2] + 6.0)).abs() < 0.5, "gap-1.5");
    assert!((close.rect[2] - 16.0).abs() < 0.5 && (close.rect[3] - 16.0).abs() < 0.5, "p-0.5 + h-3 w-3");
    assert_eq!(close.role, "button");

    let underline = element(&rt, "workspace-tab-acme.bill-audit:quota-check-underline");
    assert!(
        (underline.rect[1] - (e1.rect[1] + e1.rect[3] - 2.0)).abs() < 0.5
            && (underline.rect[3] - 2.0).abs() < 0.5
            && (underline.rect[2] - e1.rect[2]).abs() < 0.5,
        "absolute inset-x-0 bottom-0 h-0.5, in flow"
    );
}

#[test]
fn the_active_entry_tints_and_carries_the_underline() {
    let mut s = scene(react_fixture_tabs());
    s.active_key = Some("acme.afi:pricing".to_owned());
    let rt = rt_with(s, (W, H));
    let k = kit(true);
    let active = element(&rt, "workspace-tab-acme.afi:pricing");
    assert_eq!(active.fill, k.c.bg_base, "bg-surface");
    assert_eq!(
        element(&rt, "workspace-tab-acme.afi:pricing-title").text_color,
        Some(k.c.text_base),
        "text-fg"
    );
    assert_eq!(
        element(&rt, "workspace-tab-acme.afi:pricing-underline").fill,
        k.c.bg_accent,
        "the accent underline"
    );
    let inactive = element(&rt, "workspace-tab-acme.bill-audit:quota-check");
    assert_eq!(inactive.fill.a, 0.0, "no inactive fill");
    assert_eq!(
        element(&rt, "workspace-tab-acme.bill-audit:quota-check-title").text_color,
        Some(k.c.text_muted),
        "text-fg-secondary"
    );
    assert_eq!(
        element(&rt, "workspace-tab-acme.bill-audit:quota-check-underline").fill.a,
        0.0,
        "opacity-0"
    );
}


#[test]
fn a_press_activates_the_tab() {
    let mut s = scene(react_fixture_tabs());
    s.active_key = Some("acme.afi:pricing".to_owned());
    let mut rt = rt_with(s, (W, H));
    click(&mut rt, "workspace-tab-acme.bill-audit:quota-check-activate");
    assert_eq!(
        rt.state.activates,
        vec!["acme.bill-audit:quota-check".to_owned()],
        "the press carries the tab key"
    );
    assert!(rt.state.closes.is_empty(), "an entry press never closes");
}

#[test]
fn the_close_button_closes_its_tab_with_the_common_label() {
    let rt = rt_with(scene(react_fixture_tabs()), (W, H));
    assert_eq!(
        element(&rt, "workspace-tab-acme.bill-audit:quota-check-close").label.as_deref(),
        Some(format!("{} {}", t("common.close"), "Quota Check").as_str()),
        "the aria-label names the tab it closes"
    );

    let mut rt = rt_with(scene(react_fixture_tabs()), (W, H));
    click_revealed(&mut rt, "workspace-tab-acme.bill-audit:quota-check-close");
    assert_eq!(
        rt.state.closes,
        vec!["acme.bill-audit:quota-check".to_owned()],
        "the close press carries the tab key"
    );
    assert!(rt.state.activates.is_empty(), "a close press never activates");
}

#[test]
fn only_the_contributed_icon_asks_for_its_picture() {
    let rt = rt_with(scene(react_fixture_tabs()), (W, H));
    let asks = rt.state.asks.borrow();
    assert!(!asks.is_empty(), "the icon-bearing tab asked for its picture");
    assert!(
        asks.iter().all(|src| src == "datazen://acme.afi/assets/icon.svg"),
        "only the AFI pricing icon asks (the icon-less tab falls back): {asks:?}"
    );
}


#[test]
fn the_mount_tree_geometry_holds_at_both_themes() {
    for (dark, (w, h)) in [(true, (960.0, 640.0)), (false, (1440.0, 816.0))] {
        let mut s = scene(react_fixture_tabs());
        s.active_key = Some("acme.afi:pricing".to_owned());
        s.dark = dark;
        let rt = rt_with(s, (w, h));
        let k = kit(dark);
        let root = element(&rt, "workspace-tabbar");
        assert_eq!(root.fill, k.c.layer_01, "bg-surface-alt (dark={dark})");
        assert!((root.rect[2] - w).abs() < 0.5, "fills the pane (dark={dark})");
        let icon = element(&rt, "workspace-tab-acme.bill-audit:quota-check-icon");
        assert_eq!((icon.rect[2], icon.rect[3]), (14.0, 14.0), "dark={dark}");
        assert_eq!(
            element(&rt, "workspace-tab-acme.afi:pricing-underline").fill,
            k.c.bg_accent,
            "the accent underline (dark={dark})"
        );

        for e in rt.elements() {
            if e.exiting {
                continue;
            }
            let [ex, ey, ew, eh] = e.rect;
            assert!(
                ex >= 0.0 && ey >= 0.0 && ex + ew <= w + 0.5 && ey + eh <= h + 0.5,
                "{} at {ex},{ey} {ew}x{eh} escapes {w}x{h} (dark={dark})",
                e.key.clone().unwrap_or_else(|| "?".to_owned())
            );
        }
    }
}
