
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{col, text, Cx, El, Env, Runtime};

use datazen_ui::components::chart::chart_canvas::{
    AggregationType, ChartConfig, ChartDataPoint, ChartField, ChartRenderContext, ChartRenderer,
    ChartType, ChartValue, InferredFieldType,
};
use datazen_ui::components::chart::{axis_configurator::AxisConfigurator, renderers::NativeChartRenderers};
use datazen_ui::components::chart::chart_empty_state::{EMPTY_KEY, EMPTY_TEXT_KEY};
use datazen_ui::components::chart::chart_toolbar::ExportFormat;
use datazen_ui::components::chart::chart_view::{
    AxisSlot, AxisSlotFn, ChartPipeline, ChartRecommendation, ChartView, ColumnInfo, StatementCell,
    StatementResult, TransformResult, AREA_KEY, OVERLAY_KEY,
    OVERLAY_PNG_KEY, OVERLAY_SEP_KEY, OVERLAY_SVG_KEY, OVERLAY_TITLE_KEY, ROOT_KEY, SPLIT_GRID_KEY,
};
use datazen_ui::i18n::{has, t};
use datazen_ui::ui::kit::kit;


fn env(dark: bool) -> Env {
    Env {
        system_dark: dark,
        scale: 1.0,
    }
}

fn element<S>(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn has_key<S>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn click<S>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.frame(0.0);
}

#[derive(Clone, Debug, PartialEq)]
struct RenderObs {
    chart_type: ChartType,
    y_axes: Vec<String>,
    group_by: Option<String>,
    compact: bool,
    has_click: bool,
    data_len: usize,
}

#[derive(Clone, Debug, PartialEq)]
struct AxisObs {
    field_count: usize,
    y_axes: Vec<String>,
    group_by: Option<String>,
    recommendation: bool,
    change_wired: bool,
}

struct AuditPipeline {
    fields: Vec<ChartField>,
    recommendation: Option<ChartRecommendation>,
    series_keys: Vec<String>,
    data: Vec<ChartDataPoint>,
    recommend_rows: RefCell<Vec<usize>>,
    transform_rows: RefCell<Vec<usize>>,
    transform_columns: RefCell<Vec<usize>>,
    renders: RefCell<Vec<RenderObs>>,
    factory_calls: Cell<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CallCounts {
    recommends: usize,
    transforms: usize,
    factories: usize,
    renders: usize,
}

impl AuditPipeline {
    fn counts(&self) -> CallCounts {
        CallCounts {
            recommends: self.recommend_rows.borrow().len(),
            transforms: self.transform_rows.borrow().len(),
            factories: self.factory_calls.get(),
            renders: self.renders.borrow().len(),
        }
    }
}

impl ChartPipeline for AuditPipeline {
    fn infer_fields(&self, _result: &StatementResult) -> std::borrow::Cow<'_, [ChartField]> {
        std::borrow::Cow::Owned(self.fields.clone())
    }

    fn recommend(&self, _fields: &[ChartField], row_count: usize) -> Option<ChartRecommendation> {
        self.recommend_rows.borrow_mut().push(row_count);
        self.recommendation.clone()
    }

    fn transform(&self, result: &StatementResult, _config: &ChartConfig) -> TransformResult {
        self.transform_rows.borrow_mut().push(result.rows.len());
        self.transform_columns
            .borrow_mut()
            .push(result.columns.len());
        TransformResult {
            data: self.data.clone(),
            series_keys: self.series_keys.clone(),
        }
    }
}

struct RecordingRenderer {
    pipeline: Rc<AuditPipeline>,
}

impl<S: 'static> ChartRenderer<S> for RecordingRenderer {
    fn render(&self, ctx: &ChartRenderContext<'_, S>) -> El {
        self.pipeline.renders.borrow_mut().push(RenderObs {
            chart_type: ctx.config.chart_type,
            y_axes: ctx.config.y_axes.clone(),
            group_by: ctx.config.group_by.clone(),
            compact: ctx.compact,
            has_click: ctx.on_data_point_click.is_some(),
            data_len: ctx.data.len(),
        });
        let k = kit(ctx.dark);
        col().key("probe-renderer").w_full().h_full().child(
            text("probe")
                .key("probe-renderer-text")
                .font(k.ty.text_small)
                .color(k.c.text_muted),
        )
    }
}


#[derive(Clone)]
struct AuditProbe {
    builds: Rc<RefCell<Vec<[CallCounts; 2]>>>,
    renderers: NativeChartRenderers,
    axes_read_only: bool,
    axes_collapsed: bool,
    axis_open: std::collections::HashMap<String, bool>,
    result: StatementResult,
    pipeline: Rc<AuditPipeline>,
    config: ChartConfig,
    dark: bool,
    expanded: bool,
    split_view: bool,
    palette_epoch: u32,
    export_open: bool,
    wire_renderer: bool,
    axis_slot: Option<AxisSlotFn<AuditProbe>>,
    axis_log: Rc<RefCell<Vec<AxisObs>>>,
    changes: Vec<ChartConfig>,
    split_toggles: usize,
    expands: usize,
    closes: usize,
    export_toggles: usize,
    export_closes: usize,
    exports: Vec<ExportFormat>,
    clicks: Vec<usize>,
}

fn field(name: &str, kind: InferredFieldType) -> ChartField {
    ChartField {
        name: name.to_string(),
        data_type: "text".to_string(),
        inferred_type: kind,
        distinct_count: None,
        sample_values: Vec::new(),
    }
}

fn default_fields() -> Vec<ChartField> {
    vec![
        field("label", InferredFieldType::Categorical),
        field("count", InferredFieldType::Numeric),
        field("sum", InferredFieldType::Numeric),
    ]
}

fn rows_result(row_count: usize) -> StatementResult {
    StatementResult {
        columns: vec![
            ColumnInfo {
                name: "label".to_string(),
                data_type: "text".to_string(),
            },
            ColumnInfo {
                name: "count".to_string(),
                data_type: "int".to_string(),
            },
        ],
        rows: (0..row_count)
            .map(|i| {
                vec![
                    StatementCell::Text("a".to_string()),
                    StatementCell::Number(i as f64),
                ]
            })
            .collect(),
    }
}

fn data_points(n: usize) -> Vec<ChartDataPoint> {
    (0..n)
        .map(|i| {
            ChartDataPoint::new()
                .with("label", ChartValue::Text(format!("r{i}")))
                .with("count", ChartValue::Number(i as f64))
                .with("sum", ChartValue::Number(i as f64 * 2.0))
        })
        .collect()
}

fn make_axis_slot(log: Rc<RefCell<Vec<AxisObs>>>) -> AxisSlotFn<AuditProbe> {
    Rc::new(move |slot: &AxisSlot<AuditProbe>| {
        log.borrow_mut().push(AxisObs {
            field_count: slot.fields.len(),
            y_axes: slot.config.y_axes.clone(),
            group_by: slot.config.group_by.clone(),
            recommendation: slot.recommendation.is_some(),
            change_wired: slot.on_change.is_some(),
        });
        let k = kit(true);
        col().key("probe-axis-slot").w_full().h_full().child(
            text("slot")
                .key("probe-axis-slot-text")
                .font(k.ty.text_small)
                .color(k.c.text_muted),
        )
    })
}

fn probe(result: StatementResult, fields: Vec<ChartField>) -> AuditProbe {
    let derived = datazen_ui::components::chart::chart_view::default_config(&default_fields());
    let axis_log = Rc::new(RefCell::new(Vec::new()));
    AuditProbe {
        builds: Rc::new(RefCell::new(Vec::new())),
        result,
        pipeline: Rc::new(AuditPipeline {
            fields,
            recommendation: None,
            series_keys: Vec::new(),
            data: Vec::new(),
            recommend_rows: RefCell::new(Vec::new()),
            transform_rows: RefCell::new(Vec::new()),
            transform_columns: RefCell::new(Vec::new()),
            renders: RefCell::new(Vec::new()),
            factory_calls: Cell::new(0),
        }),
        config: derived,
        dark: true,
        expanded: false,
        split_view: false,
        palette_epoch: 0,
        export_open: false,
        wire_renderer: false,
        axis_slot: None,
        renderers: NativeChartRenderers::default(),
        axes_read_only: false,
        axes_collapsed: false,
        axis_open: Default::default(),
        axis_log,
        changes: Vec::new(),
        split_toggles: 0,
        expands: 0,
        closes: 0,
        export_toggles: 0,
        export_closes: 0,
        exports: Vec::new(),
        clicks: Vec::new(),
    }
}

fn mounted_probe() -> AuditProbe {
    let mut p = probe(rows_result(3), default_fields());
    let sync = datazen_ui::components::chart::chart_view::sync_config(
        None,
        p.pipeline.recommendation.as_ref(),
        &p.pipeline.fields,
    );
    p.config = sync.config;
    p
}

fn two_axis_probe() -> AuditProbe {
    let mut p = mounted_probe();
    p.config.y_axes = vec!["count".to_string(), "sum".to_string()];
    let pipeline = Rc::get_mut(&mut p.pipeline)
        .unwrap_or_else(|| panic!("the probe owns the only pipeline ref"));
    pipeline.series_keys = vec!["count".to_string(), "sum".to_string()];
    p
}

fn grouped_probe() -> AuditProbe {
    let mut p = mounted_probe();
    p.config.y_axes = vec!["count".to_string(), "sum".to_string()];
    p.config.group_by = Some("region".to_string());
    let pipeline = Rc::get_mut(&mut p.pipeline)
        .unwrap_or_else(|| panic!("the probe owns the only pipeline ref"));
    pipeline.series_keys = vec!["A·count".to_string(), "B·count".to_string()];
    pipeline.data = data_points(5);
    pipeline.recommendation = Some(ChartRecommendation {
        confidence: 0.9,
        reason: "chart.recommended".to_owned(),
        chart_type: ChartType::Bar,
        x_axis: Some("label".to_string()),
        y_axes: vec!["count".to_string()],
        group_by: Some("region".to_string()),
        aggregation: AggregationType::Sum,
    });
    p
}

fn audit_probe_view(s: &AuditProbe, _cx: &mut Cx<AuditProbe>) -> El {
    let build_index = {
        let mut builds = s.builds.borrow_mut();
        let index = builds.len();
        let before = s.pipeline.counts();
        builds.push([before, before]);
        index
    };
    let mut layer = Vec::new();
    let renderers = s.renderers.clone();
    let pipeline = Rc::clone(&s.pipeline);
    let wire_renderer = s.wire_renderer;
    let mut view = ChartView::<AuditProbe>::new(&s.result, &*s.pipeline, &s.config, move |kind| -> Box<dyn ChartRenderer<AuditProbe>> {
        pipeline.factory_calls.set(pipeline.factory_calls.get() + 1);
        if wire_renderer { Box::new(RecordingRenderer { pipeline: Rc::clone(&pipeline) }) }
        else { renderers.renderer(kind) }
    })
        .expanded(s.expanded)
        .split_view(s.split_view)
        .palette_epoch(s.palette_epoch)
        .export_open(s.export_open)
        .on_change(|s: &mut AuditProbe, c| {
            s.config = c.clone();
            s.changes.push(c);
        })
        .on_toggle_split(|s: &mut AuditProbe| {
            s.split_view = !s.split_view;
            s.split_toggles += 1;
        })
        .on_expand(|s: &mut AuditProbe| {
            s.expanded = true;
            s.expands += 1;
        })
        .on_close(|s: &mut AuditProbe| {
            s.expanded = false;
            s.closes += 1;
        })
        .on_export_toggle(|s: &mut AuditProbe| {
            s.export_open = !s.export_open;
            s.export_toggles += 1;
        })
        .on_export_close(|s: &mut AuditProbe| {
            s.export_open = false;
            s.export_closes += 1;
        })
        .on_export(|s: &mut AuditProbe, f| s.exports.push(f))
        .on_data_point_click(|s: &mut AuditProbe, i| s.clicks.push(i));
    let axis_layers = Rc::new(RefCell::new(Vec::new()));
    if let Some(slot) = s.axis_slot.clone() {
        view = view.axis_configurator(move |ctx: &AxisSlot<AuditProbe>| slot(ctx));
    } else if !s.axes_read_only {
        let axis_targets = Rc::clone(&axis_layers);
        let dark = s.dark;
        let collapsed = s.axes_collapsed;
        let open = s.axis_open.clone();
        view = view.axis_configurator(move |slot| {
            let mut panel = AxisConfigurator::<AuditProbe>::new(slot.fields, slot.config, slot.recommendation)
                .collapsed(collapsed)
                .on_collapsed(|state, value| state.axes_collapsed = value)
                .select_open(open.clone(), |state, key| state.axis_open.entry(key.to_owned()).or_insert(false));
            if let Some(change) = slot.on_change.clone() { panel = panel.on_change(move |state, config| change(state, config)); }
            panel.build(dark, &mut axis_targets.borrow_mut())
        });
    }
    let page = view.build(s.dark, &mut layer);
    s.builds.borrow_mut()[build_index][1] = s.pipeline.counts();
    layer.append(&mut axis_layers.borrow_mut());
    rune_kit::root(page, layer)
}

fn chart_runtime(probe: AuditProbe, size: (f32, f32)) -> Runtime<AuditProbe> {
    let mut rt = Runtime::new(probe, audit_probe_view, size, env(true));
    rt.frame(0.0);
    rt.frame(0.0);
    rt
}


fn assert_per_view(rt: &Runtime<AuditProbe>, recorded_canvases: usize, mounted_canvases: usize) {
    let builds = rt.state.builds.borrow();
    assert!(!builds.is_empty(), "the root actually builds a chart");
    let calls_at = |build| CallCounts {
        recommends: build,
        transforms: build,
        factories: build * mounted_canvases,
        renders: build * recorded_canvases,
    };
    for (index, counts) in builds.iter().enumerate() {
        assert_eq!(*counts, [calls_at(index), calls_at(index + 1)],
            "each root view invokes one recommendation/transform, and one factory/render per canvas");
    }
    assert_eq!(rt.state.pipeline.counts(), calls_at(builds.len()));
    assert!(rt.state.pipeline.recommend_rows.borrow().iter().all(|rows| *rows == rt.state.result.rows.len()));
    assert!(rt.state.pipeline.transform_rows.borrow().iter().all(|rows| *rows == rt.state.result.rows.len().min(1000)));
    let columns = rt.state.pipeline.transform_columns.borrow();
    assert_eq!(columns.len(), builds.len());
    assert!(columns.iter().all(|count| *count == rt.state.result.columns.len()));
    let mounted = rt.elements();
    let owners = |key: &str| {
        mounted
            .iter()
            .filter(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .collect::<Vec<_>>()
    };
    let main = owners(ROOT_KEY);
    let overlay = owners(OVERLAY_KEY);
    assert_eq!(main.len(), 1, "one mounted chart root");
    assert_eq!(overlay.len(), usize::from(rt.state.expanded), "only the expanded view mounts its overlay");
    let canvases = owners("chart-canvas");
    let axes = owners("chart-axis-configurator");
    assert_eq!(canvases.len(), mounted_canvases, "exact mounted canvas count");
    assert_eq!(axes.len(), main.len() + overlay.len(), "exactly one real axis per mounted owner");
    for (owner, expected_canvases) in main.into_iter().map(|main| (main, mounted_canvases - overlay.len()))
        .chain(overlay.iter().map(|&overlay| (overlay, 1)))
    {
        let prefix = format!("{}/", owner.path);
        assert_eq!(axes.iter().filter(|axis| axis.path.starts_with(&prefix)).count(), 1,
            "one actual axis within {}", owner.key.as_deref().unwrap());
        assert_eq!(canvases.iter().filter(|canvas| canvas.path.starts_with(&prefix)).count(), expected_canvases,
            "exact canvases within {}", owner.key.as_deref().unwrap());
    }
}


#[test]
fn the_row_cap_is_the_literal_1000_and_recommend_sees_the_uncapped_count() {
    for rows in [1000, 1001, 1002] {
        let p = probe(rows_result(rows), default_fields());
        let rt = chart_runtime(p, (960.0, 640.0));
        let recommend_rows = rt.state.pipeline.recommend_rows.borrow();
        assert_eq!(
            recommend_rows.last().copied(),
            Some(rows),
            "recommendChart sees the uncapped row count ({rows} rows)"
        );
        assert_per_view(&rt, 0, 1);
        let transform_rows = rt.state.pipeline.transform_rows.borrow();
        assert_eq!(
            transform_rows.last().copied(),
            Some(1000),
            "transformData sees exactly 1000 rows ({rows} input rows → the literal cap)"
        );
        let transform_columns = rt.state.pipeline.transform_columns.borrow();
        assert_eq!(
            transform_columns.last().copied(),
            Some(2),
            "the capped result keeps the result's columns"
        );
    }
}


#[test]
fn empty_rows_outrank_a_missing_numeric_column() {
    let mut p = probe(
        StatementResult::default(),
        vec![field("label", InferredFieldType::Categorical)],
    );
    p.config = datazen_ui::components::chart::chart_view::default_config(&p.pipeline.fields);
    let rt = chart_runtime(p, (960.0, 640.0));
    assert_eq!(
        element(&rt, EMPTY_TEXT_KEY).text.as_deref(),
        Some("无数据可视化"),
        "both gates trip: the noData arm wins React's ladder order"
    );
    assert!(!has_key(&rt, ROOT_KEY));
    assert!(!has_key(&rt, "chart-toolbar"));
    assert!(!has_key(&rt, AREA_KEY));
    assert_eq!(
        rt.state.pipeline.recommend_rows.borrow().len(),
        1,
        "the recommendation memo ran above the early returns, as React's hooks must"
    );
    assert_eq!(
        t("chart.empty.noData"),
        "无数据可视化",
        "the pane is the noData copy, not the noNumericField one"
    );
    assert_ne!(
        t("chart.empty.noNumericField"),
        t("chart.empty.noData"),
        "the two copies differ, so the assert above really discriminates"
    );
}

#[test]
fn an_expanded_empty_result_mounts_no_overlay() {
    let arms: Vec<(StatementResult, Vec<ChartField>, &str)> = vec![
        (StatementResult::default(), default_fields(), "无数据可视化"),
        (
            rows_result(2),
            vec![field("label", InferredFieldType::Categorical)],
            "需要至少一个数值列才能生成图表",
        ),
    ];
    for (result, fields, copy) in arms {
        let mut p = probe(result, fields);
        p.expanded = true;
        let rt = chart_runtime(p, (960.0, 640.0));
        assert!(has_key(&rt, EMPTY_KEY), "the empty pane is the whole view");
        assert_eq!(element(&rt, EMPTY_TEXT_KEY).text.as_deref(), Some(copy));
        assert!(
            !has_key(&rt, OVERLAY_KEY),
            "the early return swallows the expanded overlay"
        );
        assert!(!has_key(&rt, ROOT_KEY));
    }
}


#[test]
fn the_overlay_canvas_renders_the_folded_config_without_a_click_handler() {
    let mut p = grouped_probe();
    p.expanded = true;
    p.wire_renderer = true;
    let rt = chart_runtime(p, (960.0, 640.0));
    assert_per_view(&rt, 2, 2);
    let renders = rt.state.pipeline.renders.borrow();
    for canvases in renders.chunks_exact(2) {
        assert_eq!(
            canvases[0].y_axes,
            vec!["A·count".to_string(), "B·count".to_string()],
            "the main canvas renders the folded series"
        );
        assert_eq!(canvases[0].group_by, None);
        assert!(canvases[0].has_click, "the main canvas carries the click");
        assert_eq!(
            canvases[1].y_axes,
            vec!["A·count".to_string(), "B·count".to_string()],
            "the overlay canvas also renders the FOLDED config — the live config's \
             [\"count\", \"sum\"] with the grouping would be a deviation"
        );
        assert_eq!(canvases[1].group_by, None);
        assert!(
            !canvases[1].has_click,
            "React's overlay canvas wires no onDataPointClick"
        );
        assert!(!canvases[1].compact, "the overlay canvas is not compact");
    }
}

#[test]
fn every_canvas_mounts_the_full_transformed_data() {
    let mut p = grouped_probe();
    p.split_view = true;
    p.expanded = true;
    p.wire_renderer = true;
    let rt = chart_runtime(p, (960.0, 640.0));
    assert_per_view(&rt, 3, 3);
    let renders = rt.state.pipeline.renders.borrow();
    for canvases in renders.chunks_exact(3) {
        for (i, r) in canvases.iter().enumerate() {
            assert_eq!(r.data_len, 5, "canvas {i} sees the full transformed data");
        }
        assert!(
            canvases[0].compact && canvases[1].compact,
            "tiles are compact"
        );
        assert!(!canvases[2].compact, "the overlay canvas is not compact");
    }
}


#[test]
fn the_overlay_paints_the_95_percent_surface_over_the_window() {
    for dark in [true, false] {
        let mut p = two_axis_probe();
        p.dark = dark;
        p.expanded = true;
        let rt = chart_runtime(p, (960.0, 640.0));
        let k = kit(dark);
        assert_eq!(
            element(&rt, OVERLAY_KEY).fill,
            k.alpha(k.c.bg_base, 0.95),
            "bg-surface/95: the base surface at 95% alpha ({dark})"
        );
    }
}

#[test]
fn the_overlay_bar_geometry_and_typography_are_verbatim() {
    let mut p = two_axis_probe();
    p.expanded = true;
    let rt = chart_runtime(p, (960.0, 640.0));
    let k = kit(true);
    let bar = element(&rt, "chart-view-expand-bar");
    let title = element(&rt, OVERLAY_TITLE_KEY);
    let png = element(&rt, OVERLAY_PNG_KEY);
    let svg = element(&rt, OVERLAY_SVG_KEY);
    let sep = element(&rt, OVERLAY_SEP_KEY);
    let close = element(&rt, "chart-view-expand-close");
    assert!(
        (title.rect[0] - bar.rect[0] - 16.0).abs() <= 0.5,
        "px-4: the title starts 16pt inside the bar: {:?} {:?}",
        bar.rect,
        title.rect
    );
    assert!(
        ((bar.rect[0] + bar.rect[2]) - (close.rect[0] + close.rect[2]) - 16.0).abs() <= 0.5,
        "px-4: the close button ends 16pt before the bar's right edge"
    );
    assert!(
        (png.rect[1] - bar.rect[1] - 8.0).abs() <= 0.5,
        "py-2: the tallest child starts 8pt below the bar's top: bar {:?} png {:?}",
        bar.rect,
        png.rect
    );
    assert!(
        ((bar.rect[1] + bar.rect[3]) - (png.rect[1] + png.rect[3]) - 8.0).abs() <= 0.5,
        "py-2: the tallest child ends 8pt above the bar's bottom"
    );
    assert!(
        (png.rect[3] - 26.0).abs() <= 0.5,
        "py-1 + text-xs: the captioned button is 26pt tall: {:?}",
        png.rect
    );
    assert!(
        (close.rect[3] - 22.0).abs() <= 0.5,
        "py-1 + h-3.5: the glyph-only close button is 22pt tall: {:?}",
        close.rect
    );
    assert!(
        (svg.rect[0] - (png.rect[0] + png.rect[2]) - 8.0).abs() <= 0.5,
        "gap-2: 8pt between the PNG and SVG buttons"
    );
    assert!(
        (sep.rect[0] - (svg.rect[0] + svg.rect[2]) - 12.0).abs() <= 0.5,
        "gap-2 + mx-1: the hairline starts 12pt past the SVG button: svg {:?} sep {:?}",
        svg.rect,
        sep.rect
    );
    assert!(
        (close.rect[0] - (sep.rect[0] + sep.rect[2]) - 12.0).abs() <= 0.5,
        "mx-1 + gap-2: the close button starts 12pt past the hairline"
    );
    assert!(
        (title.rect[3] - 21.0).abs() <= 0.5,
        "text-sm font-medium: the title's 21pt line: {:?}",
        title.rect
    );
    assert_eq!(
        title.text_color,
        Some(k.c.text_strong),
        "text-fg: the title paints the strong foreground"
    );
}

#[test]
fn the_overlay_export_buttons_paint_their_literal_captions() {
    let mut p = two_axis_probe();
    p.expanded = true;
    let rt = chart_runtime(p, (960.0, 640.0));
    let k = kit(true);
    for (key, caption) in [(OVERLAY_PNG_KEY, "PNG"), (OVERLAY_SVG_KEY, "SVG")] {
        let label = element(&rt, &format!("{key}-label"));
        assert_eq!(
            label.text.as_deref(),
            Some(caption),
            "the {caption} button paints its literal caption"
        );
        assert!(
            (label.rect[3] - 18.0).abs() <= 0.5,
            "text-xs: the caption's 18pt line: {:?}",
            label.rect
        );
        assert_eq!(
            label.text_color,
            Some(k.c.text_muted),
            "text-fg-muted: the caption paints the muted foreground"
        );
    }
}


#[test]
fn the_split_grid_is_two_padded_gap_8_columns_of_rounded_tiles() {
    let mut p = two_axis_probe();
    p.split_view = true;
    let rt = chart_runtime(p, (960.0, 640.0));
    let k = kit(true);
    let grid = element(&rt, SPLIT_GRID_KEY);
    let first = element(&rt, "chart-view-tile-count");
    let second = element(&rt, "chart-view-tile-sum");
    assert!(
        (first.rect[0] - grid.rect[0] - 8.0).abs() <= 0.5,
        "p-2: the first tile starts 8pt inside the grid: {:?} {:?}",
        grid.rect,
        first.rect
    );
    assert!(
        ((grid.rect[0] + grid.rect[2]) - (second.rect[0] + second.rect[2]) - 8.0).abs() <= 0.5,
        "p-2: the last tile ends 8pt before the grid's right edge"
    );
    assert!(
        (second.rect[0] - (first.rect[0] + first.rect[2]) - 8.0).abs() <= 0.5,
        "gap-2: an 8pt gutter between the tiles: {:?} {:?}",
        first.rect,
        second.rect
    );
    assert!(
        (first.rect[2] - 364.0).abs() <= 1.0,
        "md:grid-cols-2: each tile is (752 - 2*8 - 8)/2 = 364pt: {:?}",
        first.rect
    );
    assert!(
        (first.rect[2] - second.rect[2]).abs() <= 1.0,
        "md:grid-cols-2: the two columns are equal"
    );
    assert_eq!(
        element(&rt, "chart-view-tile-count").radius,
        k.radius.sm,
        "rounded: the tile carries the kit's small radius"
    );
}

#[test]
fn the_tile_chip_is_the_11px_medium_muted_axis_label() {
    let mut p = two_axis_probe();
    p.split_view = true;
    let rt = chart_runtime(p, (960.0, 640.0));
    let k = kit(true);
    let chip = element(&rt, "chart-view-tile-chip-count");
    assert!(
        (chip.rect[3] - 12.0).abs() <= 0.5,
        "text-[11px]: the chip's 12pt line: {:?}",
        chip.rect
    );
    assert_eq!(
        chip.text_color,
        Some(k.c.text_muted),
        "text-fg-muted: the chip paints the muted foreground"
    );
}


#[test]
fn the_actual_axis_owner_paints_the_real_panel_and_title() {
    let p = mounted_probe();
    let rt = chart_runtime(p, (960.0, 640.0));
    let k = kit(true);
    let panel = element(&rt, "chart-axis-configurator");
    assert!((panel.rect[2] - 208.0).abs() <= 0.5, "real axis panel width: {:?}", panel.rect);
    assert_eq!(element(&rt, "chart-axis-config-title").text.as_deref(), Some(t("chart.configPanel")));
    assert_eq!(element(&rt, "chart-axis-config-title").text_color, Some(k.c.text_muted));
    assert!(has_key(&rt, "chart-axis-config-collapse"));
    assert!(!has_key(&rt, "chart-view-axis-slot-note"));
}

#[test]
fn the_axis_slot_receives_the_live_config_with_the_grouping_intact() {
    let mut p = grouped_probe();
    let log = Rc::clone(&p.axis_log);
    p.axis_slot = Some(make_axis_slot(log));
    p.expanded = true;
    let rt = chart_runtime(p, (960.0, 640.0));
    let logged = rt.state.axis_log.borrow();
    assert_eq!(
        logged.len(),
        2,
        "the body row and the overlay both mount it"
    );
    for (i, obs) in logged.iter().enumerate() {
        assert_eq!(
            obs.field_count, 3,
            "mount {i}: the fields the pipeline inferred"
        );
        assert_eq!(
            obs.y_axes,
            vec!["count".to_string(), "sum".to_string()],
            "mount {i}: the LIVE y axes, not the pivot series"
        );
        assert_eq!(
            obs.group_by.as_deref(),
            Some("region"),
            "mount {i}: the live grouping survives — the folded render config \
             would have cleared it"
        );
        assert!(obs.recommendation, "mount {i}: the recommendation arrives");
        assert!(obs.change_wired, "mount {i}: the setConfig seam arrives");
    }
    assert!(has("chart.expandTitle"));
}


#[test]
fn the_view_forwards_its_split_state_to_the_toolbar_button() {
    let mut p = two_axis_probe();
    p.split_view = true;
    let rt = chart_runtime(p, (960.0, 640.0));
    let k = kit(true);
    assert_eq!(
        element(&rt, "chart-toolbar-split").fill,
        k.alpha(k.c.bg_accent, 0.2),
        "the split button paints the accent chip while split"
    );

    let p = two_axis_probe();
    let rt = chart_runtime(p, (960.0, 640.0));
    assert_ne!(
        element(&rt, "chart-toolbar-split").fill,
        k.alpha(k.c.bg_accent, 0.2),
        "the split button is unpressed while unsplit"
    );
}

#[test]
fn selecting_an_export_item_closes_the_dropdown_through_the_view_seam() {
    let p = two_axis_probe();
    let mut rt = chart_runtime(p, (960.0, 640.0));
    click(&mut rt, "chart-export-button");
    assert_eq!(
        rt.state.export_toggles, 1,
        "the trigger opened the dropdown"
    );
    assert!(
        has_key(&rt, "chart-export-menu"),
        "the export panel is mounted"
    );
    click(&mut rt, "chart-export-item0");
    assert_eq!(
        rt.state.exports,
        vec![ExportFormat::Png],
        "the PNG entry routed through the view's export seam"
    );
    assert_eq!(
        rt.state.export_closes, 1,
        "the selection closed the dropdown through the view's export-close seam"
    );
    assert!(
        !rt.state.export_open,
        "the caller's dropdown state is closed again"
    );
    assert!(
        !has_key(&rt, "chart-export-menu"),
        "the rebuild dropped the export panel"
    );
}
