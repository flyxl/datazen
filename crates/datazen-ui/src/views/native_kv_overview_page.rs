//! Redis connection overview layout, extracted from the workbench renderer.
use super::{control, AppState, KvWorkbench};
use rune::{
    col, row, text,
    tok::{self, type_},
    El, TextStyle,
};

#[derive(Default)]
struct OverviewSections<'a> {
    server: Vec<&'a str>,
    performance: Vec<&'a str>,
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
                3 => {}
                4 => sections.slow.push(line),
                _ => return None,
            },
        }
    }
    (seen == 4).then_some(sections)
}

fn overview_card(
    key: &'static str,
    title: &'static str,
    source: Option<&'static str>,
    body: El,
    body_padding: f32,
    theme: tok::Theme,
    dark: bool,
) -> El {
    let k = crate::ui::kit::kit(dark);
    let mut header = row()
        .w_full()
        .h(32.0)
        .px(12.0)
        .fill(k.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(
            text(title.to_uppercase())
                .font(TextStyle::new(12.0, 600.0).lh(16.0))
                .color(theme.text_secondary)
                .truncate(),
        );
    if let Some(source) = source {
        header = header.child(
            text(source)
                .font(TextStyle::new(10.0, 400.0).lh(14.0).mono())
                .color(k.c.text_muted)
                .px(6.0)
                .py(2.0)
                .radius(3.0)
                .fill(k.c.surface_raised)
                .truncate(),
        );
    }
    header = header.child(rune::el().grow(1.0));
    col()
        .key(key)
        .w_full()
        .min_w(0.0)
        .radius(8.0)
        .border(1.0, k.c.border_base)
        .child(header)
        .child(
            body.w_full()
                .min_w(0.0)
                .padding(body_padding)
                // Rune draws the card border outside its child origin; the
                // React card body starts one pixel inside the border.
                .pl(body_padding + 1.0),
        )
}

fn overview_columns(left: El, right: El, wide: bool) -> El {
    if wide {
        row()
            .w_full()
            .min_w(0.0)
            .gap(8.0)
            .items_stretch()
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
    let mut body = col().gap(12.0);
    let k = crate::ui::kit::kit(dark);
    let value_style = TextStyle::new(12.0, 400.0).lh(16.0).mono();
    for &line in lines {
        if let Some((label, value)) = line.split_once(": ") {
            body = body.child(
                row()
                    .w_full()
                    .min_w(0.0)
                    .gap(8.0)
                    .flex_wrap()
                    .child(text(label).min_w(0.0).color(k.c.text_muted).wrap())
                    .child(rune::el().grow(1.0))
                    .child(
                        text(value)
                            .font(value_style)
                            .min_w(0.0)
                            .color(theme.text)
                            .wrap(),
                    ),
            );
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

fn overview_used_percent(memory: datazen_ui_api::native_kv::KvOverviewMemory) -> Option<f64> {
    match (memory.used_bytes, memory.max_bytes) {
        (Some(used), Some(max)) if max > 0 => {
            Some(((used as f64 / max as f64) * 100.0).clamp(0.0, 100.0))
        }
        _ => None,
    }
}

fn overview_memory_meter(memory: datazen_ui_api::native_kv::KvOverviewMemory, dark: bool) -> El {
    let k = crate::ui::kit::kit(dark);
    let usage = overview_memory_usage(memory);
    let value = match usage {
        OverviewMemoryUsage::Finite(fraction) => format!("{:.1}%", fraction * 100.0),
        OverviewMemoryUsage::Unlimited => "unlimited".into(),
        OverviewMemoryUsage::Unavailable => "unavailable".into(),
    };
    let mut meter = col()
        .key("native-kv-overview-memory-meter")
        .w_full()
        .min_w(0.0)
        .gap(4.0);
    let bar_fraction = match usage {
        OverviewMemoryUsage::Finite(fraction) => Some(fraction),
        OverviewMemoryUsage::Unlimited => Some(1.0),
        OverviewMemoryUsage::Unavailable => None,
    };
    if let Some(fraction) = bar_fraction {
        let mut track = row()
            .key("native-kv-overview-memory-track")
            .w_full()
            .h(7.0)
            .label("Redis memory usage")
            .role("progressbar")
            .a11y_value(value)
            .radius(4.0)
            .fill(k.c.layer_02);
        if fraction > 0.0 {
            track = track.child(
                rune::el()
                    .key("native-kv-overview-memory-fill")
                    .grow(fraction)
                    .min_w(0.0)
                    .h_full()
                    .radius(4.0)
                    .a11y_hidden()
                    .fill(
                        if matches!(usage, OverviewMemoryUsage::Finite(value) if value >= 0.9) {
                            k.c.danger.fg
                        } else {
                            k.c.bg_accent
                        },
                    ),
            );
        }
        if fraction < 1.0 {
            track = track.child(rune::el().grow(1.0 - fraction).min_w(0.0).a11y_hidden());
        }
        meter = meter.child(track);
    }
    if matches!(usage, OverviewMemoryUsage::Unavailable) {
        meter = meter.child(
            text("Memory usage unavailable")
                .key("native-kv-overview-memory-unavailable")
                .color(k.c.text_muted)
                .wrap(),
        );
    }
    meter
}

fn overview_used_percent_line(
    memory: datazen_ui_api::native_kv::KvOverviewMemory,
    theme: tok::Theme,
    dark: bool,
) -> El {
    let k = crate::ui::kit::kit(dark);
    let value = overview_used_percent(memory)
        .map(|percent| format!("{percent:.1}%"))
        .unwrap_or_else(|| "—".into());
    row()
        .w_full()
        .gap(8.0)
        .child(text("Used of max").color(k.c.text_muted).wrap())
        .child(rune::el().grow(1.0))
        .child(
            text(value)
                .font(TextStyle::new(12.0, 400.0).lh(16.0).mono())
                .color(theme.text)
                .wrap(),
        )
}

fn overview_banner_badge(
    key: &'static str,
    label: &'static str,
    value: &str,
    theme: tok::Theme,
    dark: bool,
) -> El {
    let k = crate::ui::kit::kit(dark);
    row()
        .key(format!("{key}-badge"))
        .min_w(0.0)
        .gap(4.0)
        .px(8.0)
        .py(3.0)
        .radius(12.0)
        .border(1.0, k.c.border_base)
        .child(text(label).color(k.c.text_muted))
        .child(
            text(value)
                .key(key)
                .font(TextStyle::new(11.0, 600.0).lh(14.0).mono())
                .color(theme.text),
        )
}

pub(super) fn view(app: &AppState, state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    let k = crate::ui::kit::kit(dark);
    let window_width = rune::memo::layout_size("datazen-root")
        .map(|[width, _]| width)
        .filter(|width| width.is_finite() && *width > 0.0);
    let wide = window_width.is_some_and(|width| width >= 640.0);
    let viewport_width = rune::memo::layout_size("native-kv-overview-page")
        .map(|[width, _]| width)
        .filter(|width| width.is_finite() && *width > 0.0);
    let report = state
        .overview_result
        .as_ref()
        .and_then(|value| value.as_ref().ok());
    let sections = report.and_then(|report| overview_sections(&report.summary));
    let memory_sample = report.map(|report| report.memory).unwrap_or_default();
    let name = app
        .visible_connections()
        .into_iter()
        .find(|profile| profile.id == state.connection_id)
        .map(|profile| profile.name);
    let mut badges = row().min_w(0.0).gap(6.0);
    if let Some(sections) = &sections {
        let version = sections
            .server
            .iter()
            .copied()
            .find_map(|line| line.strip_prefix("Redis version: "));
        let mode = sections
            .server
            .iter()
            .copied()
            .find_map(|line| line.strip_prefix("Mode: "));
        let memory = sections
            .performance
            .iter()
            .copied()
            .find_map(|line| line.strip_prefix("used_memory: "));
        for (key, label, value) in [
            ("native-kv-overview-summary", "version", version),
            ("native-kv-overview-mode", "mode", mode),
            ("native-kv-overview-used-memory", "used", memory),
        ] {
            if let Some(value) = value {
                badges = badges.child(overview_banner_badge(key, label, value, theme, dark));
            }
        }
    }
    let title = text(name.unwrap_or_else(|| "Redis Overview".into()))
        .key("native-kv-overview-title")
        .font(type_::TITLE)
        .color(theme.text)
        .grow(1.0)
        .min_w(0.0)
        .truncate();
    let controls = row()
        .key("native-kv-overview-actions")
        .gap(6.0)
        .center_y()
        .child(
            control("native-kv-overview-refresh", "Refresh", theme)
                .on_press(AppState::kv_refresh_overview),
        );
    let mut heading = row()
        .key("native-kv-overview-heading")
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .child(crate::components::db_type_badge::driver_badge(
            "redis",
            "native-kv-overview-icon",
            32.0,
            dark,
        ))
        .child(title);
    heading = heading.child(badges);
    let banner = col()
        .key("native-kv-overview-banner")
        .w_full()
        .min_w(0.0)
        .px(16.0)
        .py(8.0)
        .fill(k.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(heading.child(controls));

    let mut contents = col().w_full().min_w(0.0).padding(12.0).gap(8.0);
    // Pin to the measured Overview lane, not the window; resizing Navigator
    // naturally changes the available width.
    if let Some(width) = viewport_width {
        contents = contents.w(width);
    }
    // The Native desktop pane starts one pixel before the React connection
    // workspace on macOS. Match the page's leading content edge locally so
    // overview cards and wrapped quick actions land on the same grid.
    contents = contents.pl(13.0);
    if state.cluster {
        contents = contents.child(
            text("Cluster browsing covers one shard. Exact names search all shards.")
                .key("native-kv-cluster-scope")
                .color(theme.text)
                .wrap(),
        );
    }
    if let Some(error) = &state.scan_error {
        contents = contents.child(
            text(format!("Key scan failed: {error}"))
                .key("native-kv-overview-db-error")
                .color(theme.text)
                .wrap(),
        );
    }
    if state.overview_result.as_ref().is_some_and(Result::is_err) || state.scan_error.is_some() {
        contents = contents.child(row().child(
            control("native-kv-overview-retry", "Retry", theme).on_press_tx(
                |s: &mut AppState, tx: &mut rune::Tx| {
                    s.kv_refresh_overview();
                    tx.focus("native-kv-overview-refresh", tx.by_keys());
                },
            ),
        ));
    }

    let mut workbench = col()
        .gap(0.0)
        .children(super::overview_quick::view(state, theme, dark));
    workbench = workbench.child(super::super::overview_recent::mounted_view(
        state, theme, dark,
    ));

    if let Some(sections) = sections {
        let (memory, activity): (Vec<_>, Vec<_>) =
            sections.performance.iter().copied().partition(|line| {
                [
                    "used_memory:",
                    "maxmemory:",
                    "maxmemory (no limit):",
                    "Fragmentation ratio:",
                    "Eviction policy:",
                ]
                .iter()
                .any(|prefix| line.starts_with(*prefix))
            });
        let mut server_facts = sections.server;
        server_facts.extend(activity);
        let server = overview_metric_lines(&server_facts, theme, dark);
        let (used_memory, memory_facts): (Vec<_>, Vec<_>) = memory
            .into_iter()
            .partition(|line| line.starts_with("used_memory:"));
        let memory_view = col()
            .gap(6.0)
            .children(
                (!used_memory.is_empty()).then(|| overview_metric_lines(&used_memory, theme, dark)),
            )
            .child(overview_memory_meter(memory_sample, dark))
            .children(
                (!memory_facts.is_empty())
                    .then(|| overview_metric_lines(&memory_facts, theme, dark)),
            )
            .child(overview_used_percent_line(memory_sample, theme, dark));
        let server_body = overview_columns(server, memory_view, wide);
        contents = contents.child(overview_card(
            "native-kv-overview-server-card",
            "Server",
            Some("info"),
            server_body,
            10.0,
            theme,
            dark,
        ));
        let mut perf = col().gap(8.0);
        let slow = sections
            .slow
            .iter()
            .copied()
            .filter(|line| *line != "No entries.")
            .collect::<Vec<_>>();
        if !slow.is_empty() {
            perf = perf
                .child(text("Slow queries").font(type_::LABEL).color(theme.text))
                .child(overview_lines(&slow, theme));
        }
        perf = perf.child(super::super::overview_big_keys::view(state, theme, dark));
        let perf = overview_card(
            "native-kv-overview-performance-card",
            "Performance",
            Some("slowlog_get + memory_sample"),
            perf,
            10.0,
            theme,
            dark,
        )
        .h_full();
        let workbench = overview_card(
            "native-kv-overview-workbench-card",
            "Navigation",
            None,
            workbench,
            0.0,
            theme,
            dark,
        )
        .h_full();
        contents = contents.child(overview_columns(perf, workbench, wide));
    } else {
        let summary = match &state.overview_result {
            None => text("Loading overview…").key("native-kv-overview-loading"),
            Some(Ok(report)) => text(report.summary.as_str()).key("native-kv-overview-summary"),
            Some(Err(error)) => text(error.as_str()).key("native-kv-overview-error"),
        };
        contents = contents.child(overview_card(
            "native-kv-overview-state-card",
            "Server",
            Some("info"),
            col().child(summary.color(theme.text).wrap()),
            10.0,
            theme,
            dark,
        ));
        if !state.databases.is_empty() {
            contents = contents.child(overview_card(
                "native-kv-overview-workbench-card",
                "Workbench",
                None,
                workbench,
                0.0,
                theme,
                dark,
            ));
        }
    }

    col()
        .key("native-kv-overview-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .color(theme.text)
        .child(banner)
        .child(
            col()
                .key("native-kv-overview-scroll")
                .w_full()
                .min_h(0.0)
                .grow(1.0)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(contents),
        )
}

#[cfg(test)]
mod overview_layout_tests {
    use super::{overview_memory_usage, overview_sections, OverviewMemoryUsage};
    use datazen_ui_api::native_kv::KvOverviewMemory;

    #[test]
    fn memory_ratio_distinguishes_finite_unlimited_and_unknown() {
        let sample = |used_bytes, max_bytes| {
            overview_memory_usage(KvOverviewMemory {
                used_bytes,
                max_bytes,
            })
        };
        assert_eq!(sample(Some(40), Some(80)), OverviewMemoryUsage::Finite(0.5));
        assert_eq!(
            sample(Some(120), Some(80)),
            OverviewMemoryUsage::Finite(1.0)
        );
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
        assert_eq!(
            overview.slow,
            ["Unavailable with this connection's permissions."]
        );
        assert!(overview_sections("unexpected summary shape").is_none());
    }
}
