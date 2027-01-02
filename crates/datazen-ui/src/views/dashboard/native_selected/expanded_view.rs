//! Expansion presentation; guarded actions live in expansion.rs.
use super::*;

pub(super) fn expanded_chart(
    state: &AppState,
    chart: &ExpandedChart,
    title: &str,
    theme: tok::Theme,
    k: &Kit,
) -> El {
    let serial = chart.serial;
    let collapse =
        move |state: &mut AppState, tx: &mut Tx| state.collapse_exact_dashboard_chart(serial, tx);
    let label = t("dashboard.collapse");
    let body = if state
        .widget_bars
        .get(&chart.native_id)
        .and_then(|cache| cache.bars.as_ref())
        .is_some_and(Vec::is_empty)
    {
        k.muted_text(t("dashboard.emptyResult"), k.ty.body)
    } else {
        crate::views::dashboards_workflows::bar_chart_sized(state, chart.native_id, theme, 400.0)
    };
    native_overlay::expansion(
        k,
        format!("dashboard-exact-chart-expanded-{serial}"),
        title,
        collapse,
    )
    .child(
        native_overlay::header(k)
            .justify_between()
            .child(k.base_text(title.to_owned(), k.ty.body).truncate())
            .child(
                crate::ui::button::regular(label, ButtonVariant::Ghost)
                    .on_press(collapse)
                    .build_keyed(k, CHART_COLLAPSE),
            ),
    )
    .child(
        crate::ui::layout::pane("dashboard-exact-chart-expanded-content")
            .padding(16.0)
            .scroll(ScrollSpec::default())
            .child(body),
    )
}

pub(super) fn expanded_retained(
    open: &RetainedExpansion,
    title: &str,
    current: bool,
    dark: bool,
    k: &Kit,
) -> El {
    let serial = open.serial;
    let collapse = move |state: &mut AppState, tx: &mut Tx| {
        state.collapse_retained_dashboard_widget(serial, tx)
    };
    let rendered = match (&open.body, current) {
        (RetainedBody::Table(data), true) => captured_table(data, k),
        (RetainedBody::QueryChart(chart), true)
            if chart.preferred_display == ProjectionDisplay::Table =>
        {
            query_view_table(&chart.table, true, k)
        }
        (RetainedBody::QueryChart(chart), true) => expanded_query_chart(open, chart, dark, k),
        (_, false) => notice(
            k,
            "dashboard-exact-retained-unavailable",
            match &open.body {
                RetainedBody::Table(_) => "dashboard.nativeWorkflowCaptureError",
                RetainedBody::QueryChart(_) => "dashboard.nativeAttachStaleQuery",
            },
            true,
        ),
    };
    let content =
        crate::ui::layout::full_column("dashboard-exact-retained-expanded-content").flex_pane();
    // The captured Query Chart/Table already own their interior spacing.
    // Keep the old margins for standalone Workflow tables and error notices.
    let content = if current && matches!(&open.body, RetainedBody::QueryChart(_)) {
        content
    } else {
        content.padding(16.0)
    };
    native_overlay::expansion(
        k,
        format!("dashboard-exact-retained-expanded-{serial}"),
        title,
        collapse,
    )
    .child(native_overlay::collapse_header(
        k,
        title,
        RETAINED_COLLAPSE,
        collapse,
    ))
    .child(content.child(rendered))
}

fn expanded_query_chart(
    open: &RetainedExpansion,
    chart: &NativeDashboardQueryChart,
    dark: bool,
    k: &Kit,
) -> El {
    use super::super::query_result_chart::{fields, mount_retained};
    use crate::components::chart::axis_configurator::AxisConfigurator;

    let locked = open.config.notice.is_some_and(ChartSaveNotice::locked);
    let canvas = col()
        .w_full()
        .flex_pane()
        .scroll(ScrollSpec::default())
        .child(mount_retained(chart, dark, None));
    let layout = crate::ui::layout::full_row("dashboard-exact-chart-config-layout").flex_height();
    let Some(revision) = chart.config_revision.as_ref() else {
        return layout.child(canvas);
    };
    let fields = fields(chart);
    if fields.is_empty() || chart.table.rows.is_empty() {
        return layout.child(canvas);
    }
    let serial = open.serial;
    let mut layer = Vec::new();
    let axis = (!locked).then(|| {
        let for_change = revision.clone();
        let for_select = revision.clone();
        let for_collapse = revision.clone();
        AxisConfigurator::<AppState>::new(&fields, &chart.config, None)
            .collapsed(open.config.axis_collapsed)
            .on_collapsed_tx(move |state, value, tx| {
                // A queued key/pointer event may arrive after the board or
                // data source changed. Never move focus on a stale overlay.
                let Some(Expansion::Retained(open)) = &state.native_dashboard_selection.expanded
                else {
                    return;
                };
                if open.serial != serial || !state.retained_expansion_is_current(open) {
                    return;
                }
                if let Some(controls) = state.retained_chart_controls_mut(serial, &for_collapse) {
                    controls.axis_collapsed = value;
                    controls.select_open.clear();
                    tx.focus(
                        if value {
                            "chart-axis-config-toggle"
                        } else {
                            "chart-axis-config-collapse"
                        },
                        tx.by_keys(),
                    );
                }
            })
            .on_change(move |state, config| {
                // AxisConfigurator only emits after an option is chosen or
                // a series/palette control is activated, never on mount/open.
                state.commit_retained_chart_config(serial, &for_change, config);
            })
            .on_select_open(
                open.config.select_open.clone(),
                move |state, key, is_open| {
                    if let Some(controls) = state.retained_chart_controls_mut(serial, &for_select) {
                        controls.select_open.insert(key.to_owned(), is_open);
                    }
                },
            )
            .build(dark, &mut layer)
    });
    let feedback = open.config.notice.map(|status| {
        notice(
            k,
            "dashboard-exact-chart-config-notice",
            status.message(),
            true,
        )
    });
    let sidebar_width = if open.config.axis_collapsed && !locked {
        24.0
    } else {
        208.0
    };
    let panel = col()
        .key("dashboard-exact-chart-config")
        .w(sidebar_width)
        .shrink()
        .min_h(0.0)
        .gap(4.0)
        .children(feedback)
        .child(col().w_full().flex_height().children(axis));
    layout.child(panel).child(canvas).children(layer)
}
