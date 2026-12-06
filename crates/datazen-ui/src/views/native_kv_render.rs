//! Native Redis workbench layout and cached detail editor.
use super::{control, folders, tools, tree, AppState, EditMode, KvWorkbench, TextField, MAX_KEYS};
use rune::{
    col, row, text,
    tok::{self, type_},
    El,
};

#[path = "native_kv_overview_quick.rs"]
mod overview_quick;

fn ttl(value: i64) -> String {
    match value {
        -2 => "Key expired or missing".into(),
        -1 => "No expiry".into(),
        n if n >= 0 => format!("TTL: {n}s"),
        _ => "TTL unavailable".into(),
    }
}

#[derive(Default)]
struct OverviewSections<'a> {
    server: Vec<&'a str>,
    performance: Vec<&'a str>,
    keyspace: Vec<&'a str>,
    slow: Vec<&'a str>,
}

fn overview_sections(summary: &str) -> Option<OverviewSections<'_>> {
    // The host exposes a bounded, sanitized display summary, not raw INFO or
    // a metrics API. Only structure its known section headings; preserve the
    // original text if that wire presentation ever changes.
    let mut sections = OverviewSections::default();
    let mut seen = 0;
    for line in summary.lines().filter(|line| !line.trim().is_empty()) {
        match line {
            "Server" if seen == 0 => seen = 1,
            "Performance" if seen == 1 => seen = 2,
            "Keyspace" if seen == 2 => seen = 3,
            "Recent slow commands" if seen == 3 => seen = 4,
            line => match seen {
                1 => sections.server.push(line),
                2 => sections.performance.push(line),
                3 => sections.keyspace.push(line),
                4 => sections.slow.push(line),
                _ => return None,
            },
        }
    }
    (seen == 4).then_some(sections)
}

fn overview_card(key: &'static str, title: &'static str, body: El, theme: tok::Theme, dark: bool) -> El {
    let k = crate::ui::kit::kit(dark);
    col().key(key).w_full().min_w(0.0).radius(8.0)
        .border(1.0, k.c.border_base)
        .child(row().w_full().px(12.0).py(8.0).fill(k.c.layer_01)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .child(text(title).font(type_::LABEL).color(theme.text)))
        .child(body.w_full().min_w(0.0).padding(12.0))
}

fn overview_columns(left: El, right: El, wide: bool) -> El {
    if wide {
        row().w_full().min_w(0.0).gap(8.0).items_stretch()
            .child(col().min_w(0.0).grow(1.0).child(left))
            .child(col().min_w(0.0).grow(1.0).child(right))
    } else {
        col().w_full().min_w(0.0).gap(8.0).child(left).child(right)
    }
}

fn overview_lines(lines: &[&str], theme: tok::Theme) -> El {
    let mut body = col().gap(4.0);
    for &line in lines {
        body = body.child(text(line).color(theme.text).wrap());
    }
    body
}

fn overview_metric_lines(lines: &[&str], theme: tok::Theme, dark: bool) -> El {
    let mut body = col().gap(4.0);
    let k = crate::ui::kit::kit(dark);
    for &line in lines {
        if let Some((label, value)) = line.split_once(": ") {
            body = body.child(row().w_full().gap(8.0).flex_wrap()
                .child(text(label).color(k.c.text_muted).wrap())
                .child(rune::el().grow(1.0))
                .child(text(value).color(theme.text).wrap()));
        } else {
            body = body.child(text(line).color(theme.text).wrap());
        }
    }
    body
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum OverviewMemoryUsage {
    Finite(f32),
    Unlimited,
    Unavailable,
}

fn overview_memory_usage(
    memory: datazen_ui_api::native_kv::KvOverviewMemory,
) -> OverviewMemoryUsage {
    match (memory.used_bytes, memory.max_bytes) {
        (_, Some(0)) => OverviewMemoryUsage::Unlimited,
        (Some(used), Some(max)) => {
            OverviewMemoryUsage::Finite((used as f64 / max as f64).min(1.0) as f32)
        }
        _ => OverviewMemoryUsage::Unavailable,
    }
}

fn overview_memory_meter(
    memory: datazen_ui_api::native_kv::KvOverviewMemory, theme: tok::Theme, dark: bool,
) -> El {
    let k = crate::ui::kit::kit(dark);
    let usage = overview_memory_usage(memory);
    let (line, key) = match usage {
        OverviewMemoryUsage::Finite(fraction) => {
            let percent = fraction * 100.0;
            (format!("{percent:.1}% of maxmemory"), "native-kv-overview-memory-finite")
        }
        OverviewMemoryUsage::Unlimited => ("Unlimited · no configured maxmemory".into(),
            "native-kv-overview-memory-unlimited"),
        OverviewMemoryUsage::Unavailable => ("Memory usage ratio unavailable".into(),
            "native-kv-overview-memory-unavailable"),
    };
    let mut meter = col().key("native-kv-overview-memory-meter").w_full().min_w(0.0).gap(4.0);
    if let OverviewMemoryUsage::Finite(fraction) = usage {
        let mut track = row().key("native-kv-overview-memory-track").w_full().h(7.0)
            .label("Redis memory usage").role("progressbar").a11y_value(line.clone())
            .radius(4.0).fill(k.c.layer_02);
        if fraction > 0.0 {
            track = track.child(rune::el().key("native-kv-overview-memory-fill")
                .grow(fraction).min_w(0.0).h_full().radius(4.0).a11y_hidden()
                .fill(if fraction >= 0.9 { k.c.danger.fg } else { k.c.bg_accent }));
        }
        if fraction < 1.0 {
            track = track.child(rune::el().grow(1.0 - fraction).min_w(0.0).a11y_hidden());
        }
        meter = meter.child(track);
    }
    meter.child(text(line).key(key).color(theme.text).wrap())
}

fn overview(app: &AppState, state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    let k = crate::ui::kit::kit(dark);
    let viewport_width = rune::memo::layout_size("native-kv-overview-page")
        .map(|[width, _]| width).filter(|width| width.is_finite() && *width > 0.0);
    let wide = viewport_width.is_some_and(|width| width >= 600.0);
    let report = state.overview_result.as_ref().and_then(|value| value.as_ref().ok());
    let sections = report.and_then(|report| overview_sections(&report.summary));
    let memory_sample = report.map(|report| report.memory).unwrap_or_default();
    let name = app.visible_connections().into_iter()
        .find(|profile| profile.id == state.connection_id)
        .map(|profile| profile.name);
    let mut badges = row().min_w(0.0).gap(6.0).flex_wrap();
    if let Some(sections) = &sections {
        let version = sections.server.iter().copied().find(|line| line.starts_with("Redis version: "));
        let mode = sections.server.iter().copied().find(|line| line.starts_with("Mode: "));
        let memory = sections.performance.iter().copied().find(|line| line.starts_with("Used memory: "));
        for (key, value) in [
            ("native-kv-overview-summary", Some(version.unwrap_or("Redis Overview"))),
            ("native-kv-overview-mode", mode),
            ("native-kv-overview-used-memory", memory),
        ] {
            if let Some(value) = value {
                badges = badges.child(row().key(format!("{key}-badge"))
                    .min_w(0.0).px(8.0).py(3.0).radius(12.0)
                    .border(1.0, k.c.border_base)
                    .child(text(value).key(key).color(theme.text).wrap()));
            }
        }
    }
    // Keep real navigation in the first row. Badges, not actions, may move
    // below it when this viewport cannot fit both.
    let inline_badges = viewport_width.is_some_and(|width| width >= 800.0);
    let title = text(name.unwrap_or_else(|| "Redis Overview".into()))
        .key("native-kv-overview-title").font(type_::TITLE).color(theme.text)
        .grow(1.0).min_w(0.0).truncate();
    let controls = row().key("native-kv-overview-actions").gap(6.0).center_y()
        .child(control("native-kv-overview-refresh", "Refresh overview", theme)
            .on_press(AppState::kv_refresh_overview))
        .child(control("native-kv-disconnect", "Disconnect", theme)
            .on_press(|s: &mut AppState| {
                if s.kv_can_leave() {
                    s.disconnect();
                    s.active = crate::types::Section::Connections;
                }
            }));
    let mut heading = row().key("native-kv-overview-heading").w_full().min_w(0.0)
        .gap(8.0).center_y().child(title);
    let subordinate_badges = if inline_badges {
        heading = heading.child(badges);
        None
    } else if sections.is_some() {
        Some(badges)
    } else {
        None
    };
    let banner = col().key("native-kv-overview-banner").w_full().min_w(0.0)
        .gap(6.0).px(16.0).py(8.0).fill(k.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(heading.child(controls)).children(subordinate_badges);

    let mut contents = col().w_full().min_w(0.0).padding(12.0).gap(8.0);
    // A scroll child may otherwise negotiate its width from the intrinsic
    // size of every DB button. Pin to the measured Overview lane, not the
    // window; resizing Navigator naturally changes this available width.
    if let Some(width) = viewport_width {
        contents = contents.w(width);
    }
    if state.cluster {
        contents = contents.child(
            text("Cluster browsing covers one shard. Exact names search all shards.")
                .key("native-kv-cluster-scope").color(theme.text).wrap());
    }
    if let Some(error) = &state.scan_error {
        contents = contents.child(text(format!("Key scan failed: {error}"))
            .key("native-kv-overview-db-error").color(theme.text).wrap());
    }
    if state.overview_result.as_ref().is_some_and(Result::is_err) || state.scan_error.is_some() {
        contents = contents.child(row().child(control("native-kv-overview-retry", "Retry", theme)
            .on_press_tx(|s: &mut AppState, tx: &mut rune::Tx| {
                s.kv_refresh_overview();
                tx.focus("native-kv-overview-refresh", tx.by_keys());
            })));
    }

    let mut workbench = col().gap(8.0).children(overview_quick::view(state, theme));
    workbench = workbench.child(super::overview_recent::mounted_view(state, theme, dark));
    if !state.databases.is_empty() {
        let mut databases = row().w_full().min_w(0.0).gap(6.0).flex_wrap();
        for &db in &state.databases {
            databases = databases.child(control(
                &format!("native-kv-overview-db-{db}"), &format!("DB {db}"), theme,
            ).on_press_tx(move |s: &mut AppState, tx: &mut rune::Tx| {
                s.kv_choose_db(db);
                if s.native_kv.as_ref().is_some_and(|vm| !vm.overview_visible) {
                    tx.focus("native-kv-pattern", tx.by_keys());
                }
            }));
        }
        workbench = workbench.child(text("Browse databases").color(k.c.text_muted)).child(databases);
    }

    if let Some(sections) = sections {
        let (memory, activity): (Vec<_>, Vec<_>) = sections.performance.iter().copied()
            .partition(|line| ["Used memory:", "Max memory:", "Fragmentation ratio:"]
                .iter().any(|prefix| line.starts_with(*prefix)));
        let mut server_facts = sections.server;
        server_facts.extend(activity);
        let server = overview_metric_lines(&server_facts, theme, dark);
        let server_body = overview_columns(server,
            col().gap(5.0).child(text("Memory").font(type_::LABEL).color(theme.text))
                .child(overview_memory_meter(memory_sample, theme, dark))
                .child(overview_metric_lines(&memory, theme, dark)), wide);
        contents = contents.child(overview_card(
            "native-kv-overview-server-card", "Server", server_body, theme, dark,
        ));
        let mut perf = col().gap(8.0);
        if !sections.slow.is_empty() {
            perf = perf.child(text("Recent slow commands").font(type_::LABEL).color(theme.text))
                .child(overview_lines(&sections.slow, theme));
        }
        perf = perf.child(super::overview_big_keys::view(state, theme, dark));
        if !sections.keyspace.is_empty() {
            workbench = workbench.child(text("Keyspace").font(type_::LABEL).color(theme.text))
                .child(overview_lines(&sections.keyspace, theme));
        }
        let perf = overview_card("native-kv-overview-performance-card", "Performance", perf, theme, dark);
        let workbench = overview_card("native-kv-overview-workbench-card", "Workbench", workbench, theme, dark);
        contents = contents.child(overview_columns(perf, workbench, wide));
    } else {
        let summary = match &state.overview_result {
            None => text("Loading overview…").key("native-kv-overview-loading"),
            Some(Ok(report)) => text(report.summary.as_str()).key("native-kv-overview-summary"),
            Some(Err(error)) => text(error.as_str()).key("native-kv-overview-error"),
        };
        contents = contents.child(overview_card(
            "native-kv-overview-state-card", "Server", col().child(summary.color(theme.text).wrap()), theme, dark,
        ));
        if !state.databases.is_empty() {
            contents = contents.child(overview_card(
                "native-kv-overview-workbench-card", "Workbench", workbench, theme, dark,
            ));
        }
    }

    col().key("native-kv-overview-page").w_full().h_full().min_h(0.0).color(theme.text)
        .child(banner)
        .child(col().key("native-kv-overview-scroll").w_full().min_h(0.0).grow(1.0)
            .scroll(rune::ScrollSpec { stick_bottom: false }).child(contents))
}

#[cfg(test)]
mod overview_layout_tests {
    use super::{overview_memory_usage, overview_sections, OverviewMemoryUsage};
    use datazen_ui_api::native_kv::KvOverviewMemory;

    #[test]
    fn memory_ratio_distinguishes_finite_unlimited_and_unknown() {
        let sample = |used_bytes, max_bytes| overview_memory_usage(KvOverviewMemory { used_bytes, max_bytes });
        assert_eq!(sample(Some(40), Some(80)), OverviewMemoryUsage::Finite(0.5));
        assert_eq!(sample(Some(120), Some(80)), OverviewMemoryUsage::Finite(1.0));
        assert_eq!(sample(Some(0), Some(80)), OverviewMemoryUsage::Finite(0.0));
        assert_eq!(sample(None, Some(0)), OverviewMemoryUsage::Unlimited);
        assert_eq!(sample(Some(80), None), OverviewMemoryUsage::Unavailable);
        assert_eq!(sample(None, Some(80)), OverviewMemoryUsage::Unavailable);
    }

    #[test]
    fn organizes_an_existing_summary_without_inventing_optional_data() {
        let overview = overview_sections("Server\nRedis version: 8.0\n\nPerformance\nUsed memory: 1M\n\nKeyspace\nNo populated databases reported.\n\nRecent slow commands\nUnavailable with this connection's permissions.\n").unwrap();
        assert_eq!(overview.server, ["Redis version: 8.0"]);
        assert_eq!(overview.performance, ["Used memory: 1M"]);
        assert_eq!(overview.keyspace, ["No populated databases reported."]);
        assert_eq!(overview.slow, ["Unavailable with this connection's permissions."]);
        assert!(overview_sections("unexpected summary shape").is_none());
    }
}

pub(super) fn redis_workbench(app: &AppState, state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    if state.overview_visible {
        return overview(app, state, theme, dark);
    }
    let console = state.tools.open && state.tools.section == tools::Section::Console;
    let keys = match &state.server_folders {
        Some(folder) => folders::view(folder, theme),
        None => tree::key_list(state, theme),
    };
    let (search_connection, search_session) = state.tab_owner();
    let search_connection = search_connection.to_owned();
    let search_pane = state.database_tabs()
        .find(|(_, _, selected)| *selected)
        .map(|(_, id, _)| id.to_owned());
    // The existing view generation retires on pane swap, Overview and workspace hide.
    let search_view_epoch = state.tool_view_epoch;
    let tree_toggle = control("native-kv-tree-toggle",
        if state.tree_mode { "Flat list" } else { "Key tree" }, theme)
        .on_press(|s: &mut AppState| {
            if let Some(vm) = &mut s.native_kv {
                vm.tree_mode = !vm.tree_mode;
            }
        });
    let filter_controls = row().key("native-kv-filter-row").center_y().gap(4.0)
                .child(
                    control("native-kv-type-filter",
                        &format!("Type: {}", state.key_type.token().unwrap_or("all")), theme)
                        .focus_selected(state.key_type.token().is_some())
                        .on_press(|s: &mut AppState| s.kv_adjust_scan(true)),
                )
                .child(
                    control("native-kv-persistent-filter",
                        if state.persistent { "No expiry only" } else { "Any TTL" }, theme)
                        .focus_selected(state.persistent)
                        .on_press(|s: &mut AppState| s.kv_adjust_scan(false)),
                );
    let mut actions = row().key("native-kv-existing-actions").w_full().min_w(0.0)
        .center_y().gap(4.0).flex_wrap()
        .child(control("native-kv-exact", "Open exact key", theme).on_press(AppState::kv_lookup_exact_key))
        .child(control("native-kv-server-folders",
            if state.server_folders.is_some() { "Back to scanned list" }
            else { "Browse server folders" }, theme).on_press(AppState::kv_toggle_server_folders));
    if state.server_folders.is_none()
        && state.scan_error.is_none()
        && (state.started || !state.keys.is_empty())
    {
        actions = actions.child(text(format!("{} keys loaded", state.keys.len()))
            .key("native-kv-loaded").font(type_::LABEL).color(theme.text));
    }
    let mut left = col().key("native-kv-list").h_full().gap(4.0)
        .child(actions.children(super::typed_create::launcher(state, theme)))
        .child(
            row().key("native-kv-search-row").w_full().min_w(0.0).center_y().gap(4.0).flex_wrap()
                .child(row().min_w(112.0).grow(1.0).center_y().gap(4.0)
                .child(
                    TextField::new("native-kv-pattern", &state.filter)
                        .height(28.0).width(72.0)
                        .placeholder("Search keys")
                        .on_edit(|s: &mut AppState| {
                            s.native_kv
                                .as_mut()
                                .map(|vm| &mut vm.filter)
                                .unwrap_or(&mut s.native_kv_unused_input)
                        })
                        .on_key(move |s: &mut AppState, event, tx| {
                            if event.mods != rune::Mods::default()
                                || !matches!(event.key, rune::Key::Enter | rune::Key::Escape)
                                || s.active != crate::types::Section::Workspace
                                || s.desktop_connection.as_deref() != Some(search_connection.as_str())
                                || !s.native_kv.as_ref().is_some_and(|vm| {
                                    vm.tab_owner() == (search_connection.as_str(), search_session)
                                        && vm.tool_view_epoch == search_view_epoch
                                        && search_pane.as_deref().is_some_and(|pane| {
                                            vm.database_tabs()
                                                .any(|(_, id, selected)| selected && id == pane)
                                        })
                                        && vm.server_folders.is_none()
                                        && !vm.filter.is_composing()
                                })
                            {
                                return false;
                            }
                            if tx.key_repeat() {
                                return true;
                            }
                            if event.key == rune::Key::Escape {
                                // Clear both the draft and the applied pattern via the
                                // ordinary Filter action; leave type and TTL intact.
                                if s.connect_loading.is_some() || !s.kv_can_leave() {
                                    return true;
                                }
                                if let Some(vm) = &mut s.native_kv {
                                    vm.filter.clear();
                                }
                            }
                            s.kv_apply_pattern();
                            true
                        })
                        .build(dark).grow(1.0).min_w(64.0),
                )
                .child(
                    control("native-kv-pattern-apply", "Filter", theme)
                        .on_press(AppState::kv_apply_pattern),
                ))
                .child(filter_controls),
        );
    if state.cluster {
        left = left.child(
            text("Cluster browsing covers one shard. Exact names search all shards.")
                .key("native-kv-cluster-scope")
                .font(type_::LABEL)
                .wrap(),
        );
    }
    if state.server_folders.is_none() && state.scan_request.is_some() {
        left = left.child(text("Loading keys…").key("native-kv-scan-loading"));
    } else if state.server_folders.is_none() && state.keys.len() == MAX_KEYS {
        left = left.child(text("Key list limit reached.").key("native-kv-limit"));
    } else if state.server_folders.is_none() && (!state.started || state.cursor != 0) {
        let label = if state.scan_error.is_some() {
            "Retry key scan"
        } else {
            "Load more keys"
        };
        left = left.child(control("native-kv-more", label, theme).on_press(AppState::kv_next_page));
    } else if state.server_folders.is_none() && state.scan_error.is_none() && state.keys.is_empty() {
        let filtered = state.pattern != "*" || state.key_type.token().is_some() || state.persistent;
        let label = if filtered {
            "No matching keys."
        } else {
            "No keys found in this scan."
        };
        left = left.child(text(label).key("native-kv-empty"));
    }
    if let Some(error) = &state.scan_error {
        left = left.child(text(error.clone()).key("native-kv-scan-error").w_full().wrap());
    }
    left = left.children(super::loaded_marks::view(state, theme, dark))
        .children(super::typed_create::status(state, theme));
    left = left.child(
        col()
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .child(keys),
    );

    let left = super::string_search::left_view(state, theme, dark, console, left, tree_toggle);

    let detail = || right_detail(state, theme, dark);

    let nav = right_section_tabs(state, theme, dark);
    let root = col()
        .key("native-redis-workbench")
        .w_full()
        .h_full()
        .color(theme.text);
    // Keep the shared right column header outside each body scroll. The
    // Console reuses its existing bottom-pinned input and output viewport.
    let right = col()
        .key(if console { "native-kv-console-pane" } else { "native-kv-right-pane" })
        .min_w(0.0)
        .min_h(0.0)
        .grow(1.0)
        .child(nav)
        .children(state.db_picker_open.then(|| database_actions(state, theme, dark)))
        .child(if state.slowlog_visible {
            super::slowlog::view(&state.pane.slowlog, theme, dark, AppState::kv_refresh_slowlog)
        } else if state.tools.open { tools::view(state, theme, dark) } else { detail() });
    root.child(super::split::view(app, state, left, right, theme))
}

const DB_ACTIONS: &str = "native-kv-db-picker";

fn close_database_actions(s: &mut AppState, tx: &mut rune::Tx) {
    if let Some(vm) = s.native_kv.as_mut() {
        vm.db_picker_open = false;
        tx.focus(DB_ACTIONS, tx.by_keys());
    }
}

fn database_action(
    key: &str,
    label: &str,
    theme: tok::Theme,
    action: impl Fn(&mut AppState, &mut rune::Tx) + Copy + 'static,
) -> El {
    control(key, label, theme)
        .on_press_tx(action)
        .on_key({
            let key = key.to_owned();
            move |s: &mut AppState, event, tx| {
                if tx.focused() != Some(key.as_str()) || event.mods != rune::Mods::default() {
                    return false;
                }
                match event.key {
                    rune::Key::Enter => {
                        if !tx.key_repeat() { action(s, tx); }
                    }
                    rune::Key::Escape => {
                        if !tx.key_repeat() { close_database_actions(s, tx); }
                    }
                    _ => return false,
                }
                true
            }
        })
}

fn database_actions(state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    let kit = crate::ui::kit::kit(dark);
    let toolbar = row().w_full().gap(4.0).flex_wrap()
        .child(database_action("native-kv-db-prev", "Previous DB", theme, |s, tx| {
            s.kv_switch_db(-1);
            close_database_actions(s, tx);
        }))
        .child(database_action("native-kv-db-next", "Next DB", theme, |s, tx| {
            s.kv_switch_db(1);
            close_database_actions(s, tx);
        }))
        .child(database_action("native-kv-tool-toggle", if state.tools.open {
            "Key details"
        } else {
            "Redis tools"
        }, theme, |s, tx| {
            s.kv_toggle_tools();
            close_database_actions(s, tx);
        }))
        .child(database_action("native-kv-tab-monitor", "Monitor", theme, |s, tx| {
            if s.kv_show_tools(Some(tools::Section::Monitor)) {
                close_database_actions(s, tx);
            }
        }).focus_selected(state.tools.open && state.tools.section == tools::Section::Monitor))
        .child(database_action("native-kv-quick-overview", "Open overview", theme, |s, tx| {
            if s.kv_open_overview() {
                tx.focus("native-kv-overview-refresh", tx.by_keys());
            }
        }))
        .child(database_action("native-kv-disconnect", "Disconnect", theme, |s, _| {
            if s.kv_can_leave() {
                s.disconnect();
                s.active = crate::types::Section::Connections;
            }
        }));
    let mut picker = row().w_full().gap(4.0).flex_wrap().key("native-kv-db-options");
    for &db in &state.databases {
        let label = if state.db_index == Some(db) {
            format!("DB {db} (current)")
        } else {
            format!("DB {db}")
        };
        picker = picker.child(database_action(
            &format!("native-kv-choose-db-{db}"), &label, theme, move |s, tx| {
                s.kv_choose_db(db);
                close_database_actions(s, tx);
            },
        ));
    }
    col().key("native-kv-db-actions").w_full().min_w(0.0).gap(6.0).padding(8.0)
        .max_h(160.0).scroll(rune::ScrollSpec { stick_bottom: false })
        .fill(kit.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
        .child(toolbar)
        .child(text(if state.writable { "Choose DB" } else { "Choose DB · Read only" }).font(type_::LABEL))
        .child(picker)
}

fn right_section_tabs(state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    let kit = crate::ui::kit::kit(dark);
    let mut tabs = row().h_full().min_w(0.0).grow(1.0).key("native-kv-right-tab-list").role("tablist").focus_group();
    for (key, label, name, section) in [
        ("native-kv-tab-details", "Items", "Key details", Some(None)),
        ("native-kv-tab-console", "Console", "Console", Some(Some(tools::Section::Console))),
        ("native-kv-tab-pubsub", "Pub/Sub", "Pub/Sub", Some(Some(tools::Section::PubSub))),
        ("native-kv-tab-slowlog", "Slow log", "Slow log", None),
    ] {
        let selected = match section {
            None => state.slowlog_visible,
            Some(None) => !state.tools.open && !state.slowlog_visible,
            Some(Some(section)) => state.tools.open && state.tools.section == section,
        };
        let choose = move |s: &mut AppState, _: &mut rune::Tx| {
            if let Some(section) = section {
                s.kv_show_tools(section);
            } else {
                s.kv_show_slowlog();
            }
        };
        let tab = row().key(key).role("tab").label(name).help(name).focusable(true).focus_selected(selected)
            .h(40.0).min_w(0.0).grow(1.0).px(2.0).center().hover(kit.c.surface_raised)
            .focus_ring(2.0, 0.0, kit.c.border_focus)
            .child(text(label).font(type_::LABEL).min_w(0.0).truncate()
                .color(if selected { theme.text } else { theme.text_secondary }))
            .children(selected.then(|| {
                row().pin(Some(0.0), None, Some(0.0), Some(0.0)).h(2.0)
                    .fill(kit.c.bg_accent).a11y_hidden()
            }))
            .on_press_tx(choose);
        tabs = tabs.child(crate::ui::dialog::focused_enter(tab, key.to_owned(), choose));
    }
    let context = format!("DB {}{}", state.db_index.unwrap_or(0),
        if state.writable { "" } else { " · Read only" });
    let disclosure_label = format!("DB {}{} {}", state.db_index.unwrap_or(0),
        if state.writable { "" } else { " · RO" },
        if state.db_picker_open { "▴" } else { "▾" });
    let disclosure = database_action(DB_ACTIONS, &disclosure_label, theme, |s, tx| {
        if let Some(vm) = s.native_kv.as_mut() {
            if vm.db_picker_open {
                close_database_actions(s, tx);
            } else {
                vm.db_picker_open = true;
                tx.focus("native-kv-db-prev", tx.by_keys());
            }
        }
    })
    .focus_selected(state.db_picker_open)
    .label(format!("{context}, {} database actions",
        if state.db_picker_open { "hide" } else { "show" }))
    .help(format!("{context} · Database actions"));
    row().key("native-kv-section-tabs").w_full().min_w(0.0).h(40.0).shrink()
        .center_y().gap(4.0)
        .fill(kit.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
        .child(tabs)
        .child(disclosure)
}

fn right_detail(state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    let kit = crate::ui::kit::kit(dark);
    let mut header = col().key("native-kv-detail-toolbar").w_full().min_w(0.0).gap(4.0)
        .px(12.0).py(8.0).fill(kit.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base);
    if let Some(key) = &state.selected {
        let title = text(key.clone()).key("native-kv-selected").font(type_::TITLE)
            .color(kit.c.text_base).min_w(0.0).grow(1.0).truncate().help(key.clone());
        let mut selection = row().key("native-kv-selected-actions").w_full().min_w(0.0)
            .center_y().gap(6.0).child(title);
        if state.lease_confirmed && state.detail_request.is_none() && state.edit_request.is_none()
            && state.draft.is_none() {
            let (connection, generation) = state.tab_owner();
            let connection = connection.to_owned();
            let db = state.pane.db_index;
            let view_epoch = state.tool_view_epoch;
            let key = key.clone();
            selection = selection.child(control("native-kv-detail-refresh", "Refresh value", theme)
                .on_press(move |s: &mut AppState| {
                    if s.active == crate::types::Section::Workspace
                        && s.desktop_connection.as_deref() == Some(connection.as_str())
                        && s.native_kv.as_ref().is_some_and(|vm| {
                            vm.lease_confirmed && vm.tab_owner() == (connection.as_str(), generation)
                                && vm.pane.db_index == db && vm.tool_view_epoch == view_epoch
                                && vm.selected.as_deref() == Some(key.as_str())
                                && vm.detail_request.is_none() && vm.edit_request.is_none()
                                && vm.draft.is_none()
                        })
                    {
                        s.kv_select(key.clone());
                    }
                }));
        }
        header = header.child(selection);
    } else {
        header = header.child(text("Key details").font(type_::LABEL).color(kit.c.text_base));
    }
    let mut body = col().key("native-kv-detail-content").w_full().gap(8.0).padding(12.0);
    // ScrollXY deliberately gives its child unrestricted intrinsic width.
    // String mode wraps within the actual pane; other typed detail grids
    // retain their existing horizontal scrolling.
    if state.detail.as_ref().is_some_and(|value| value.key_type.eq_ignore_ascii_case("string")) {
        let viewport = rune::memo::layout_size("native-kv-detail-scroll")
            .map(|[width, _]| width).filter(|width| width.is_finite() && *width > 0.0);
        if let Some(width) = viewport {
            body = body.w(width).min_w(0.0);
        }
    }
    if state.detail_request.is_some() {
        body = body.child(text("Loading value…").key("native-kv-detail-loading").color(kit.c.text_muted));
    } else if let Some(error) = &state.detail_error {
        body = body.child(text(error.clone()).key("native-kv-detail-error").w_full().color(kit.c.text_base).wrap());
    } else if let Some(value) = &state.detail {
        header = header.child(row().w_full().gap(8.0).center_y().flex_wrap()
            .child(text(value.key_type.clone()).key("native-kv-type").color(kit.c.text_muted))
            .child(text(ttl(value.ttl)).key("native-kv-ttl").color(kit.c.text_muted)));
        body = if value.key_type.eq_ignore_ascii_case("string") {
            body.child(super::hex::view(state, value, theme, dark))
        } else if let Some(preview) = &value.collection_preview {
            if matches!(preview, datazen_ui_api::native_kv::KvCollectionPreview::List(_)) {
                body.child(super::list_page::view(state, preview, value.list_has_next, theme, dark))
            } else if matches!(preview, datazen_ui_api::native_kv::KvCollectionPreview::Stream(_)) {
                body.child(super::stream_groups::view(state, preview, theme, dark))
            } else if matches!(preview, datazen_ui_api::native_kv::KvCollectionPreview::Hash { .. }) {
                body.child(super::hash_scan::view(state, preview, theme, dark))
            } else {
                body.child(super::set_scan::view(state, preview, theme, dark))
            }
        } else {
            body.child(text(value.preview.clone()).key("native-kv-value").color(theme.text))
        };
    } else {
        body = body.child(text("Select a key to preview its value.").w_full().color(kit.c.text_muted).wrap());
    }
    if let Some(message) = &state.edit_notice {
        body = body.child(text(message.clone()).key("native-kv-edit-notice").w_full().wrap());
    }
    if state.writable && !state.pane.list_pager.browse_only() && !state.pane.member_scan.browsing && !state.pane.hash_scan.browsing {
        body = body.child(edit_panel(state, theme, dark));
    }
    col().key("native-kv-detail").w_full().min_w(0.0).min_h(0.0).grow(1.0)
        .child(header)
        .child(col().key("native-kv-detail-scroll").w_full().min_w(0.0).min_h(0.0).grow(1.0)
            .scroll_xy().child(body))
}

fn edit_panel(state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    if let Some(draft) = &state.draft {
        let mut panel = col().key("native-kv-editor").w_full().gap(5.0);
        if state.edit_request.is_some() {
            return panel.child(text("Saving to Redis…").key("native-kv-edit-loading"));
        }
        let label = match &draft.mode {
            EditMode::String => "String value".to_owned(),
            EditMode::Hash(field) => format!("Hash field: {field}"),
            EditMode::Ttl(_) => "TTL in seconds (-1 removes expiry)".to_owned(),
            EditMode::Collection(_, label) => label.clone(),
        };
        panel = panel.child(text(label).key("native-kv-edit-label")).child(
            TextField::new("native-kv-edit-input", &draft.value)
                .height(28.0)
                .width(320.0)
                .on_edit(|s: &mut AppState| s.native_kv_edit_input())
                .build(dark),
        );
        return panel.child(
            row()
                .gap(6.0)
                .child(control("native-kv-save", "Save", theme).on_press(AppState::kv_save))
                .child(
                    control("native-kv-discard", "Discard draft", theme)
                        .on_press(AppState::kv_discard),
                ),
        );
    }
    let Some(value) = &state.detail else {
        return col();
    };
    if value.ttl == -2 {
        return col();
    }
    // The detail body scrolls horizontally; flex-wrap needs the viewport
    // width rather than the scroll content's unbounded intrinsic width.
    let width = rune::memo::layout_with("native-kv-detail", |rect| rect[2].floor())
        .filter(|width| *width > 0.0)
        .map_or(240.0, |width| (width - 24.0).max(1.0));
    let mut buttons = row().key("native-kv-edit-actions")
        .w(width).max_w(width).min_w(0.0).gap(6.0).flex_wrap();
    let key_type = value.key_type.clone();
    let ttl = value.ttl.to_string();
    buttons = buttons.child(control("native-kv-edit-ttl", "Change TTL", theme).on_press(
        move |s: &mut AppState| {
            s.kv_begin_edit(EditMode::Ttl(key_type.clone()), ttl.clone());
        },
    ));
    if let Some(original) = &value.string_edit {
        let original = original.clone();
        buttons = buttons.child(
            control("native-kv-edit-string", "Edit String", theme).on_press(
                move |s: &mut AppState| {
                    s.kv_begin_edit(EditMode::String, original.clone());
                },
            ),
        );
    }
    for (index, (field, original)) in value.hash_fields.iter().cloned().enumerate() {
        buttons = buttons.child(
            control(
                &format!("native-kv-edit-hash-{index}"),
                &format!("Edit {field}"),
                theme,
            )
            .on_press(move |s: &mut AppState| {
                s.kv_begin_edit(EditMode::Hash(field.clone()), original.clone());
            }),
        );
    }
    for (index, (label, target, original)) in value.collection_edits.iter().cloned().enumerate() {
        buttons = buttons.child(
            control(&format!("native-kv-edit-collection-{index}"), &label, theme).on_press(
                move |s: &mut AppState| {
                    s.kv_begin_edit(
                        EditMode::Collection(target.clone(), label.clone()),
                        original.clone(),
                    )
                },
            ),
        );
    }
    buttons
}
