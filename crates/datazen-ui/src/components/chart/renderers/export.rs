//! Serialize the same plot geometry the native chart renderers consume.
use std::{fmt::Write, rc::Rc};

use rune::Color;
use swash::{
    scale::ScaleContext,
    zeno::{Command, PathData},
    FontRef,
};

use super::{
    area_chart_renderer::area_chart_plan,
    bar_chart_renderer::bar_chart_plan,
    line_chart_renderer::line_chart_plan,
    pie_chart_renderer::{pie_chart_plan, wedge_polygon},
    scatter_chart_renderer::scatter_chart_plan,
    series::{FormatSeams, XTick, YTick},
    NativeChartRenderers,
};
use crate::components::chart::chart_canvas::{ChartConfig, ChartDataPoint, ChartType};
use crate::ui::kit::kit;

impl NativeChartRenderers {
    pub(crate) fn export_svg(
        &self,
        configs: &[ChartConfig],
        data: &[ChartDataPoint],
        dark: bool,
        size: [f32; 2],
    ) -> Option<String> {
        if configs.is_empty() || !size.iter().all(|v| v.is_finite() && *v >= 36.0) {
            return None;
        }
        let palette = kit(dark);
        let [width, height] = size.map(|v| v.min(2048.0).round());
        let columns = if configs.len() > 1 && width >= 600.0 {
            2
        } else {
            1
        };
        let tile_width = width / columns as f32;
        let tile_height = if configs.len() > 1 {
            height.max(240.0)
        } else {
            height
        };
        let total_height = tile_height * configs.len().div_ceil(columns) as f32;
        if total_height > 4096.0 || total_height * width > 8_388_608.0 {
            return None;
        }
        let mut doc = ChartSvg {
            svg: format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{total_height}" viewBox="0 0 {width} {total_height}" font-family="Inter,sans-serif">"#
            ),
            scale: ScaleContext::new(),
            text: palette.c.text_muted,
            border: palette.c.border_base,
        };
        doc.rect([0.0, 0.0, width, total_height], palette.c.surface_base);
        let seams = FormatSeams {
            format_epoch_ms: Rc::new(crate::support::chart_format::format_epoch_ms),
            ..Default::default()
        };
        for (index, config) in configs.iter().enumerate() {
            let x = (index % columns) as f32 * tile_width;
            let y = (index / columns) as f32 * tile_height;
            let _ = write!(doc.svg, r#"<g transform="translate({x} {y})">"#);
            let [w, h] = [tile_width, tile_height];
            let plot = [52.0, 14.0, (w - 66.0).max(20.0), (h - 66.0).max(20.0)];
            let [px, py, pw, ph] = plot;
            let at = |p: [f32; 2]| [px + p[0] * pw, py + p[1] * ph];
            let mut legend = Vec::new();
            match config.chart_type {
                ChartType::Bar => {
                    let plan =
                        bar_chart_plan(data, config, &self.bar.hidden_series(), dark, &seams);
                    doc.axes(plot, config.show_grid, &plan.grid_xs, &plan.grid_ys);
                    doc.ticks(
                        plot,
                        &plan.y_ticks,
                        plan.y_domain,
                        &plan.x_ticks,
                        &plan.grid_xs,
                    );
                    for series in plan.series.iter().filter(|series| !series.hidden) {
                        for (row, rect) in series.rects.iter().enumerate() {
                            let Some([x, y, w, h]) = rect else { continue };
                            let [x, y] = at([*x, *y]);
                            doc.rect([x, y, *w * pw, *h * ph], series.color);
                            if let Some(label) = series.labels.get(row).and_then(Option::as_ref) {
                                doc.label(x + *w * pw * 0.5, y - 4.0, label, 0.5);
                            }
                        }
                        legend.push((series.key.clone(), series.color));
                    }
                }
                ChartType::Line => {
                    let plan =
                        line_chart_plan(data, config, &self.line.hidden_series(), dark, &seams);
                    doc.axes(plot, config.show_grid, &plan.grid_xs, &plan.grid_ys);
                    doc.ticks(
                        plot,
                        &plan.y_ticks,
                        plan.y_domain,
                        &plan.x_ticks,
                        &plan.grid_xs,
                    );
                    for series in plan.series.iter().filter(|series| !series.hidden) {
                        doc.curve(&series.points, at, series.color, series.dash, None);
                        for (row, point) in series.points.iter().enumerate() {
                            let Some(point) = point else { continue };
                            let [x, y] = at(*point);
                            doc.mark(x, y, 3.0, series.color);
                            if let Some(label) = series.labels.get(row).and_then(Option::as_ref) {
                                doc.label(x, y - 6.0, label, 0.5);
                            }
                        }
                        legend.push((series.key.clone(), series.color));
                    }
                }
                ChartType::Area => {
                    let plan =
                        area_chart_plan(data, config, &self.area.hidden_series(), dark, &seams);
                    doc.axes(plot, config.show_grid, &plan.grid_xs, &plan.grid_ys);
                    doc.ticks(
                        plot,
                        &plan.y_ticks,
                        plan.y_domain,
                        &plan.x_ticks,
                        &plan.grid_xs,
                    );
                    for series in plan.series.iter().filter(|series| !series.hidden) {
                        doc.curve(&series.points, at, series.color, series.dash, Some(py + ph));
                        legend.push((series.key.clone(), series.color));
                    }
                }
                ChartType::Scatter => {
                    let plan = scatter_chart_plan(data, config, dark, &seams);
                    doc.axes(plot, config.show_grid, &plan.grid_xs, &plan.grid_ys);
                    for tick in &plan.y_ticks {
                        doc.label(px - 5.0, py + tick.frac * ph + 4.0, &tick.label, 1.0);
                    }
                    for tick in &plan.x_ticks {
                        doc.label(px + tick.frac * pw, py + ph + 16.0, &tick.label, 0.5);
                    }
                    for point in plan.points.iter().flatten() {
                        let [x, y] = at(*point);
                        doc.mark(x, y, 4.0, plan.color);
                    }
                    legend.push((plan.legend_name, plan.color));
                }
                ChartType::Pie => {
                    let side = (h - 50.0).min(w - 16.0);
                    let at = |p: [f32; 2]| [(w - side) * 0.5 + p[0] * side, 4.0 + p[1] * side];
                    let plan = pie_chart_plan(data, config, dark);
                    for slice in &plan.slices {
                        if slice.weight > 0.0 {
                            let points = wedge_polygon(slice.start, slice.weight);
                            let points = path_coordinates(points.into_iter().map(at));
                            let _ = write!(
                                doc.svg,
                                r#"<polygon points="{points}" fill="{}"/>"#,
                                rgb(slice.color)
                            );
                        }
                        legend.push((slice.name.clone(), slice.color));
                    }
                    if config.show_values {
                        let labels: Vec<_> = plan
                            .slices
                            .iter()
                            .filter_map(|slice| slice.label.as_deref())
                            .collect();
                        for (i, label) in labels.iter().enumerate() {
                            doc.label(
                                w * (i as f32 + 0.5) / labels.len() as f32,
                                h - 24.0,
                                label,
                                0.5,
                            );
                        }
                    }
                }
            }
            if config.show_legend
                && (legend.len() > 1
                    || matches!(config.chart_type, ChartType::Pie | ChartType::Scatter))
            {
                let available = (w - 16.0).max(0.0);
                let mut x = 8.0;
                for (name, color) in &legend {
                    let label: String = name.chars().take(48).collect();
                    let extent = label.chars().count() as f32 * 7.0 + 25.0;
                    if x + extent > available {
                        break;
                    }
                    doc.rect([x, h - 13.0, 8.0, 8.0], *color);
                    doc.label(x + 12.0, h - 5.0, &label, 0.0);
                    x += extent;
                }
            }
            doc.svg.push_str("</g>");
        }
        doc.svg.push_str("</svg>");
        Some(doc.svg)
    }
}

fn rgb(color: Color) -> String {
    color.hex()[..7].to_owned()
}

fn path_coordinates(points: impl Iterator<Item = [f32; 2]>) -> String {
    let mut path = String::new();
    for [x, y] in points {
        let _ = write!(path, "{x:.3},{y:.3} ");
    }
    path
}

struct ChartSvg {
    svg: String,
    scale: ScaleContext,
    text: Color,
    border: Color,
}

impl ChartSvg {
    fn rect(&mut self, [x, y, width, height]: [f32; 4], color: Color) {
        let _ = write!(
            self.svg,
            r#"<rect x="{x:.3}" y="{y:.3}" width="{width:.3}" height="{height:.3}" fill="{}"/>"#,
            rgb(color)
        );
    }

    fn mark(&mut self, x: f32, y: f32, radius: f32, color: Color) {
        let _ = write!(
            self.svg,
            r#"<circle cx="{x:.3}" cy="{y:.3}" r="{radius}" fill="{}"/>"#,
            rgb(color)
        );
    }

    fn axes(&mut self, [x, y, w, h]: [f32; 4], grid: bool, xs: &[f32], ys: &[f32]) {
        let stroke = rgb(self.border);
        if grid {
            for f in xs {
                let at = x + f * w;
                let _ = write!(
                    self.svg,
                    r#"<path d="M {at:.3} {y:.3} v {h:.3}" stroke="{stroke}" stroke-dasharray="3 3"/>"#
                );
            }
            for f in ys {
                let at = y + f * h;
                let _ = write!(
                    self.svg,
                    r#"<path d="M {x:.3} {at:.3} h {w:.3}" stroke="{stroke}" stroke-dasharray="3 3"/>"#
                );
            }
        }
        let _ = write!(
            self.svg,
            r#"<path d="M {x:.3} {y:.3} v {h:.3} h {w:.3}" stroke="{stroke}" fill="none"/>"#
        );
    }

    fn ticks(
        &mut self,
        [x, y, w, h]: [f32; 4],
        ys: &[YTick],
        [min, max]: [f64; 2],
        xs: &[XTick],
        x_positions: &[f32],
    ) {
        for tick in ys {
            let frac = if max > min {
                ((max - tick.value) / (max - min)) as f32
            } else {
                0.5
            };
            self.label(x - 5.0, y + frac * h + 4.0, &tick.label, 1.0);
        }
        for (tick, &frac) in xs.iter().zip(x_positions) {
            self.label(x + frac * w, y + h + 16.0, &tick.label, 0.5);
        }
    }

    fn curve(
        &mut self,
        points: &[Option<[f32; 2]>],
        at: impl Fn([f32; 2]) -> [f32; 2] + Copy,
        color: Color,
        dash: Option<&[f32]>,
        baseline: Option<f32>,
    ) {
        let dash = dash
            .map(|lengths| {
                let values = lengths
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(" ");
                format!(r#" stroke-dasharray="{values}""#)
            })
            .unwrap_or_default();
        let color = rgb(color);
        for points in points
            .split(Option::is_none)
            .filter(|segment| !segment.is_empty())
        {
            let points: Vec<_> = points.iter().flatten().copied().map(at).collect();
            let coords = path_coordinates(points.iter().copied());
            if let Some(base) = baseline {
                if let (Some(first), Some(last)) = (points.first(), points.last()) {
                    let _ = write!(
                        self.svg,
                        r#"<polygon points="{coords}{last:.3},{base:.3} {first:.3},{base:.3}" fill="{color}" fill-opacity="0.22"/>"#,
                        last = last[0],
                        first = first[0]
                    );
                }
            }
            let _ = write!(
                self.svg,
                r#"<polyline points="{coords}" stroke="{color}" stroke-width="2" fill="none"{dash}/>"#
            );
        }
    }

    // Outline the original label using the app's font. This keeps SVG and PNG
    // independent of fonts installed on the receiving machine.
    fn label(&mut self, x: f32, y: f32, caption: &str, anchor: f32) {
        let Some(primary) =
            FontRef::from_index(include_bytes!("../../../../assets/Inter-Regular.ttf"), 0)
        else {
            return;
        };
        let fallback = FontRef::from_index(
            include_bytes!("../../../../assets/NotoSansSC-Regular.ttf"),
            0,
        );
        let size = 11.0;
        let mut pen = 0.0;
        let mut out = String::new();
        let caption: String = caption
            .chars()
            .filter(|ch| !ch.is_control())
            .take(64)
            .collect();
        for ch in caption.chars() {
            let font = if primary.charmap().map(ch) == 0 {
                fallback.unwrap_or(primary)
            } else {
                primary
            };
            let glyph = font.charmap().map(ch);
            if let Some(outline) = self
                .scale
                .builder(font)
                .size(size)
                .build()
                .scale_outline(glyph)
            {
                for command in outline.path().commands() {
                    let mut point = |letter, p: swash::zeno::Point| {
                        let _ = write!(out, "{letter}{:.2},{:.2} ", pen + p.x, -p.y);
                    };
                    match command {
                        Command::MoveTo(p) => point("M", p),
                        Command::LineTo(p) => point("L", p),
                        Command::QuadTo(a, b) => {
                            point("Q", a);
                            point("", b);
                        }
                        Command::CurveTo(a, b, c) => {
                            point("C", a);
                            point("", b);
                            point("", c);
                        }
                        Command::Close => out.push('Z'),
                    }
                }
            }
            pen += font.glyph_metrics(&[]).scale(size).advance_width(glyph);
        }
        let title = caption
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let x = x - pen * anchor;
        let _ = write!(
            self.svg,
            r#"<path transform="translate({x:.2} {y:.2})" d="{out}" fill="{}"><title>{title}</title></path>"#,
            rgb(self.text)
        );
    }
}
