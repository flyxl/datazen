//! Serialize the actual graph scene, not a second ER layout or a screenshot of
//! application chrome. Caller snapshots the current graph world and camera.
use std::fmt::Write;

use super::export_text_outline::{ExportOutliner, OutlineError, TextPaths};
use super::geometry::{anchor_y, edge_arrow};
use super::{
    label_placement, rendered_edge_points, touched_read_only_ports, GraphAnchor, GraphDecorations,
    GraphPalette, GraphSearchTone, GraphView,
};
use crate::constants::{APP_FONTS, BUNDLED_FONT_FAMILIES};
use rune::{tok::TextStyle, Color};

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_NODES: usize = 256;
const MAX_EDGES: usize = 1_024;
const MAX_COLUMNS: usize = 4_096;
const TEXT_LIMIT: usize = 512;
const MAX_COORDINATE: f32 = 1_048_576.0;

const MAX_PNG_BYTES: usize = 36 * 1024 * 1024;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SceneError {
    Invalid,
    TooLarge,
    UnavailableFont,
    UnavailableGlyph,
    Rasterize,
    Encode,
}

impl From<OutlineError> for SceneError {
    fn from(value: OutlineError) -> Self {
        match value {
            OutlineError::Invalid => Self::Invalid,
            OutlineError::MissingFont => Self::UnavailableFont,
            OutlineError::MissingGlyph => Self::UnavailableGlyph,
            OutlineError::TooLarge => Self::TooLarge,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum ExportFormat {
    Svg,
    Png,
}

/// Only accepts the in-process graph snapshot, not arbitrary SVG or paths.
pub(crate) fn render_viewport_export(
    view: &GraphView,
    palette: GraphPalette,
    decorations: &GraphDecorations,
    size: [f32; 2],
    format: ExportFormat,
) -> Result<Vec<u8>, SceneError> {
    let svg = viewport_svg(view, palette, decorations, size)?;
    if format == ExportFormat::Svg {
        return Ok(svg.into_bytes());
    }
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default())
        .map_err(|_| SceneError::Rasterize)?;
    let dimensions = tree.size().to_int_size();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(dimensions.width(), dimensions.height())
        .ok_or(SceneError::TooLarge)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    let bytes = pixmap.encode_png().map_err(|_| SceneError::Encode)?;
    if bytes.len() > MAX_PNG_BYTES {
        return Err(SceneError::TooLarge);
    }
    Ok(bytes)
}

fn coordinate(value: f32) -> bool {
    value.is_finite() && value.abs() <= MAX_COORDINATE
}
fn color(out: &mut String, attribute: &str, ink: Color) {
    let rgba = ink.hex();
    let _ = write!(
        out,
        " {attribute}=\"{}\" {attribute}-opacity=\"{:.3}\"",
        &rgba[..7],
        ink.a
    );
}

fn rect(out: &mut String, r: [f32; 4], radius: f32, fill: Color, stroke: Option<(Color, f32)>) {
    let [x, y, w, h] = r;
    let _ = write!(
        out,
        "<rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{w:.2}\" height=\"{h:.2}\" rx=\"{radius}\""
    );
    color(out, "fill", fill);
    if let Some((ink, width)) = stroke {
        color(out, "stroke", ink);
        let _ = write!(out, " stroke-width=\"{width}\"");
    }
    out.push_str("/>");
}
fn draw_paths(
    out: &mut String,
    x: f32,
    y: f32,
    ink: Color,
    shaped: TextPaths,
    end: bool,
) -> Result<(), SceneError> {
    if shaped.paths.is_empty() {
        return Ok(());
    }
    let x = if end { x - shaped.advance } else { x };
    let bytes = shaped.paths.iter().map(String::len).sum::<usize>();
    if out.len().saturating_add(bytes).saturating_add(200) > MAX_BYTES {
        return Err(SceneError::TooLarge);
    }
    let _ = write!(out, "<path transform=\"translate({x:.2} {y:.2})\"");
    color(out, "fill", ink);
    out.push_str(" d=\"");
    for path in shaped.paths {
        out.push_str(&path);
    }
    out.push_str("\"/>");
    Ok(())
}

fn text(
    out: &mut String,
    shaper: &mut ExportOutliner,
    x: f32,
    y: f32,
    ink: Color,
    style: TextStyle,
    value: &str,
    end: bool,
) -> Result<(), SceneError> {
    // The graph paints a single line, even if an identifier contains a newline.
    let normalized: String = line_text(value);
    draw_paths(
        out,
        x,
        y,
        ink,
        shaper.shape(
            &normalized,
            BUNDLED_FONT_FAMILIES.0,
            style.size,
            style.weight,
        )?,
        end,
    )
}
fn line_text(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect()
}
fn path(
    out: &mut String,
    points: &[[f32; 2]],
    kind: &str,
    ink: Color,
    width: f32,
    dash: Option<&super::DashedEdge>,
) {
    let _ = write!(out, "<{kind} points=\"");
    for [x, y] in points {
        let _ = write!(out, "{x:.2},{y:.2} ");
    }
    out.push('"');
    if kind == "polyline" {
        out.push_str(" fill=\"none\"");
        color(out, "stroke", ink);
        if let Some(style) = dash {
            let _ = write!(out, " stroke-dasharray=\"{} {}\"", style.on, style.off);
        }
        let _ = write!(out, " stroke-width=\"{width}\" stroke-linejoin=\"round\"");
    } else {
        color(out, "fill", ink);
    }
    out.push_str("/>");
}
fn scene_valid(view: &GraphView, d: &GraphDecorations, size: [f32; 2]) -> Result<(), SceneError> {
    let [w, h] = size;
    let v = view.viewport;
    let m = d.metrics;
    if view.nodes.len() > MAX_NODES
        || view.edges.len() > MAX_EDGES
        || view.nodes.iter().map(|n| n.columns.len()).sum::<usize>() > MAX_COLUMNS
    {
        return Err(SceneError::TooLarge);
    }
    if ![
        w, h, v.pan_x, v.pan_y, v.zoom, m.width, m.header, m.row, m.footer,
    ]
    .iter()
    .all(|x| coordinate(*x))
        || w <= 0.0
        || h <= 0.0
        || v.zoom <= 0.0
        || m.width <= 0.0
        || m.header <= 0.0
        || m.row <= 0.0
        || m.footer < 0.0
    {
        return Err(SceneError::Invalid);
    }
    if w.ceil() > 2048.0 || h.ceil() > 4096.0 || w.ceil() * h.ceil() > 8_388_608.0 {
        return Err(SceneError::TooLarge);
    }
    for n in &view.nodes {
        if !coordinate(n.position.x) || !coordinate(n.position.y) || !coordinate(n.height_with(m)) {
            return Err(SceneError::Invalid);
        }
        if n.title.len() > TEXT_LIMIT
            || n.summary.as_ref().is_some_and(|s| s.len() > TEXT_LIMIT)
            || n.columns.iter().any(|c| {
                c.label.len() > TEXT_LIMIT || c.kind.as_ref().is_some_and(|x| x.len() > TEXT_LIMIT)
            })
        {
            return Err(SceneError::TooLarge);
        }
    }
    if view
        .edges
        .iter()
        .any(|e| e.label.as_ref().is_some_and(|s| s.len() > TEXT_LIMIT))
    {
        return Err(SceneError::TooLarge);
    }
    if let Some(routes) = &d.edge_routes {
        if routes.len() != view.edges.len()
            || view.edges.iter().any(|edge| !routes.contains_key(&edge.id))
            || routes
                .values()
                .any(|p| p.len() < 2 || p.iter().flatten().any(|v| !coordinate(*v)))
        {
            return Err(SceneError::Invalid);
        }
        if routes.values().map(Vec::len).sum::<usize>() > 32_768 {
            return Err(SceneError::TooLarge);
        }
    }
    Ok(())
}

fn dot(out: &mut String, x: f32, y: f32, r: f32, ink: Color, outline: Color) {
    let _ = write!(
        out,
        "<circle cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"{r}\" stroke-width=\"0.8\""
    );
    color(out, "fill", ink);
    color(out, "stroke", outline);
    out.push_str("/>");
}

/// No asset references, XML provided by an external source, data access or
/// platform file operations are part of this primitive. No canvas shell,
/// minimap or press handlers are exported. Text uses bundled font outlines.
fn viewport_svg(
    view: &GraphView,
    palette: GraphPalette,
    d: &GraphDecorations,
    size: [f32; 2],
) -> Result<String, SceneError> {
    scene_valid(view, d, size)?;
    let mut shaper = ExportOutliner::from_bundled_fonts(APP_FONTS)?;
    let [w, h] = size;
    let v = view.viewport;
    let m = d.metrics;
    let mut out = String::new();
    let _=write!(out,"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {w:.2} {h:.2}\">",
        w.ceil() as u32,h.ceil() as u32);
    // React exports the viewport over a fixed #1a1a2e backing color in both
    // themes. The displayed native graph palette is not modified.
    let export_background = rune::color::hex("#1a1a2e").ok_or(SceneError::Invalid)?;
    rect(&mut out, [0.0, 0.0, w, h], 0.0, export_background, None);
    // A named local clip is generated only by this builder, not by a catalog.
    let _=write!(out,"<defs><clipPath id=\"viewport\"><rect width=\"{w:.2}\" height=\"{h:.2}\"/></clipPath></defs><g clip-path=\"url(#viewport)\"><g transform=\"translate({:.2} {:.2}) scale({:.5})\">",v.pan_x,v.pan_y,v.zoom);
    let card_bounds: Vec<_> = view
        .nodes
        .iter()
        .map(|n| label_placement::Rect(n.position.x, n.position.y, m.width, n.height_with(m)))
        .collect();
    let mut labels = Vec::new();
    let label_style = TextStyle::new(10.0, 400.0);
    let title_style = TextStyle::new(13.0, 600.0);
    let body_style = TextStyle::new(12.0, 500.0);
    for edge in &view.edges {
        let Some(points) = rendered_edge_points(view, edge, d) else {
            continue;
        };
        let dash = d.dashed_edges.get(&edge.id);
        let ink = if edge.selected {
            palette.accent
        } else {
            dash.map(|s| s.color).or(d.edge).unwrap_or(palette.muted)
        };
        path(
            &mut out,
            &points,
            "polyline",
            ink,
            if edge.selected { 2.4 } else { 1.5 },
            dash,
        );
        path(&mut out, &edge_arrow(&points), "polygon", ink, 0.0, None);
        if let Some(label) = edge.label.as_deref() {
            let shaped = shaper.shape(
                &line_text(label),
                BUNDLED_FONT_FAMILIES.0,
                label_style.size,
                label_style.weight,
            )?;
            let width = shaped.advance;
            if let Some(bounds @ label_placement::Rect(x, y, w, h)) =
                label_placement::place_read_only(width, &points, &card_bounds, &labels)
            {
                labels.push(bounds);
                rect(&mut out, [x, y, w, h], 3.0, palette.background, None);
                draw_paths(
                    &mut out,
                    x + 4.0,
                    y + 11.0,
                    d.relationship_label_tone.unwrap_or(palette.text),
                    shaped,
                    false,
                )?;
            }
        }
        if out.len() > MAX_BYTES {
            return Err(SceneError::TooLarge);
        }
    }
    let touched = if d.read_only_ports {
        touched_read_only_ports(view, d)
    } else {
        Default::default()
    };
    for (index, n) in view.nodes.iter().enumerate() {
        let (x, y) = (n.position.x, n.position.y);
        let height = n.height_with(m);
        let search = d.search_tones.get(&n.id).copied();
        let highlight = search == Some(GraphSearchTone::Highlighted);
        if search == Some(GraphSearchTone::Dimmed) {
            out.push_str("<g opacity=\".30\">");
        } else {
            out.push_str("<g>");
        }
        rect(
            &mut out,
            [x, y, m.width, height],
            8.0,
            if highlight {
                palette.card.mix(palette.accent, 0.05)
            } else {
                palette.card
            },
            Some((
                if n.selected || highlight {
                    palette.accent
                } else {
                    d.border.unwrap_or(Color::TRANSPARENT)
                },
                1.0,
            )),
        );
        let _ = write!(out, "<defs><clipPath id=\"card-{index}\">");
        rect(
            &mut out,
            [x + 3.0, y + 2.0, m.width - 6.0, height - 4.0],
            6.0,
            Color::WHITE,
            None,
        );
        let _ = write!(
            out,
            "</clipPath></defs><g clip-path=\"url(#card-{index})\">"
        );
        if let Some(head) = d.heading_fill {
            rect(
                &mut out,
                [x, y, m.width, m.header],
                6.0,
                if highlight {
                    head.mix(palette.accent, 0.15)
                } else {
                    head
                },
                None,
            );
        }
        let pad = if d.collapse.is_some() { 30.0 } else { 8.0 };
        if d.collapse.is_some() && !n.columns.is_empty() {
            let (cx, cy) = (x + 14.0, y + m.header * 0.5);
            let chevron = if n.summary.is_some() {
                [[cx - 2.0, cy - 4.0], [cx + 2.0, cy], [cx - 2.0, cy + 4.0]]
            } else {
                [[cx - 4.0, cy - 2.0], [cx, cy + 2.0], [cx + 4.0, cy - 2.0]]
            };
            path(&mut out, &chevron, "polyline", palette.muted, 1.2, None);
        }
        text(
            &mut out,
            &mut shaper,
            x + pad,
            y + m.header * 0.5 + 4.0,
            if highlight {
                palette.accent
            } else {
                palette.text
            },
            title_style,
            &n.title,
            false,
        )?;
        if d.column_count {
            text(
                &mut out,
                &mut shaper,
                x + m.width - 8.0,
                y + m.header * 0.5 + 4.0,
                palette.muted,
                body_style,
                &n.columns.len().to_string(),
                true,
            )?;
        }
        if let Some(summary) = &n.summary {
            text(
                &mut out,
                &mut shaper,
                x + 8.0,
                y + m.header + m.row * 0.5 + 4.0,
                palette.muted,
                body_style,
                summary,
                false,
            )?;
        } else {
            for (i, c) in n.columns.iter().enumerate() {
                let y = y + m.header + i as f32 * m.row;
                let a = GraphAnchor {
                    node: n.id.clone(),
                    column: Some(c.id.clone()),
                };
                let mut x_text = x + 8.0;
                if let Some(badges) = d.badges.get(&a) {
                    if let Some(last) = badges.last() {
                        rect(
                            &mut out,
                            [x, y, m.width, m.row],
                            0.0,
                            last.color.alpha(0.05),
                            None,
                        );
                    }
                    for b in badges {
                        rect(
                            &mut out,
                            [x_text, y + m.row * 0.5 - 6.0, 17.0, 12.0],
                            3.0,
                            b.color.alpha(0.16),
                            None,
                        );
                        text(
                            &mut out,
                            &mut shaper,
                            x_text + 2.0,
                            y + m.row * 0.5 + 3.0,
                            b.color,
                            TextStyle::new(9.0, 700.0),
                            b.label,
                            false,
                        )?;
                        x_text += 21.0;
                    }
                }
                text(
                    &mut out,
                    &mut shaper,
                    x_text,
                    y + m.row * 0.5 + 4.0,
                    palette.text,
                    body_style,
                    &c.label,
                    false,
                )?;
                if let Some(kind) = &c.kind {
                    text(
                        &mut out,
                        &mut shaper,
                        x + m.width - 8.0,
                        y + m.row * 0.5 + 4.0,
                        palette.muted,
                        body_style,
                        kind,
                        true,
                    )?;
                }
            }
        }
        out.push_str("</g>");
        if d.read_only_ports {
            let ink = d.edge.unwrap_or(palette.accent);
            let outline = palette.card.mix(palette.text, 0.65);
            let center = y + if n.summary.is_some() {
                m.header * 0.5
            } else {
                height * 0.5
            };
            for side in [x, x + m.width] {
                dot(&mut out, side, center, 3.2, ink, outline);
                if n.summary.is_none() {
                    for c in &n.columns {
                        let a = GraphAnchor {
                            node: n.id.clone(),
                            column: Some(c.id.clone()),
                        };
                        if touched.contains(&a) {
                            if let Some(y) = anchor_y(n, &a, m) {
                                dot(&mut out, side, y, 2.9, ink, outline);
                            }
                        }
                    }
                }
            }
        }
        out.push_str("</g>");
        if out.len() > MAX_BYTES {
            return Err(SceneError::TooLarge);
        }
    }
    out.push_str("</g></g></svg>");
    if out.len() > MAX_BYTES {
        Err(SceneError::TooLarge)
    } else {
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph_canvas::{GraphEdge, GraphNode, GraphPoint, GraphViewport};
    #[test]
    fn same_edge_geometry_and_bundled_outlines_for_svg_and_png() {
        let node = |id: &str, x| GraphNode {
            id: id.into(),
            title: "仓库 A<& \" </text><image href='file:///x'>".into(),
            position: GraphPoint { x, y: 24.0 },
            columns: vec![],
            summary: None,
            selected: false,
            removable: false,
        };
        let a = GraphAnchor {
            node: "a".into(),
            column: None,
        };
        let b = GraphAnchor {
            node: "b".into(),
            column: None,
        };
        let view = GraphView {
            owner: 88,
            key_prefix: "er".into(),
            viewport: GraphViewport {
                pan_x: 19.0,
                pan_y: 23.0,
                zoom: 0.7,
            },
            nodes: vec![node("a", 24.0), node("b", 334.0)],
            edges: vec![GraphEdge {
                id: "fk".into(),
                from: a,
                to: b,
                label: None,
                selectable: false,
                selected: false,
            }],
            armed: None,
            link_preview: None,
        };
        let palette = GraphPalette {
            background: Color::WHITE,
            card: Color::WHITE,
            text: Color::BLACK,
            muted: Color::BLACK,
            accent: Color::BLACK,
        };
        let d = GraphDecorations::default();
        let svg = viewport_svg(&view, palette, &d, [639.0, 464.0]).unwrap();
        assert!(svg.contains("translate(19.00 23.00) scale(0.70000)"));
        let points = rendered_edge_points(&view, &view.edges[0], &d).unwrap();
        assert!(svg.contains(&format!("{:.2},{:.2} ", points[0][0], points[0][1])));
        assert!(
            svg.contains("<path transform") && !svg.contains("<text") && !svg.contains("href=")
        );
        let png =
            render_viewport_export(&view, palette, &d, [639.0, 464.0], ExportFormat::Png).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[16..20], &639_u32.to_be_bytes());
        assert_eq!(&png[20..24], &464_u32.to_be_bytes());
        let rendered = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
        let background = rendered.pixel(0, 0).unwrap();
        assert_eq!(
            (
                background.red(),
                background.green(),
                background.blue(),
                background.alpha()
            ),
            (26, 26, 46, 255)
        );
        assert!(svg.contains("fill=\"#1a1a2e\""));
        // This crop is inside the first card header and excludes the FK stroke.
        let dark_in_title = (44..54)
            .flat_map(|y| (43..90).map(move |x| (x, y)))
            .any(|(x, y)| {
                rendered
                    .pixel(x, y)
                    .is_some_and(|p| p.red() < 127 && p.alpha() != 0)
            });
        assert!(dark_in_title, "text paths must rasterize, not just the FK");
        let bytes =
            render_viewport_export(&view, palette, &d, [639.0, 464.0], ExportFormat::Svg).unwrap();
        assert_eq!(svg.as_bytes(), bytes.as_slice());
        assert!(!svg.contains("<image") && !svg.contains("<script"));
        let mut inferred = d.clone();
        inferred.dashed_edges.insert(
            "fk".into(),
            crate::graph_canvas::DashedEdge {
                color: Color::BLACK,
                on: 4.0,
                off: 3.0,
            },
        );
        let inferred_svg = viewport_svg(&view, palette, &inferred, [639.0, 464.0]).unwrap();
        assert!(inferred_svg.contains("stroke-dasharray=\"4 3\""));
        assert!(!svg.contains("stroke-dasharray"));
        let inferred_png =
            render_viewport_export(&view, palette, &inferred, [639.0, 464.0], ExportFormat::Png)
                .unwrap();
        assert_ne!(
            inferred_png, png,
            "inferred lines must remain distinguishable in the raster export"
        );
        assert_eq!(
            viewport_svg(&view, palette, &d, [3_000.0, 480.0]),
            Err(SceneError::TooLarge)
        );
        assert_eq!(
            viewport_svg(&view, palette, &d, [f32::NAN, 480.0]),
            Err(SceneError::Invalid)
        );
    }
}
