//! T010: MigrationEndpointsBar — the controlled source/target endpoint bar.
//!
//! Probes the rendered element tree (keys, roles, labels, i18n text, conditional
//! blocks, disabled state), drives the real kit Selects through a
//! pointer journey, then checks key stability and two-theme/two-size geometry.
//! Every assertion observes the runtime tree, not the component's own report.

use rune::{col, Cx, El, Env, Runtime};

use datazen_ui::components::migration::migration_endpoints_bar::{
    EndpointOption, EndpointsBarVm, MigrationEndpointsBar, SelectSlot,
};
use datazen_ui::i18n::{has, t};

const PREFIX: &str = "data-sync";

fn env() -> Env {
    Env {
        system_dark: true,
        scale: 1.0,
    }
}

/// Host state: the VM snapshot plus every action counter. Callbacks write the
/// values back into the VM, exactly as a host view model would.
#[derive(Clone)]
struct Probe {
    vm: EndpointsBarVm,
    dark: bool,
    source_changes: Vec<String>,
    target_changes: Vec<String>,
    source_db_changes: Vec<String>,
    target_db_changes: Vec<String>,
    source_schema_changes: Vec<String>,
    target_schema_changes: Vec<String>,
    stack_grid: bool,
    source_only: bool,
    toggles: usize,
    closes: usize,
}

impl Default for Probe {
    fn default() -> Self {
        Self {
            vm: EndpointsBarVm::default(),
            dark: true,
            source_changes: Vec::new(),
            target_changes: Vec::new(),
            source_db_changes: Vec::new(),
            target_db_changes: Vec::new(),
            source_schema_changes: Vec::new(),
            target_schema_changes: Vec::new(),
            stack_grid: false,
            source_only: false,
            toggles: 0,
            closes: 0,
        }
    }
}

/// A bar with two real options per endpoint and both ids selected.
fn seeded() -> Probe {
    let mut p = Probe::default();
    p.vm.source.options = vec![
        EndpointOption::new("src-1", "Source One"),
        EndpointOption::new("src-2", "Source Two"),
    ];
    p.vm.target.options = vec![
        EndpointOption::new("dst-1", "Target One"),
        EndpointOption::new("dst-2", "Target Two"),
    ];
    p.vm.source.connection_id = "src-1".into();
    p.vm.target.connection_id = "dst-1".into();
    p.vm.source.databases = vec!["db_s1".into(), "db_s2".into()];
    p.vm.target.databases = vec!["db_t1".into(), "db_t2".into()];
    p.vm.source.database = "db_s1".into();
    p.vm.target.database = "db_t1".into();
    p
}

fn view(s: &Probe, _cx: &mut Cx<Probe>) -> El {
    let bar = MigrationEndpointsBar::<Probe>::new(s.vm.clone())
        .stack_grid(s.stack_grid)
        .source_only(s.source_only)
        .on_source_change(|st: &mut Probe, v| {
            st.source_changes.push(v.clone());
            st.vm.source.connection_id = v;
            st.vm.open = None; // React closes the listbox on a choice
        })
        .on_target_change(|st: &mut Probe, v| {
            st.target_changes.push(v.clone());
            st.vm.target.connection_id = v;
            st.vm.open = None;
        })
        .on_source_database_change(|st: &mut Probe, v| {
            st.source_db_changes.push(v.clone());
            st.vm.source.database = v;
            st.vm.open = None;
        })
        .on_target_database_change(|st: &mut Probe, v| {
            st.target_db_changes.push(v.clone());
            st.vm.target.database = v;
            st.vm.open = None;
        })
        .on_source_schema_change(|st: &mut Probe, v| {
            st.source_schema_changes.push(v.clone());
            st.vm.source.schema = v;
            st.vm.open = None;
        })
        .on_target_schema_change(|st: &mut Probe, v| {
            st.target_schema_changes.push(v.clone());
            st.vm.target.schema = v;
            st.vm.open = None;
        })
        .on_toggle(|st: &mut Probe, slot: SelectSlot| {
            st.toggles += 1;
            st.vm.open = if st.vm.open == Some(slot) {
                None
            } else {
                Some(slot)
            };
        })
        .on_close(|st: &mut Probe| {
            st.closes += 1;
            st.vm.open = None;
        });
    col().w_full().h_full().child(bar.build(s.dark))
}

fn element<S>(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn has_key<S>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn key_count<S>(rt: &Runtime<S>, key: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| e.key.as_deref() == Some(key))
        .count()
}

fn click<S>(rt: &mut Runtime<S>, key: &str) {
    // Read the centre from the element tree: overlay rows (kit listboxes) can
    // exist in the scene a frame before `find` reports them as drawn.
    let r = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key} is laid out"))
        .rect;
    let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0); // let the overlay layer settle for the next probe
}

fn texts<S>(rt: &Runtime<S>) -> Vec<String> {
    rt.elements()
        .iter()
        .filter_map(|e| e.text.clone())
        .collect()
}

fn assert_in_window<S>(rt: &Runtime<S>, w: f32, h: f32, label: &str) {
    let mut outside = Vec::new();
    for e in rt.elements() {
        let r = e.rect;
        if r[0] < -0.5 || r[1] < -0.5 || r[0] + r[2] > w + 0.5 || r[1] + r[3] > h + 0.5 {
            outside.push(format!("{} {:?}", e.key.unwrap_or(e.path), r));
        }
    }
    assert!(
        outside.is_empty(),
        "{label}: {} node(s) out of window {w}x{h}: {outside:?}",
        outside.len()
    );
}

#[test]
fn i18n_keys_from_the_react_source_all_resolve_and_render_localized_text() {
    // I18n keys used by the actual three wizard layouts.
    for key in [
        "sync.source",
        "sync.target",
        "sync.selectSource",
        "sync.selectTarget",
        "common.database",
        "common.selectDatabase",
        "sync.schema",
        "sync.selectSchema",
        "transfer.readOnlyHint",
        "common.selectConnection",
        "transfer.source",
        "transfer.target",
    ] {
        assert!(has(key), "{key} must be in the zh-CN locale table");
        // A missing key echoes itself; a real entry yields different text
        // (e.g. "sync.schema" resolves to the ASCII "Schema", which is fine).
        assert_ne!(t(key), key, "{key} must not echo the key");
    }

    let mut rt = Runtime::new(seeded(), view, (960.0, 640.0), env());
    rt.frame(0.0);

    // The visible labels are the exact resolved keys, never raw key echoes.
    let known: Vec<&str> = vec![
        "sync.source",
        "sync.target",
        "common.database",
        "sync.selectSchema",
    ];
    let shown = texts(&rt);
    assert!(
        shown.iter().any(|s| s == &t("sync.source").to_uppercase()),
        "source label"
    );
    assert!(
        shown.iter().any(|s| s == &t("sync.target").to_uppercase()),
        "target label"
    );
    assert_eq!(
        element(&rt, &format!("{PREFIX}-source-label"))
            .text
            .as_deref(),
        Some(t("sync.source").to_uppercase().as_str()),
        "source column label is the i18n string"
    );
    assert_eq!(
        element(&rt, &format!("{PREFIX}-target-label"))
            .text
            .as_deref(),
        Some(t("sync.target").to_uppercase().as_str()),
        "target column label is the i18n string"
    );
    assert!(
        !has_key(&rt, &format!("{PREFIX}-source-database-label")),
        "the actual React grid omits the database caption"
    );
    assert_eq!(
        element(&rt, &format!("{PREFIX}-source-database-field-trigger")).role,
        "combobox"
    );
    for key in known {
        assert!(
            !shown.iter().any(|s| s == key),
            "no rendered key echo: {key}"
        );
    }
}

#[test]
fn mounted_wizard_prefixes_and_empty_option_rules_match_react() {
    for (prefix, source_label, target_label, empty) in [
        ("data-sync", "sync.source", "sync.target", false),
        ("schema-diff", "sync.source", "sync.target", false),
        ("data-transfer", "transfer.source", "transfer.target", true),
    ] {
        let mut p = seeded();
        p.vm.test_id_prefix = prefix.into();
        p.vm.source.connection_id.clear();
        p.vm.target.connection_id.clear();
        p.vm.include_empty_connection_option = empty;
        p.vm.hide_database_until_connected = empty;
        let mut rt = Runtime::new(p, view, (960.0, 640.0), env());
        rt.frame(0.0);
        assert_eq!(
            element(&rt, &format!("{prefix}-source-label"))
                .text
                .as_deref(),
            Some(t(source_label).to_uppercase().as_str())
        );
        assert_eq!(
            element(&rt, &format!("{prefix}-target-label"))
                .text
                .as_deref(),
            Some(t(target_label).to_uppercase().as_str())
        );
        let shown = texts(&rt);
        let (source_placeholder, target_placeholder) = if empty {
            ("common.selectConnection", "common.selectConnection")
        } else {
            ("sync.selectSource", "sync.selectTarget")
        };
        assert!(shown.iter().any(|s| s == t(source_placeholder)));
        assert!(shown.iter().any(|s| s == t(target_placeholder)));
        click(
            &mut rt,
            &format!("{prefix}-source-connection-field-trigger"),
        );
        assert!(has_key(&rt, "option0"));
        assert_eq!(has_key(&rt, "option2"), empty);
        click(&mut rt, if empty { "option2" } else { "option1" });
        assert_eq!(rt.state.source_changes, ["src-2"]);
        if empty {
            click(
                &mut rt,
                &format!("{prefix}-source-connection-field-trigger"),
            );
            assert!(has_key(&rt, "option2"));
            click(&mut rt, "option0");
            assert_eq!(rt.state.source_changes, ["src-2", ""]);
            assert!(rt.state.vm.source.connection_id.is_empty());
            assert!(!has_key(&rt, &format!("{prefix}-source-database")));
        }
    }
}

#[test]
fn source_and_target_selectors_render_and_a_choice_reaches_each_callback() {
    let mut rt = Runtime::new(seeded(), view, (960.0, 640.0), env());
    rt.frame(0.0);

    for side in ["source", "target"] {
        assert!(
            has_key(&rt, &format!("{PREFIX}-{side}")),
            "{side} column is mounted"
        );
        assert!(has_key(
            &rt,
            &format!("{PREFIX}-{side}-connection-field-trigger")
        ));
        assert!(has_key(
            &rt,
            &format!("{PREFIX}-{side}-database-field-trigger")
        ));
    }
    let source_trigger = element(&rt, &format!("{PREFIX}-source-connection-field-trigger"));
    assert_eq!(source_trigger.role, "combobox", "source is a real select");
    let target_trigger = element(&rt, &format!("{PREFIX}-target-connection-field-trigger"));
    assert_eq!(target_trigger.role, "combobox", "target is a real select");
    assert!(source_trigger.focusable, "source selector takes focus");
    assert!(target_trigger.focusable, "target selector takes focus");

    // Drive the real kit listbox: option0 is "Source One", option1 "Source Two".
    click(
        &mut rt,
        &format!("{PREFIX}-source-connection-field-trigger"),
    );
    assert!(has_key(&rt, "option1"), "the source listbox opened");
    click(&mut rt, "option1");
    assert_eq!(
        rt.state.source_changes,
        vec!["src-2".to_owned()],
        "the source reports the option value, not its label"
    );
    assert_eq!(rt.state.vm.source.connection_id, "src-2");

    click(
        &mut rt,
        &format!("{PREFIX}-target-connection-field-trigger"),
    );
    assert!(has_key(&rt, "option1"), "the target listbox opened");
    click(&mut rt, "option1");
    assert_eq!(
        rt.state.target_changes,
        vec!["dst-2".to_owned()],
        "the target reports the option value, not its label"
    );
    assert_eq!(rt.state.vm.target.connection_id, "dst-2");
}

#[test]
fn database_and_schema_selectors_report_values_and_manage_open_state() {
    let mut p = seeded();
    p.vm.source.schemas = vec!["public".into(), "audit".into()];
    let mut rt = Runtime::new(p, view, (960.0, 640.0), env());
    rt.frame(0.0);

    assert!(has_key(&rt, &format!("{PREFIX}-source-schema")));
    assert!(!has_key(&rt, &format!("{PREFIX}-target-schema")));

    click(&mut rt, &format!("{PREFIX}-source-database-field-trigger"));
    assert!(rt.state.toggles >= 1, "a press routes the slot to the host");
    assert!(has_key(&rt, "option1"), "the database listbox opened");
    click(&mut rt, "option1");
    assert_eq!(
        rt.state.source_db_changes,
        vec!["db_s2".to_owned()],
        "a database choice reports its value"
    );
    assert_eq!(rt.state.vm.source.database, "db_s2");

    click(&mut rt, &format!("{PREFIX}-source-schema-field-trigger"));
    assert!(has_key(&rt, "option1"), "the schema listbox opened");
    click(&mut rt, "option1");
    assert_eq!(
        rt.state.source_schema_changes,
        vec!["audit".to_owned()],
        "a schema choice reports its value"
    );
    assert_eq!(rt.state.vm.source.schema, "audit");
}

#[test]
fn sql_file_source_only_has_no_target_controls_or_actions() {
    let mut p = seeded();
    p.vm.test_id_prefix = "data-transfer".into();
    p.source_only = true;
    let mut rt = Runtime::new(p, view, (960.0, 640.0), env());
    rt.frame(0.0);
    assert!(has_key(&rt, "data-transfer-source"));
    for key in [
        "target",
        "target-connection-field-trigger",
        "target-database",
        "swap",
        "compare",
    ] {
        assert!(!has_key(&rt, &format!("data-transfer-{key}")));
    }
    click(&mut rt, "data-transfer-source-connection-field-trigger");
    click(&mut rt, "option1");
    assert_eq!(rt.state.source_changes, ["src-2"]);
    assert!(rt.state.target_changes.is_empty());
}

#[test]
fn disabled_target_stays_visible_and_keyboard_skips_it_with_focus_restored() {
    let mut p = seeded();
    p.vm.target
        .options
        .insert(1, EndpointOption::new("blocked", "Blocked").disabled(true));
    let mut rt = Runtime::new(p, view, (960.0, 640.0), env());
    rt.frame(0.0);
    let field = format!("{PREFIX}-target-connection-field");
    let trigger = format!("{field}-trigger");
    click(&mut rt, &trigger);
    rt.settle_all();
    let blocked = format!("{field}-option-1");
    assert!(
        has_key(&rt, &blocked),
        "unavailable target is still visible"
    );
    assert!(!element(&rt, &blocked).focusable);
    click(&mut rt, &blocked);
    assert!(rt.state.target_changes.is_empty());
    let press = |rt: &mut Runtime<Probe>, key| {
        rt.key(rune::KeyEvent::from(key));
        rt.frame(1.0 / 60.0);
        rt.settle_all();
    };
    press(&mut rt, rune::Key::Escape);
    assert!(rt
        .presented_focus_key()
        .is_some_and(|key| key.ends_with(&trigger)));
    click(&mut rt, &trigger);
    rt.settle_all();
    press(&mut rt, rune::Key::Home);
    press(&mut rt, rune::Key::Down);
    assert!(rt
        .presented_focus_key()
        .is_some_and(|key| key.ends_with(&format!("{field}-option-2"))));
    press(&mut rt, rune::Key::Enter);
    assert_eq!(rt.state.target_changes, ["dst-2"]);
    assert!(rt.state.vm.open.is_none());
    assert!(rt
        .presented_focus_key()
        .is_some_and(|key| key.ends_with(&trigger)));
}

#[test]
fn session_errors_and_read_only_hints_follow_the_react_conditions() {
    let mut p = seeded();
    p.vm.source.session_error = Some("source refused".to_owned());
    p.vm.target.session_error = Some("target refused".to_owned());
    p.vm.target.read_only_hint = true;
    let mut rt = Runtime::new(p, view, (960.0, 640.0), env());
    rt.frame(0.0);
    assert_eq!(
        element(&rt, &format!("{PREFIX}-source-session-error"))
            .text
            .as_deref(),
        Some("source refused"),
        "source session error is the host message"
    );
    assert_eq!(
        element(&rt, &format!("{PREFIX}-target-session-error"))
            .text
            .as_deref(),
        Some("target refused"),
        "target session error is the host message"
    );
    assert_eq!(
        element(&rt, &format!("{PREFIX}-target-read-only-hint"))
            .text
            .as_deref(),
        Some(t("transfer.readOnlyHint")),
        "the read-only hint uses the i18n string"
    );
    assert!(
        !has_key(&rt, &format!("{PREFIX}-source-read-only-hint")),
        "the source column never shows the read-only hint"
    );

    // Without values, none of the three conditional blocks is mounted.
    let mut rt = Runtime::new(seeded(), view, (960.0, 640.0), env());
    rt.frame(0.0);
    assert!(!has_key(&rt, &format!("{PREFIX}-source-session-error")));
    assert!(!has_key(&rt, &format!("{PREFIX}-target-session-error")));
    assert!(!has_key(&rt, &format!("{PREFIX}-target-read-only-hint")));
}

fn action_note() -> datazen_ui_api::ActionNote {
    datazen_ui_api::ActionNote {
        test_id: format!("{PREFIX}-action-note"),
        title: None,
        class: datazen_ui_api::SUPPORTED_CLASS.to_owned(),
        text: "action note".to_owned(),
    }
}

#[test]
fn grid_layout_and_hide_until_connected_match_the_react_conditions() {
    let mut p = seeded();
    p.vm.hide_database_until_connected = true;
    p.vm.source.connection_id.clear();
    p.vm.footer_note = Some("footer note".to_owned());
    p.vm.action_note = Some(action_note());
    let mut rt = Runtime::new(p, view, (960.0, 640.0), env());
    rt.frame(0.0);

    assert!(
        !has_key(&rt, &format!("{PREFIX}-source-database")),
        "grid hides the database block until a connection is chosen"
    );
    assert!(
        has_key(&rt, &format!("{PREFIX}-target-database")),
        "a connected target still shows its database block"
    );
    assert!(
        !has_key(&rt, &format!("{PREFIX}-source-database-label")),
        "grid layout hides the database label"
    );
    assert!(!has_key(&rt, &format!("{PREFIX}-swap")), "grid hides swap");
    assert!(
        !has_key(&rt, &format!("{PREFIX}-compare")),
        "grid hides compare"
    );
    assert_eq!(
        element(&rt, &format!("{PREFIX}-footer-note"))
            .text
            .as_deref(),
        Some("footer note"),
        "grid uses footerNote over actionNote"
    );
    assert!(!has_key(&rt, &format!("{PREFIX}-action-note")));

    // Once connected, the source database block appears (still without a label).
    let mut rt = Runtime::new(
        {
            let mut p = seeded();
            p.vm.hide_database_until_connected = true;
            p
        },
        view,
        (960.0, 640.0),
        env(),
    );
    rt.frame(0.0);
    assert!(has_key(&rt, &format!("{PREFIX}-source-database")));
    assert!(!has_key(&rt, &format!("{PREFIX}-source-database-label")));
}

#[test]
fn action_note_is_below_the_grid_without_swap_or_compare() {
    let mut p = seeded();
    p.vm.action_note = Some(action_note());
    let mut rt = Runtime::new(p, view, (960.0, 640.0), env());
    rt.frame(0.0);
    let note = element(&rt, &format!("{PREFIX}-action-note"));
    let grid = element(&rt, &format!("{PREFIX}-grid"));
    assert_eq!(note.text.as_deref(), Some("ACTION NOTE"));
    assert!(note.rect[1] >= grid.rect[1] + grid.rect[3]);
    assert!(!has_key(&rt, &format!("{PREFIX}-swap")));
    assert!(!has_key(&rt, &format!("{PREFIX}-compare")));
}

#[test]
fn component_owned_keys_are_stable_and_never_duplicated() {
    let owned = [
        format!("{PREFIX}"),
        format!("{PREFIX}-source"),
        format!("{PREFIX}-source-label"),
        format!("{PREFIX}-source-connection-field-trigger"),
        format!("{PREFIX}-source-database"),
        format!("{PREFIX}-source-database-field-trigger"),
        format!("{PREFIX}-target"),
        format!("{PREFIX}-target-label"),
        format!("{PREFIX}-target-connection-field-trigger"),
        format!("{PREFIX}-target-database"),
        format!("{PREFIX}-target-database-field-trigger"),
        format!("{PREFIX}-grid"),
    ];

    for dark in [true, false] {
        let mut p = seeded();
        p.dark = dark;
        let mut rt = Runtime::new(p, view, (960.0, 640.0), env());
        rt.frame(0.0);
        for key in &owned {
            assert_eq!(key_count(&rt, key), 1, "owned key appears once: {key}");
        }
        // The runtime suffixes later duplicate keys with #dupN; none of our
        // keys may be renamed that way. kit-internal `value`/`chevron` are out
        // of scope (the same carve-out the other ports use).
        for e in rt.elements() {
            if let Some(k) = e.key.as_deref() {
                assert!(!k.contains("#dup"), "a component key was duplicated: {k}");
            }
        }
    }
}

#[test]
fn no_horizontal_overflow_at_both_sizes_in_both_themes() {
    for (w, h) in [(720.0, 600.0), (960.0, 640.0), (1440.0, 816.0)] {
        for dark in [true, false] {
            let mut p = seeded();
            p.dark = dark;
            p.stack_grid = w < 768.0;
            p.vm.include_empty_connection_option = true;
            p.vm.source.session_error = Some("source refused".to_owned());
            p.vm.target.session_error = Some("target refused".to_owned());
            p.vm.target.read_only_hint = true;
            p.vm.source.schemas = vec!["public".into(), "audit".into()];
            p.vm.target.schemas = vec!["core".into()];
            let mut rt = Runtime::new(p, view, (w, h), env());
            rt.frame(0.0);
            assert_in_window(
                &rt,
                w,
                h,
                &format!("grid {w}x{h} dark={dark} with every block mounted"),
            );

            let mut p = seeded();
            p.dark = dark;
            p.stack_grid = w < 768.0;
            p.vm.footer_note = Some("A short note under the grid".to_owned());
            p.vm.target.read_only_hint = true;
            let mut rt = Runtime::new(p, view, (w, h), env());
            rt.frame(0.0);
            assert_in_window(&rt, w, h, &format!("grid {w}x{h} dark={dark}"));
        }
    }
}
