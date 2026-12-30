//! T409: `ConnectionCardList` port — keys, card/meta/status rendering, sorting,
//! filter and paging, host callbacks, empty/loading states and geometry at
//! 960×640 / 1440×816 in both palettes.

use std::rc::Rc;

use rune::{col, Cx, El, Env, Runtime, TextEdit};

use datazen_ui::i18n::t;
use datazen_ui::views::home::connection_card_list::{
    connection_card_list, filtered_connections, host_port_label, sorted_connections,
    CardConnectionStatus, ConnectionCardListHostPort, ConnectionCardListVm, ConnectionCardVm,
    COLLAPSED_COUNT,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    Connect(String),
    NewConnection,
    Import,
    Filter(String),
    Expand(bool),
}

#[derive(Clone)]
struct Probe {
    vm: ConnectionCardListVm,
    dark: bool,
    events: Vec<Event>,
}

fn conn(id: &str, name: &str, engine: &str) -> ConnectionCardVm {
    ConnectionCardVm {
        id: id.to_owned(),
        name: name.to_owned(),
        engine: engine.to_owned(),
        host: Some(format!("{engine}.internal")),
        port: Some("5432".to_owned()),
        database: Some("app".to_owned()),
        group: Some("prod".to_owned()),
        pinned: false,
        last_connected_at: None,
    }
}

fn probe(count: usize) -> Probe {
    Probe {
        vm: ConnectionCardListVm {
            connections: (0..count)
                .map(|i| conn(&format!("conn-{i}"), &format!("DB {i}"), "postgresql"))
                .collect(),
            active: Default::default(),
            filter: TextEdit::new(String::new()),
            expanded: false,
            can_import: true,
            loading: false,
        },
        dark: true,
        events: Vec::new(),
    }
}

fn view(s: &Probe, _cx: &mut Cx<Probe>) -> El {
    let host = ConnectionCardListHostPort {
        on_connect: Some(Rc::new(|st: &mut Probe, id: String| {
            st.events.push(Event::Connect(id))
        })),
        on_new_connection: Some(Rc::new(|st: &mut Probe| {
            st.events.push(Event::NewConnection)
        })),
        on_import: Some(Rc::new(|st: &mut Probe| st.events.push(Event::Import))),
        on_filter: Some(Rc::new(|st: &mut Probe, value: String| {
            st.events.push(Event::Filter(value))
        })),
        on_expand: Some(Rc::new(|st: &mut Probe, value: bool| {
            st.events.push(Event::Expand(value))
        })),
        filter_edit: Some(Rc::new(|st: &mut Probe| &mut st.vm.filter)),
    };
    col()
        .w_full()
        .h_full()
        .child(connection_card_list(&s.vm, s.dark, host))
}

fn runtime(p: Probe, size: (f32, f32)) -> Runtime<Probe> {
    let dark = p.dark;
    let mut rt = Runtime::new(
        p,
        view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

fn has<S>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn element<S>(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn texts<S>(rt: &Runtime<S>) -> Vec<String> {
    rt.elements()
        .iter()
        .filter_map(|e| e.text.clone())
        .collect()
}

fn click<S>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key} is laid out before click"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0);
}

fn type_filter<S>(rt: &mut Runtime<S>, text: &str) {
    let (x, y) = rt
        .find("home-connections-filter")
        .unwrap_or_else(|| panic!("filter is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.paste(text);
    rt.frame(0.0);
}

#[test]
fn section_and_card_keys_are_pinned() {
    let mut p = probe(3);
    p.vm.active
        .insert("conn-0".to_owned(), CardConnectionStatus::Connected);
    p.vm.active
        .insert("conn-1".to_owned(), CardConnectionStatus::Connecting);
    let rt = runtime(p, (1440.0, 816.0));
    for key in [
        "home-connections-section",
        "home-connections-filter",
        "connection-conn-0",
        "home-conn-card-conn-0",
        "conn-chip-conn-0",
        "conn-meta-conn-0",
        "connection-conn-2",
        "conn-open-conn-0",
        "home-conn-connect-conn-0",
        "connection-new",
        "empty-new-connection-button",
        "import-connections",
        "empty-import-connections-button",
    ] {
        assert!(has(&rt, key), "{key} is mounted");
    }
    for (key, icon_size) in [
        ("conn-open-conn-0", Some(16.0)),
        ("conn-connecting-conn-1", Some(14.0)),
        ("conn-open-conn-2", Some(16.0)),
    ] {
        let button = element(&rt, key);
        assert!(!button.focusable, "the whole card owns the action");
        let glyph = rt
            .elements()
            .into_iter()
            .find(|el| el.role == "icon" && el.path.starts_with(&button.path));
        assert_eq!(
            glyph.map(|el| [el.rect[2], el.rect[3]]),
            icon_size.map(|size| [size; 2]),
            "{key}"
        );
    }
    assert_eq!(datazen_ui::icons::ICON_ARROW_RIGHT.name, "arrow-right");
    let rendered = texts(&rt);
    for label in [
        "connWin.home.status.connected",
        "connWin.home.status.offline",
        "connWin.home.connections.connect",
    ] {
        assert!(!rendered.iter().any(|text| text == t(label)));
    }
    assert_eq!(
        element(&rt, "conn-connecting-conn-1").label.as_deref(),
        Some(t("conn.connecting"))
    );
    for key in [
        "hub.frequent",
        "common.newConnection",
        "common.importConnections",
    ] {
        assert!(
            rendered.iter().any(|text| text == t(key)),
            "{key}: exact translated text"
        );
    }
    assert_eq!(
        element(&rt, "conn-meta-conn-0").text.as_deref(),
        Some("postgresql.internal:5432 · prod"),
        "host:port and group metadata"
    );
}

#[test]
fn sorting_and_filter_follow_react_rules() {
    let mut pinned = conn("p", "Pinned", "postgresql");
    pinned.pinned = true;
    let mut recent = conn("r", "Recent", "mysql");
    recent.last_connected_at = Some("2026-01-02".to_owned());
    let mut older = conn("o", "Older", "sqlite");
    older.last_connected_at = Some("2026-01-01".to_owned());
    let plain = conn("z", "Zulu", "postgres");
    let sorted =
        sorted_connections(&[plain.clone(), older.clone(), recent.clone(), pinned.clone()]);
    let ids: Vec<&str> = sorted.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["p", "r", "o", "z"], "pinned, then recency, then name");

    let needle = filtered_connections(&sorted, "mysql");
    assert_eq!(needle.len(), 1, "engine label matches the filter");
    assert_eq!(needle[0].id, "r");
    let mut no_host = conn("x", "No host", "redis");
    no_host.host = None;
    no_host.database = None;
    assert_eq!(host_port_label(&no_host), "redis", "engine fallback");
}

#[test]
fn connection_new_import_and_card_actions_reach_the_host() {
    let mut rt = runtime(probe(1), (960.0, 640.0));
    click(&mut rt, "connection-conn-0");
    assert_eq!(rt.state.events, [Event::Connect("conn-0".to_owned())]);

    let mut rt = runtime(probe(1), (960.0, 640.0));
    click(&mut rt, "conn-open-conn-0");
    assert_eq!(rt.state.events, [Event::Connect("conn-0".to_owned())]);

    let mut rt = runtime(probe(1), (960.0, 640.0));
    click(&mut rt, "connection-new");
    click(&mut rt, "import-connections");
    assert_eq!(rt.state.events, [Event::NewConnection, Event::Import]);
}

#[test]
fn filter_and_clear_dispatch_and_empty_state_is_localized() {
    let mut rt = runtime(probe(2), (1440.0, 816.0));
    type_filter(&mut rt, "mysql");
    assert_eq!(
        rt.state.vm.filter.text, "mysql",
        "the host owns the filter text"
    );
    // Keystrokes land through the injected TextEdit accessor; the explicit
    // filter callback is reported by controls such as the clear affordance.

    let mut rt = runtime(probe(1), (960.0, 640.0));
    rt.state.vm.filter = TextEdit::new("zzz-no-match".to_owned());
    rt.invalidate();
    rt.frame(1.0);
    assert!(has(&rt, "home-connections-no-match"));
    assert!(has(&rt, "home-connections-filter-clear"));
    let rendered = texts(&rt);
    assert!(
        rendered.iter().any(|text| text.contains("zzz-no-match")),
        "the query is disclosed"
    );
    click(&mut rt, "home-connections-filter-clear");
    assert_eq!(rt.state.events, [Event::Filter(String::new())]);
}

#[test]
fn six_card_page_expands_and_collapses() {
    assert_eq!(COLLAPSED_COUNT, 6);
    let mut rt = runtime(probe(7), (1440.0, 816.0));
    let visible = |rt: &Runtime<Probe>| {
        (0..7)
            .filter(|i| has(rt, &format!("connection-conn-{i}")))
            .count()
    };
    assert_eq!(visible(&rt), 6, "six cards before expanding");
    assert!(has(&rt, "connections-show-all"));
    assert!(has(&rt, "home-connections-show-all"));
    click(&mut rt, "connections-show-all");
    assert_eq!(
        rt.state.events,
        [Event::Expand(true)],
        "show-all requests expansion"
    );

    let mut p = probe(7);
    p.vm.expanded = true;
    let expanded = runtime(p, (1440.0, 816.0));
    assert_eq!(visible(&expanded), 7, "expanded shows all cards");
    assert!(texts(&expanded)
        .iter()
        .any(|text| text == t("connWin.home.connections.showLess")));
}

#[test]
fn loading_state_is_honest() {
    let mut p = probe(1);
    p.vm.loading = true;
    let rt = runtime(p, (960.0, 640.0));
    assert!(has(&rt, "connections-loading"));
    assert!(
        has(&rt, "connection-conn-0"),
        "loading does not hide known cards"
    );
}

#[test]
fn card_list_fits_both_windows_in_both_palettes() {
    for dark in [true, false] {
        for size in [(960.0, 640.0), (1440.0, 816.0)] {
            let mut p = probe(7);
            p.dark = dark;
            p.vm.active
                .insert("conn-0".to_owned(), CardConnectionStatus::Connected);
            let rt = runtime(p, size);
            for key in [
                "connection-new",
                "import-connections",
                "connection-conn-0",
                "connection-conn-1",
            ] {
                let button = element(&rt, key);
                assert_eq!(
                    (button.radius, button.rect[3]),
                    (
                        9.0,
                        if key.starts_with("connection-conn") {
                            60.
                        } else {
                            28.
                        }
                    ),
                    "{key} dark={dark} {size:?}"
                );
            }
            let outside: Vec<String> = rt
                .elements()
                .iter()
                .filter(|e| {
                    let r = e.rect;
                    r[0] < -0.5
                        || r[1] < -0.5
                        || r[0] + r[2] > size.0 + 0.5
                        || r[1] + r[3] > size.1 + 0.5
                })
                .map(|e| format!("{} {:?}", e.key.as_deref().unwrap_or(&e.path), e.rect))
                .collect();
            assert!(
                outside.is_empty(),
                "card list dark={dark} {size:?}: {} node(s) outside: {outside:?}",
                outside.len()
            );
        }
    }
}

#[test]
fn hovering_cards_and_actions_changes_paint_without_moving_or_connecting() {
    for dark in [false, true] {
        let mut state = probe(1);
        state.dark = dark;
        let mut rt = runtime(state, (960.0, 640.0));
        let k = datazen_ui::ui::kit::kit(dark);
        for (key, color) in [
            ("connection-conn-0", k.c.surface_raised),
            ("connection-new", k.c.submit_hover),
            ("import-connections", k.c.surface_raised),
        ] {
            let before = element(&rt, key).rect;
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_move(x, y);
            rt.frame(0.016);
            rt.settle_all();
            rt.frame(0.25);
            assert_eq!(element(&rt, key).rect, before);
            assert!(element(&rt, key).hover > 0.9, "{key}");
            {
                assert_eq!(element(&rt, key).radius, 9.0, "{key} hover");
            }
            assert!(
                rt.instances.iter().any(|i| {
                    // Rune snaps opposite edges independently, not the width and height.
                    i.rect
                        == [
                            before[0].round(),
                            before[1].round(),
                            (before[0] + before[2]).round() - before[0].round(),
                            (before[1] + before[3]).round() - before[1].round(),
                        ]
                        && i.fill
                            .iter()
                            .zip(color.premul_srgb(1.0))
                            .all(|(a, b)| (a - b).abs() < 0.001)
                }),
                "{key} hover color"
            );
            rt.pointer_move(950.0, 630.0);
            rt.frame(0.016);
            rt.settle_all();
            rt.frame(0.25);
            assert_eq!(element(&rt, key).hover, 0.0);
            assert_eq!(element(&rt, key).rect, before);
        }
        assert!(rt.state.events.is_empty());
    }
}

#[test]
fn filtering_or_resizing_keeps_short_rows_aligned() {
    let mut rt = runtime(probe(5), (1200., 720.));
    for (width, columns) in [(1200., 3), (760., 2), (520., 1), (1200., 3)] {
        rt.set_viewport((width, 720.), 1.);
        rt.frame(0.);
        rt.settle_all();
        rt.frame(0.);
        let first = element(&rt, "connection-conn-0").rect;
        let last = element(&rt, "connection-conn-4").rect;
        let items = (0..5).map(|i| element(&rt, &format!("connection-conn-{i}")).rect);
        assert_eq!(
            items.filter(|r| (r[1] - first[1]).abs() < 1.).count(),
            columns,
            "width {width}"
        );
        assert!(first[2] > 250. && (last[2] - first[2]).abs() < 1.);
    }
}
