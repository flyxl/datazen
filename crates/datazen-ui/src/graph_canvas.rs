//! Shared native graph canvas: view model, geometry and gestures, with no SQL or database policy.
use crate::ui::layout::Flexible;
use crate::ui::typography::styled_text;
use rune::{canvas, col, row, text, tok::type_, Color, El, Phase, Shape, Tx};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

mod dashed_edge;
mod geometry;
mod interaction;
pub use interaction::{GraphAction, GraphDrag, GraphEvent, GraphInteraction};
mod label_placement;
pub use dashed_edge::DashedEdge;
pub(crate) use geometry::graph_anchor_offset;
use geometry::{anchor_y, edge_arrow};
pub use geometry::{edge_points, edge_points_with};
#[cfg(not(target_arch = "wasm32"))]
mod export_text_outline;
mod minimap;
mod node_render;
mod viewport;
pub use viewport::{GraphViewport, GraphViewportPolicy};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod svg_scene;

pub const CARD_WIDTH: f32 = 200.0;
const HEADER: f32 = 29.0;
const ROW: f32 = 19.0;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphMetrics {
    pub width: f32,
    pub header: f32,
    pub row: f32,
    pub footer: f32,
}
impl Default for GraphMetrics {
    fn default() -> Self {
        Self {
            width: CARD_WIDTH,
            header: HEADER,
            row: ROW,
            footer: 7.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GraphPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphColumn {
    pub id: String,
    pub label: String,
    pub kind: Option<String>,
    pub checked: Option<bool>,
    pub linkable: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct GraphNode {
    pub id: String,
    pub title: String,
    pub position: GraphPoint,
    pub columns: Vec<GraphColumn>,
    pub summary: Option<String>,
    pub selected: bool,
    pub removable: bool,
}
impl GraphNode {
    pub fn height(&self) -> f32 {
        self.height_with(GraphMetrics::default())
    }
    pub fn height_with(&self, metrics: GraphMetrics) -> f32 {
        metrics.header
            + metrics.row
                * (if self.summary.is_some() {
                    1
                } else {
                    self.columns.len()
                }) as f32
            + metrics.footer
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GraphAnchor {
    pub node: String,
    pub column: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphEdge {
    pub id: String,
    pub from: GraphAnchor,
    pub to: GraphAnchor,
    pub label: Option<String>,
    pub selectable: bool,
    pub selected: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct GraphView {
    pub owner: u64,
    pub key_prefix: String,
    pub viewport: GraphViewport,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub armed: Option<GraphAnchor>,
    /// Noninteractive temporary line, already expressed in unscaled canvas points.
    pub link_preview: Option<GraphLinkPreview>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphLinkPreview {
    pub source: GraphAnchor,
    pub start: GraphPoint,
    pub end: GraphPoint,
}
#[derive(Clone, Copy)]
pub struct GraphPalette {
    pub background: Color,
    pub card: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
}
/// Optional presentation carried by the shared canvas, with no ER/SQL types.
#[derive(Clone, Default)]
pub struct GraphDecorations {
    pub metrics: GraphMetrics,
    pub viewport_policy: GraphViewportPolicy,
    pub heading_fill: Option<Color>,
    pub border: Option<Color>,
    pub edge: Option<Color>,
    pub dashed_edges: HashMap<String, DashedEdge>,
    pub badges: HashMap<GraphAnchor, Vec<GraphBadge>>,
    pub column_count: bool,
    pub read_only_ports: bool,
    pub relationship_label_tone: Option<Color>,
    pub relation_caption_help: HashMap<String, String>,
    /// Mounted routed scene. A missing edge in a present route map must not
    /// substitute a legacy canvas path. None retains other graph consumers.
    pub edge_routes: Option<Rc<HashMap<String, Vec<[f32; 2]>>>>,
    pub collapse: Option<GraphCollapseStyle>,
    /// Paint only: do not repack the graph or remove selectable nodes/edges.
    pub search_tones: HashMap<String, GraphSearchTone>,
    pub header_accessory: Option<GraphHeaderAccessory>,
    /// Opt in to a distinct primary click, never an ordinary press or drag.
    pub primary_node_click: bool,
    /// Size from the canvas's actual last draw; omitted for consumers without viewport decoration.
    pub viewport_size: Option<[f32; 2]>,
    pub dots: Option<Color>,
    pub minimap: Option<GraphMinimapStyle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphSearchTone {
    Dimmed,
    Highlighted,
}

#[derive(Clone)]
pub struct GraphCollapseStyle {
    pub expand: String,
    pub collapse: String,
}

#[derive(Clone)]
pub struct GraphMinimapStyle {
    pub label: String,
    pub background: Color,
    pub nodes: Color,
    pub viewport: Color,
}

#[derive(Clone, Copy)]
pub struct GraphBadge {
    pub label: &'static str,
    pub color: Color,
}

pub type GraphEventHandler<S> = Rc<dyn Fn(&mut S, GraphEvent, &mut Tx)>;
pub type GraphDecorator = Rc<dyn Fn(&str, El) -> El>;
/// Returns an already-bound Rune child for the exact, opaque graph node ID.
/// The optional slot gives no access to graph state or another owner's input.
pub type GraphHeaderAccessory = Rc<dyn Fn(&str) -> Option<El>>;
pub struct GraphPort<S: 'static> {
    pub event: GraphEventHandler<S>,
    pub decorate_node: Option<GraphDecorator>,
}

fn rendered_edge_points(
    view: &GraphView,
    edge: &GraphEdge,
    decor: &GraphDecorations,
) -> Option<Vec<[f32; 2]>> {
    match &decor.edge_routes {
        Some(routes) => routes.get(&edge.id).filter(|p| p.len() >= 2).cloned(),
        None => edge_points_with(view, edge, decor.metrics),
    }
}
fn touched_read_only_ports<'a>(
    view: &'a GraphView,
    decor: &GraphDecorations,
) -> HashSet<&'a GraphAnchor> {
    view.edges
        .iter()
        .filter(|edge| rendered_edge_points(view, edge, decor).is_some())
        .flat_map(|edge| [&edge.from, &edge.to])
        .collect()
}

fn phase(d: &rune::Drag) -> GraphDrag {
    if d.cancelled() {
        return GraphDrag::Cancel;
    }
    match d.phase {
        Phase::Down => GraphDrag::Begin,
        Phase::Move => GraphDrag::Move,
        Phase::Up => GraphDrag::End,
    }
}
fn emit<S: 'static>(
    h: &GraphEventHandler<S>,
    s: &mut S,
    tx: &mut Tx,
    owner: u64,
    action: GraphAction,
) {
    h(s, GraphEvent { owner, action }, tx);
}
// Background geometry is screen-capped and follows the real graph camera.
fn dotted_background(color: Color, size: [f32; 2], view: GraphViewport) -> Option<Shape> {
    let [w, h] = size;
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 || !view.zoom.is_finite() {
        return None;
    }
    let step = (20.0 * view.zoom).max(12.0).max((w * h / 4096.0).sqrt());
    let mut dots = Shape::new();
    for y in 0..=((h / step).min(128.0) as usize) {
        for x in 0..=((w / step).min(192.0) as usize) {
            let [a, b] = [
                x as f32 * step + view.pan_x.rem_euclid(step),
                y as f32 * step + view.pan_y.rem_euclid(step),
            ];
            dots = dots.fill(
                vec![[a, b - 0.75], [a + 0.75, b], [a, b + 0.75], [a - 0.75, b]],
                color,
            );
        }
    }
    Some(dots)
}

fn minimap_dock_size(policy: GraphViewportPolicy, [w, h]: [f32; 2]) -> Option<[f32; 2]> {
    if !w.is_finite() || !h.is_finite() {
        return None;
    }
    if policy == GraphViewportPolicy::Standard {
        return (w >= 390.0 && h >= 255.0)
            .then_some([200.0_f32.min(w * 0.33), 150.0_f32.min(h * 0.35)]);
    }
    // Keep the mounted ER minimap usable at the width where the generic
    // presentation hides it. Reserve the left controls and a canvas slice.
    let width = 200.0_f32.min(w - 56.0);
    let height = 150.0_f32.min(h * 0.35);
    (width >= 48.0 && height >= 36.0).then_some([width, height])
}

fn render_minimap<S: 'static>(
    view: &GraphView,
    style: &GraphMinimapStyle,
    metrics: GraphMetrics,
    viewport_size: [f32; 2],
    policy: GraphViewportPolicy,
    event: GraphEventHandler<S>,
    search_tones: &HashMap<String, GraphSearchTone>,
) -> Option<El> {
    let size = minimap_dock_size(policy, viewport_size)?;
    let map = minimap::Minimap::new(&view.nodes, metrics, size)?;
    let rect_points =
        |[x, y, w, h]: [f32; 4]| vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]];
    let mut shape = Shape::new();
    for n in &view.nodes {
        let [x, y] = map.project([n.position.x, n.position.y]);
        let [w, h] = [
            metrics.width * map.scale,
            n.height_with(metrics) * map.scale,
        ];
        // During search, the minimap accents matches only. With no
        // query the ordinary owned selection receives the accent again.
        let accent = search_tones
            .get(&n.id)
            .map_or(n.selected, |tone| *tone == GraphSearchTone::Highlighted);
        let tone = if accent { style.viewport } else { style.nodes };
        shape = shape.fill(vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]], tone);
    }
    if let Some(rect) = map.rectangle(view.viewport, viewport_size) {
        shape = shape.stroke(rect_points(rect), 1.0, style.viewport);
    }
    let owner = view.owner;
    let viewport = view.viewport;
    let wheel = event.clone();
    Some(
        col()
            .key(format!("{}-minimap", view.key_prefix))
            .label(style.label.clone())
            .pin(None, None, Some(12.0), Some(12.0))
            .size(size[0], size[1])
            .radius(6.0)
            .fill(style.background)
            .border(1.0, style.nodes)
            .clip_soft(0.0)
            .child(canvas(shape).w_full().h_full().a11y_hidden())
            .on_drag(move |s, d, tx| {
                emit(
                    &event,
                    s,
                    tx,
                    owner,
                    GraphAction::DragMinimap {
                        initial: viewport,
                        target: map.center([d.x, d.y], viewport_size, viewport.zoom, policy),
                        phase: phase(d),
                    },
                )
            })
            .on_wheel(move |s, e, tx| {
                let zoom = viewport.zoom * (-e.dy * 0.003).exp();
                if let Some(viewport) = map.center([e.x, e.y], viewport_size, zoom, policy) {
                    emit(&wheel, s, tx, owner, GraphAction::Viewport { viewport });
                    true
                } else {
                    false
                }
            }),
    )
}

/// This same Rune element tree serves mounted ER and Query Builder.
pub fn render_graph<S: 'static>(view: &GraphView, palette: GraphPalette, port: GraphPort<S>) -> El {
    render_decorated_graph(view, palette, port, &GraphDecorations::default())
}

/// Supply display metadata without adding a second canvas or changing its gesture port.
pub fn render_decorated_graph<S: 'static>(
    view: &GraphView,
    palette: GraphPalette,
    port: GraphPort<S>,
    decor: &GraphDecorations,
) -> El {
    let owner = view.owner;
    let viewport = view.viewport;
    let prefix = &view.key_prefix;
    let m = decor.metrics;
    let policy = decor.viewport_policy;
    let available: Rc<[GraphAnchor]> = view
        .nodes
        .iter()
        .filter(|n| n.summary.is_none())
        .flat_map(|node| {
            node.columns
                .iter()
                .filter(|column| column.linkable)
                .map(move |column| GraphAnchor {
                    node: node.id.clone(),
                    column: Some(column.id.clone()),
                })
        })
        .collect::<Vec<_>>()
        .into();
    let mut world = col()
        .key(format!("{prefix}-diagram-world"))
        .absolute(viewport.pan_x, viewport.pan_y)
        .origin(0.0, 0.0)
        .scale(viewport.zoom)
        .w_full()
        .h_full();
    let card_bounds: Vec<_> = view
        .nodes
        .iter()
        .map(|n| label_placement::Rect(n.position.x, n.position.y, m.width, n.height_with(m)))
        .collect();
    let mut chip_bounds = Vec::new();
    let visible_ports = if decor.read_only_ports {
        touched_read_only_ports(view, decor)
    } else {
        HashSet::new()
    };
    for edge in &view.edges {
        let Some(points) = rendered_edge_points(view, edge, decor) else {
            continue;
        };
        let min_x = points.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min) - 8.0;
        let min_y = points.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min) - 8.0;
        let max_x = points
            .iter()
            .map(|p| p[0])
            .fold(f32::NEG_INFINITY, f32::max)
            + 8.0;
        let max_y = points
            .iter()
            .map(|p| p[1])
            .fold(f32::NEG_INFINITY, f32::max)
            + 8.0;
        let style = decor.dashed_edges.get(&edge.id);
        let ink = if edge.selected {
            palette.accent
        } else {
            style
                .map(|s| s.color)
                .or(decor.edge)
                .unwrap_or(palette.muted)
        };
        let local = points
            .iter()
            .map(|p| [p[0] - min_x, p[1] - min_y])
            .collect::<Vec<_>>();
        let width = if edge.selected { 2.4 } else { 1.5 };
        let shape = if let Some(style) = style {
            style.stroke(
                &local,
                width,
                ink,
                viewport,
                [min_x, min_y],
                decor.viewport_size,
            )
        } else {
            Shape::new().stroke(local, width, ink)
        };
        let shape = shape.fill(
            edge_arrow(&points)
                .into_iter()
                .map(|[x, y]| [x - min_x, y - min_y])
                .collect::<Vec<_>>(),
            ink,
        );
        let caption_help = decor.relation_caption_help.get(&edge.id);
        let mut path = canvas(shape)
            .key(format!("{prefix}-edge-{}", edge.id))
            .absolute(min_x, min_y)
            .size(max_x - min_x, max_y - min_y)
            .a11y_hidden();
        if !edge.selectable {
            if let Some(help) = caption_help {
                path = path.help(help.clone());
            }
        }
        world = world.child(path);
        if edge.label.is_some() || edge.selectable {
            let label = edge.label.as_deref().unwrap_or(&edge.id);
            let static_tone = decor.relationship_label_tone.filter(|_| !edge.selectable);
            let static_font = rune::tok::TextStyle::new(10.0, 400.0);
            let bounds = if static_tone.is_some() {
                let shaped_width = rune::text::measure(label, &[], static_font, None).0;
                label_placement::place_read_only(shaped_width, &points, &card_bounds, &chip_bounds)
            } else {
                label_placement::place(label, &points, &card_bounds, &chip_bounds)
            };
            let Some(bounds @ label_placement::Rect(x, y, w, h)) = bounds else {
                continue;
            };
            chip_bounds.push(bounds);
            let title = if let Some(tone) = static_tone {
                styled_text(label.to_owned(), static_font, tone)
                    .key(format!("{prefix}-relation-caption-{}", edge.id))
            } else {
                text(label.to_owned())
                    .w(w - 8.0)
                    .truncate()
                    .font(type_::LABEL)
                    .color(palette.text)
            };
            let mut chip = row()
                .absolute(x, y)
                .size(w, h)
                .px(4.0)
                .center_y()
                .radius(3.0)
                .fill(palette.background)
                .child(title);
            if !edge.selectable {
                if let Some(help) = caption_help {
                    chip = chip.help(help.clone());
                }
            }
            if edge.selectable {
                let emit_event = port.event.clone();
                let id = edge.id.clone();
                let key = format!("{prefix}-edge-label-{}", edge.id);
                let select = move |s: &mut S, tx: &mut Tx| {
                    emit(
                        &emit_event,
                        s,
                        tx,
                        owner,
                        GraphAction::SelectEdge { edge: id.clone() },
                    )
                };
                chip = crate::ui::dialog::on_activate(
                    chip.key(key.clone())
                        .role("button")
                        .label(label.to_owned())
                        .help(label.to_owned())
                        .focusable(true)
                        .focus_ring(2.0, 1.0, palette.accent),
                    key,
                    select,
                );
            }
            world = world.child(chip);
        }
    }
    for node in &view.nodes {
        world = world.child(node_render::render_node(
            view, node, palette, &port, decor, &available,
        ));
    }
    if decor.read_only_ports {
        let ink = decor.edge.unwrap_or(palette.accent);
        let outline = palette.card.mix(palette.text, 0.65);
        let dot = |id: &str, slot: &str, side: &str, x: f32, y: f32, r: f32| {
            row()
                .key(format!("{prefix}-port-{id}-{slot}-{side}"))
                .absolute(x - r, y - r)
                .size(r * 2.0, r * 2.0)
                .radius(r)
                .fill(ink)
                .border(0.8, outline)
                .a11y_hidden()
                .opacity(
                    if decor.search_tones.get(id) == Some(&GraphSearchTone::Dimmed) {
                        0.30
                    } else {
                        1.0
                    },
                )
        };
        for n in &view.nodes {
            let id = &n.id;
            let left = n.position.x;
            let right = left + m.width;
            let centre = n.position.y
                + if n.summary.is_some() {
                    m.header * 0.5
                } else {
                    n.height_with(m) * 0.5
                };
            // These are the mirrored node-level fallback marks, like React.
            world = world
                .child(dot(id, "node", "left", left, centre, 3.2))
                .child(dot(id, "node", "right", right, centre, 3.2));
            if n.summary.is_some() {
                continue;
            }
            for (i, c) in n.columns.iter().enumerate() {
                let a = GraphAnchor {
                    node: id.clone(),
                    column: Some(c.id.clone()),
                };
                if !visible_ports.contains(&a) {
                    continue;
                }
                let Some(y) = anchor_y(n, &a, m) else {
                    continue;
                };
                let slot = i.to_string();
                world = world
                    .child(dot(id, &slot, "left", left, y, 2.9))
                    .child(dot(id, &slot, "right", right, y, 2.9));
            }
        }
    }
    let refresh_measure = decor.viewport_size.is_some();
    let mut layers = Vec::new();
    if let (Some(size), Some(color)) = (decor.viewport_size, decor.dots) {
        if let Some(dots) = dotted_background(color, size, viewport) {
            layers.push(
                canvas(dots)
                    .key(format!("{prefix}-dots"))
                    .absolute(0.0, 0.0)
                    .size(size[0], size[1])
                    .a11y_hidden(),
            );
        }
    }
    layers.push(world);
    if let Some(p) = view
        .link_preview
        .as_ref()
        .filter(|p| available.contains(&p.source))
    {
        let x = p.start.x.min(p.end.x) - 3.0;
        let y = p.start.y.min(p.end.y) - 3.0;
        let shape = Shape::new().stroke(
            vec![[p.start.x - x, p.start.y - y], [p.end.x - x, p.end.y - y]],
            2.0,
            palette.accent,
        );
        layers.push(
            canvas(shape)
                .key(format!("{prefix}-link-preview"))
                .a11y_hidden()
                .absolute(x, y)
                .size(
                    (p.start.x - p.end.x).abs() + 6.0,
                    (p.start.y - p.end.y).abs() + 6.0,
                ),
        );
    }
    if let (Some(size), Some(style)) = (decor.viewport_size, decor.minimap.as_ref()) {
        layers.extend(render_minimap(
            view,
            style,
            m,
            size,
            policy,
            port.event.clone(),
            &decor.search_tones,
        ));
    }
    let pan = port.event.clone();
    let measure = port.event.clone();
    let wheel = port.event.clone();
    let pinch = port.event.clone();
    let root = crate::ui::layout::full_column(format!("{prefix}-canvas"))
        .h_full()
        .clip_soft(0.0)
        .fill(palette.background)
        .on_drag(move |s, d, tx| {
            emit(
                &pan,
                s,
                tx,
                owner,
                GraphAction::DragViewport {
                    viewport,
                    phase: phase(d),
                    delta: GraphPoint { x: d.dx, y: d.dy },
                    point: [d.x, d.y],
                },
            )
        })
        .on_drawn_layout_tx(move |s, rect, tx| {
            emit(&measure, s, tx, owner, GraphAction::MeasureCanvas { rect });
            if !refresh_measure {
                tx.live_only();
            }
        })
        .on_wheel(move |s, e, tx| {
            let adjusted = policy.wheel(
                viewport,
                e.mods.cmd || e.mods.ctrl,
                [e.dx, e.dy],
                [e.x, e.y],
            );
            emit(
                &wheel,
                s,
                tx,
                owner,
                GraphAction::Viewport { viewport: adjusted },
            );
            true
        })
        .on_magnify(move |s, e, tx| {
            emit(
                &pinch,
                s,
                tx,
                owner,
                GraphAction::Viewport {
                    viewport: viewport.zoom_for(policy, 1.0 + e.delta, e.x, e.y),
                },
            );
            true
        })
        .children(layers);
    if policy == GraphViewportPolicy::EntityRelationship {
        let double = port.event.clone();
        root.on_double_press(move |s: &mut _, tx: &mut rune::Tx| {
            emit(
                &double,
                s,
                tx,
                owner,
                GraphAction::DoublePressViewport { viewport },
            )
        })
    } else {
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn node(id: &str, x: f32, y: f32) -> GraphNode {
        GraphNode {
            id: id.into(),
            title: id.into(),
            position: GraphPoint { x, y },
            summary: None,
            columns: vec![GraphColumn {
                id: "id".into(),
                label: "id".into(),
                kind: None,
                checked: None,
                linkable: true,
            }],
            selected: false,
            removable: false,
        }
    }
    fn anchor(node: &str) -> GraphAnchor {
        GraphAnchor {
            node: node.into(),
            column: Some("id".into()),
        }
    }
    #[test]
    fn read_only_relation_ports_are_only_touched_valid_rows() {
        let ports = vec![
            node("a", 0.0, 0.0),
            node("b", 300.0, 100.0),
            node("unused", 300.0, 220.0),
        ];
        let ok = GraphEdge {
            id: "valid".into(),
            from: anchor("a"),
            to: anchor("b"),
            label: None,
            selectable: false,
            selected: false,
        };
        let mut bad = ok.clone();
        bad.id = "hidden".into();
        bad.to.column = Some("not-a-column".into());
        let graph = GraphView {
            owner: 1,
            key_prefix: "er".into(),
            viewport: GraphViewport::default(),
            nodes: ports,
            edges: vec![ok, bad],
            armed: None,
            link_preview: None,
        };
        let visible = touched_read_only_ports(&graph, &GraphDecorations::default());
        assert_eq!(
            visible,
            HashSet::from([&graph.edges[0].from, &graph.edges[0].to])
        );
        assert!(!visible.contains(&anchor("unused")));
    }

    #[test]
    fn er_camera_matches_pinned_fit_padding_and_manual_extrema_without_changing_qb() {
        let er = GraphViewportPolicy::EntityRelationship;
        let standard = GraphViewportPolicy::Standard;
        let metrics = GraphMetrics {
            width: 260.0,
            header: 36.0,
            row: 24.0,
            footer: 2.0,
        };
        let pair = [node("a", 0.0, 0.0), node("b", 370.0, 50.0)];
        let fit = GraphViewport::fit_for(er, [639.0, 464.0], &pair, metrics);
        assert!((fit.zoom - 581.0 / 630.0).abs() < 0.001);
        assert!((fit.pan_x - 29.0).abs() < 1.1);
        let default_fit = GraphViewport::fit_with([639.0, 464.0], &pair, metrics);
        assert!((default_fit.zoom - 591.0 / 630.0).abs() < 0.001);

        let v = GraphViewport::default();
        let at = [450.0, 200.0];
        let low = v.zoom_for(er, 0.01, at[0], at[1]);
        let high = v.zoom_for(er, 99.0, at[0], at[1]);
        assert_eq!((low.zoom, high.zoom), (0.1, 10.0));
        assert_eq!(v.zoom_at(0.01, at[0], at[1]).zoom, 0.3);
        assert_eq!(v.zoom_at(99.0, at[0], at[1]).zoom, 2.0);
        assert!(((at[0] - low.pan_x) / low.zoom - at[0]).abs() < 0.001);
        assert!(((at[1] - high.pan_y) / high.zoom - at[1]).abs() < 0.001);
        assert_eq!(
            GraphViewport::fit_for(er, [10.0, 10.0], &pair, metrics).zoom,
            0.1
        );
        assert_eq!(
            GraphViewport::fit_for(er, [10_000.0, 10_000.0], &pair, metrics).zoom,
            10.0
        );
        // Bare wheel magnifies ER rather than panning; preserve QB behavior.
        assert!(er.wheel(v, false, [0.0, -120.0], at).zoom > 1.0);
        let qb = standard.wheel(v, false, [0.0, -120.0], at);
        assert_eq!(qb.zoom, 1.0);
        assert_eq!(qb.pan_y, 120.0);

        // At 0.1 zoom a 6px pointer drag corresponds to 60 world units.
        let mut route = GraphInteraction::default();
        let event = |phase| GraphEvent {
            owner: 3,
            action: GraphAction::DragNode {
                node: "a".into(),
                position: GraphPoint::default(),
                zoom: low.zoom,
                phase,
                delta: GraphPoint { x: 6.0, y: 0.0 },
            },
        };
        assert!(route.reduce_for(er, 3, event(GraphDrag::Begin)).is_none());
        match route.reduce_for(er, 3, event(GraphDrag::Move)).unwrap() {
            GraphAction::Move { position, .. } => assert!((position.x - 60.0).abs() < 0.01),
            _ => panic!("drag must return a move"),
        }
    }

    #[test]
    fn er_minimap_keeps_narrow_dock_and_uses_its_own_camera_bounds() {
        let er = GraphViewportPolicy::EntityRelationship;
        let standard = GraphViewportPolicy::Standard;
        let viewport = [389.0, 464.0];
        let size = minimap_dock_size(er, viewport).unwrap();
        assert_eq!(size, [200.0, 150.0]);
        assert_eq!(minimap_dock_size(standard, viewport), None);
        assert_eq!(minimap_dock_size(er, [120.0, 240.0]), Some([64.0, 84.0]));
        assert_eq!(minimap_dock_size(er, [75.0, 240.0]), None);
        let map = minimap::Minimap::new(
            &[node("a", 0.0, 0.0), node("b", 300.0, 120.0)],
            GraphMetrics::default(),
            size,
        )
        .unwrap();
        let at = map.project([300.0, 120.0]);
        let out = map.center(at, viewport, 0.001, er).unwrap();
        let inside = map.center(at, viewport, 99.0, er).unwrap();
        assert_eq!((out.zoom, inside.zoom), (0.1, 10.0));
        assert_eq!(map.center(at, viewport, 99.0, standard).unwrap().zoom, 2.0);
        assert!((inside.pan_x - (viewport[0] / 2.0 - 3000.0)).abs() < 0.01);
    }

    #[test]
    fn minimap_tracks_real_cards_and_viewport_and_cancel_restores_camera() {
        let nodes = vec![node("a", 0.0, 0.0), node("b", 300.0, 120.0)];
        let map = minimap::Minimap::new(&nodes, GraphMetrics::default(), [200.0, 150.0]).unwrap();
        let page = [639.0, 464.0];
        let initial = GraphViewport::default();
        let target = map
            .center(
                map.project([300.0, 120.0]),
                page,
                2.0,
                GraphViewportPolicy::Standard,
            )
            .unwrap();
        assert!((target.pan_x - (page[0] / 2.0 - 600.0)).abs() < 0.01);
        assert!((target.pan_y - (page[1] / 2.0 - 240.0)).abs() < 0.01);
        assert_ne!(map.rectangle(initial, page), map.rectangle(target, page));
        assert_eq!(
            map.center([f32::NAN, 0.0], page, 1.0, GraphViewportPolicy::Standard),
            None
        );
        let mut state = GraphInteraction::default();
        let event = |phase| GraphEvent {
            owner: 7,
            action: GraphAction::DragMinimap {
                initial,
                target: Some(target),
                phase,
            },
        };
        assert_eq!(
            state.reduce(7, event(GraphDrag::Begin)),
            Some(GraphAction::Viewport { viewport: target })
        );
        assert_eq!(state.reduce(8, event(GraphDrag::Cancel)), None);
        assert_eq!(
            state.reduce(7, event(GraphDrag::Cancel)),
            Some(GraphAction::Viewport { viewport: initial })
        );
    }

    #[test]
    fn decorated_card_anchor_and_fit_use_the_same_metrics() {
        let m = GraphMetrics {
            width: 260.0,
            header: 36.0,
            row: 24.0,
            footer: 2.0,
        };
        let edge = GraphEdge {
            id: "fk".into(),
            from: anchor("a"),
            to: anchor("b"),
            label: None,
            selectable: false,
            selected: false,
        };
        let graph = GraphView {
            owner: 1,
            key_prefix: "er".into(),
            viewport: GraphViewport::default(),
            nodes: vec![node("a", 0.0, 0.0), node("b", 370.0, 60.0)],
            edges: vec![edge.clone()],
            armed: None,
            link_preview: None,
        };
        let line = edge_points_with(&graph, &edge, m).unwrap();
        assert_eq!(line.first(), Some(&[260.0, 48.0]));
        assert_eq!(line.last(), Some(&[370.0, 108.0]));
        assert_eq!(graph.nodes[0].height_with(m), 62.0);
        let fit = GraphViewport::fit_with([639.0, 464.0], &graph.nodes, m);
        assert!(fit.pan_x >= 23.9);
        assert!((fit.pan_x + 630.0 * fit.zoom) <= 615.1);
        assert_eq!(
            edge_points(&graph, &edge).unwrap()[0],
            [CARD_WIDTH, HEADER + ROW * 0.5]
        );
    }

    #[test]
    fn anchor_geometry_moves_with_card_and_ignores_forged_columns() {
        let edges = vec![GraphEdge {
            id: "edge".into(),
            from: anchor("a"),
            to: anchor("b"),
            label: None,
            selected: false,
            selectable: false,
        }];
        let mut g = GraphView {
            owner: 7,
            key_prefix: "test".into(),
            viewport: GraphViewport::default(),
            nodes: vec![node("a", 5., 2.), node("b", 350., 12.)],
            edges,
            armed: None,
            link_preview: None,
        };
        let old = edge_points(&g, &g.edges[0]).unwrap();
        assert_eq!((old[0], *old.last().unwrap()), ([205., 40.5], [350., 50.5]));
        g.nodes[0].position.y += 80.;
        let moved = edge_points(&g, &g.edges[0]).unwrap();
        assert_eq!(moved[0], [205., 120.5]);
        assert_eq!(moved.last(), old.last());
        g.edges[0].from.column = Some("forged".into());
        assert!(edge_points(&g, &g.edges[0]).is_none());
    }
    #[test]
    fn fit_keeps_both_cards_visible_on_regular_and_narrow_canvases() {
        let nodes = [node("a", 0., 0.), node("b", 550., 280.)];
        for size in [[1000., 600.], [520., 400.]] {
            let v = GraphViewport::fit(size, &nodes);
            for n in &nodes {
                let x = n.position.x * v.zoom + v.pan_x;
                let y = n.position.y * v.zoom + v.pan_y;
                assert!(x >= 0. && y >= 0.);
                assert!(x + CARD_WIDTH * v.zoom <= size[0] && y + n.height() * v.zoom <= size[1]);
            }
        }
    }
    #[test]
    fn old_owner_cannot_move_or_end_current_drag_and_cancel_restores_origin() {
        let mut r = GraphInteraction::default();
        let at = GraphPoint { x: 100., y: 30. };
        let drag = |owner, phase| GraphEvent {
            owner,
            action: GraphAction::DragNode {
                node: "a".into(),
                position: at,
                zoom: 2.,
                phase,
                delta: GraphPoint { x: 40., y: 20. },
            },
        };
        assert_eq!(r.reduce(5, drag(5, GraphDrag::Begin)), None);
        assert_eq!(r.reduce(5, drag(4, GraphDrag::End)), None);
        assert!(r.gesture_active());
        assert_eq!(
            r.reduce(5, drag(5, GraphDrag::Move)),
            Some(GraphAction::Move {
                node: "a".into(),
                position: GraphPoint { x: 120., y: 40. }
            })
        );
        assert_eq!(
            r.reduce(5, drag(5, GraphDrag::Cancel)),
            Some(GraphAction::Move {
                node: "a".into(),
                position: at
            })
        );
        assert!(!r.gesture_active());
    }
    #[test]
    fn only_a_unique_visible_anchor_delivers_a_link_and_keyboard_also_works() {
        let mut graph = GraphInteraction::default();
        let source = anchor("customer");
        let destination = anchor("order");
        let available: Rc<[GraphAnchor]> = vec![source.clone(), destination.clone()].into();
        let event = |action| GraphEvent { owner: 7, action };
        graph.reduce(
            7,
            event(GraphAction::MeasureCanvas {
                rect: [0., 0., 500., 300.],
            }),
        );
        graph.reduce(
            7,
            event(GraphAction::MeasureAnchor {
                anchor: destination.clone(),
                rect: [300., 70., 22., 19.],
            }),
        );
        let drag = |phase, point, distance| {
            event(GraphAction::DragAnchor {
                from: source.clone(),
                phase,
                point,
                distance,
                available: available.clone(),
            })
        };
        graph.reduce(7, drag(GraphDrag::Begin, [10., 20.], 0.));
        assert_eq!(
            graph.reduce(7, drag(GraphDrag::End, [308., 80.], 40.)),
            Some(GraphAction::Link {
                from: source.clone(),
                to: destination.clone(),
            })
        );
        graph.reduce(7, drag(GraphDrag::Begin, [10., 20.], 0.));
        assert_eq!(
            graph.reduce(7, drag(GraphDrag::Cancel, [308., 80.], 40.)),
            None
        );
        graph.reduce(7, drag(GraphDrag::Begin, [10., 20.], 0.));
        assert_eq!(
            graph.reduce(7, drag(GraphDrag::End, [700., 80.], 700.)),
            None
        );
        assert_eq!(
            graph.reduce(
                7,
                event(GraphAction::ActivateAnchor {
                    anchor: source.clone()
                })
            ),
            None
        );
        assert_eq!(
            graph.reduce(
                7,
                event(GraphAction::ActivateAnchor {
                    anchor: destination.clone()
                })
            ),
            Some(GraphAction::Link {
                from: source,
                to: destination
            })
        );
    }

    #[test]
    fn preview_tracks_drawn_pointer_without_committing_and_clears_on_every_terminal_path() {
        let mut g = GraphInteraction::default();
        let source = anchor("from");
        let dest = anchor("to");
        let available: Rc<[GraphAnchor]> = vec![source.clone(), dest.clone()].into();
        let emit = |action| GraphEvent { owner: 4, action };
        let drag = |phase, point, distance| {
            emit(GraphAction::DragAnchor {
                from: source.clone(),
                phase,
                point,
                distance,
                available: available.clone(),
            })
        };
        g.reduce(
            4,
            emit(GraphAction::MeasureCanvas {
                rect: [250., 120., 400., 300.],
            }),
        );
        g.reduce(
            4,
            emit(GraphAction::MeasureAnchor {
                anchor: source.clone(),
                rect: [300., 150., 20., 20.],
            }),
        );
        g.reduce(
            4,
            emit(GraphAction::MeasureAnchor {
                anchor: dest.clone(),
                rect: [620., 230., 20., 20.],
            }),
        );
        g.reduce(4, drag(GraphDrag::Begin, [310., 160.], 0.));
        assert_eq!(g.reduce(4, drag(GraphDrag::Move, [490., 220.], 180.)), None);
        assert_eq!(
            g.link_preview(4),
            Some(GraphLinkPreview {
                source: source.clone(),
                start: GraphPoint { x: 60., y: 40. },
                end: GraphPoint { x: 240., y: 100. }
            })
        );
        assert!(g.link_preview(5).is_none());
        g.reduce(4, drag(GraphDrag::Move, [701., 220.], 391.));
        assert!(g.link_preview(4).is_none(), "out-of-canvas preview clips");
        g.reduce(4, drag(GraphDrag::Move, [490., 220.], 180.));
        assert_eq!(
            g.reduce(4, drag(GraphDrag::Cancel, [490., 220.], 180.)),
            None
        );
        assert!(g.link_preview(4).is_none());
        g.reduce(4, drag(GraphDrag::Begin, [310., 160.], 0.));
        g.reduce(4, drag(GraphDrag::Move, [500., 230.], 190.));
        assert_eq!(g.reduce(4, drag(GraphDrag::End, [500., 230.], 190.)), None);
        assert!(g.link_preview(4).is_none(), "invalid destination cancels");
        g.reduce(4, drag(GraphDrag::Begin, [310., 160.], 0.));
        g.reduce(4, drag(GraphDrag::Move, [630., 240.], 320.));
        assert_eq!(
            g.reduce(4, drag(GraphDrag::End, [630., 240.], 320.)),
            Some(GraphAction::Link {
                from: source,
                to: dest
            })
        );
        assert!(
            g.link_preview(4).is_none(),
            "accepted destination replaces provisional line"
        );
    }
}
