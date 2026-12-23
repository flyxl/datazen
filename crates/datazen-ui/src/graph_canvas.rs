//! Shared native graph canvas: view model, geometry and gestures, with no SQL or database policy.
use rune::{canvas, col, row, text, tok::type_, Color, El, Phase, Shape, Tx};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

mod dashed_edge;
mod label_placement;
pub use dashed_edge::DashedEdge;
#[cfg(not(target_arch = "wasm32"))]
mod export_text_outline;
mod minimap;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod svg_scene;

pub const CARD_WIDTH: f32 = 200.0;
const HEADER: f32 = 29.0;
const ROW: f32 = 19.0;
const MIN_ZOOM: f32 = 0.3;
const MAX_ZOOM: f32 = 2.0;

/// Keep ER's React Flow camera contract separate from every other consumer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphViewportPolicy {
    #[default]
    Standard,
    EntityRelationship,
}
impl GraphViewportPolicy {
    fn limits(self) -> (f32, f32) {
        match self {
            Self::Standard => (MIN_ZOOM, MAX_ZOOM),
            Self::EntityRelationship => (0.1, 10.0),
        }
    }

    fn wheel(
        self,
        viewport: GraphViewport,
        modified: bool,
        delta: [f32; 2],
        at: [f32; 2],
    ) -> GraphViewport {
        if self == Self::EntityRelationship || modified {
            viewport.zoom_for(self, (-delta[1] * 0.003).exp(), at[0], at[1])
        } else {
            GraphViewport {
                pan_x: viewport.pan_x - delta[0],
                pan_y: viewport.pan_y - delta[1],
                ..viewport
            }
        }
    }

    fn fit_padding(self, extent: f32) -> f32 {
        if self == Self::EntityRelationship {
            // XYFlow fitView default padding .1, on each side.
            ((extent - extent / 1.1) * 0.5).floor()
        } else {
            24.0
        }
    }
}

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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphViewport {
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
}

impl Default for GraphViewport {
    fn default() -> Self {
        Self {
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
        }
    }
}
impl GraphViewport {
    pub fn zoom_at(self, factor: f32, x: f32, y: f32) -> Self {
        self.zoom_for(GraphViewportPolicy::Standard, factor, x, y)
    }
    pub fn zoom_for(self, policy: GraphViewportPolicy, factor: f32, x: f32, y: f32) -> Self {
        if !factor.is_finite() || factor <= 0.0 {
            return self;
        }
        let (min, max) = policy.limits();
        let old = self.zoom.clamp(min, max);
        let zoom = (old * factor).clamp(min, max);
        let ratio = zoom / old;
        Self {
            zoom,
            pan_x: x - (x - self.pan_x) * ratio,
            pan_y: y - (y - self.pan_y) * ratio,
        }
    }
    pub fn fit(size: [f32; 2], nodes: &[GraphNode]) -> Self {
        Self::fit_with(size, nodes, GraphMetrics::default())
    }
    pub fn fit_with(size: [f32; 2], nodes: &[GraphNode], metrics: GraphMetrics) -> Self {
        Self::fit_for(GraphViewportPolicy::Standard, size, nodes, metrics)
    }
    pub fn fit_for(
        policy: GraphViewportPolicy,
        size: [f32; 2],
        nodes: &[GraphNode],
        metrics: GraphMetrics,
    ) -> Self {
        Self::fit_bounds(policy, size, nodes, metrics, std::iter::empty())
    }
    pub(crate) fn fit_graph(
        policy: GraphViewportPolicy,
        size: [f32; 2],
        nodes: &[GraphNode],
        metrics: GraphMetrics,
        routes: &HashMap<String, Vec<[f32; 2]>>,
    ) -> Self {
        Self::fit_bounds(
            policy,
            size,
            nodes,
            metrics,
            routes.values().flatten().copied(),
        )
    }
    fn fit_bounds(
        policy: GraphViewportPolicy,
        size: [f32; 2],
        nodes: &[GraphNode],
        metrics: GraphMetrics,
        points: impl Iterator<Item = [f32; 2]>,
    ) -> Self {
        let Some(n) = nodes.first() else {
            return Self::default();
        };
        let (mut l, mut t, mut r, mut b) = (n.position.x, n.position.y, n.position.x, n.position.y);
        for n in nodes {
            l = l.min(n.position.x);
            t = t.min(n.position.y);
            r = r.max(n.position.x + metrics.width);
            b = b.max(n.position.y + n.height_with(metrics));
        }
        for [x, y] in points {
            l = l.min(x);
            t = t.min(y);
            r = r.max(x);
            b = b.max(y);
        }
        let [w, h] = size;
        if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
            return Self::default();
        }
        let [px, py] = [policy.fit_padding(w), policy.fit_padding(h)];
        let (min, max) = policy.limits();
        let zoom = ((w - 2.0 * px).max(1.0) / (r - l).max(1.0))
            .min((h - 2.0 * py).max(1.0) / (b - t).max(1.0))
            .clamp(min, max);
        let mut pan_x = (w - (r + l) * zoom) * 0.5;
        let mut pan_y = (h - (b + t) * zoom) * 0.5;
        if policy == GraphViewportPolicy::EntityRelationship {
            // The reference compensates only for a side whose actual fit
            // padding fell short (normally zero except at the clamp).
            let [left, right, top, bottom] = [
                (l * zoom + pan_x).floor(),
                (w - r * zoom - pan_x).floor(),
                (t * zoom + pan_y).floor(),
                (h - b * zoom - pan_y).floor(),
            ];
            pan_x += (px - left).max(0.0) - (px - right).max(0.0);
            pan_y += (py - top).max(0.0) - (py - bottom).max(0.0);
        }
        Self { zoom, pan_x, pan_y }
    }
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

#[derive(Clone, Debug, PartialEq)]
pub enum GraphAction {
    Select {
        node: String,
    },
    OpenNode {
        node: String,
    },
    ToggleColumn {
        anchor: GraphAnchor,
    },
    RemoveNode {
        node: String,
    },
    ToggleCollapse {
        node: String,
    },
    ActivateAnchor {
        anchor: GraphAnchor,
    },
    SelectEdge {
        edge: String,
    },
    Link {
        from: GraphAnchor,
        to: GraphAnchor,
    },
    Move {
        node: String,
        position: GraphPoint,
    },
    Viewport {
        viewport: GraphViewport,
    },
    Measure {
        size: [f32; 2],
    },
    MeasureCanvas {
        rect: [f32; 4],
    },
    MeasureAnchor {
        anchor: GraphAnchor,
        rect: [f32; 4],
    },
    DragAnchor {
        from: GraphAnchor,
        phase: GraphDrag,
        point: [f32; 2],
        distance: f32,
        available: Rc<[GraphAnchor]>,
    },
    DragNode {
        node: String,
        position: GraphPoint,
        zoom: f32,
        phase: GraphDrag,
        delta: GraphPoint,
    },
    DragViewport {
        viewport: GraphViewport,
        phase: GraphDrag,
        delta: GraphPoint,
        point: [f32; 2],
    },
    DoublePressViewport {
        viewport: GraphViewport,
    },
    DragMinimap {
        initial: GraphViewport,
        target: Option<GraphViewport>,
        phase: GraphDrag,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphDrag {
    Begin,
    Move,
    End,
    Cancel,
}
#[derive(Clone, Debug, PartialEq)]
pub struct GraphEvent {
    pub owner: u64,
    pub action: GraphAction,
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

#[derive(Default)]
pub struct GraphInteraction {
    owner: Option<u64>,
    size: [f32; 2],
    canvas: [f32; 4],
    anchors: HashMap<GraphAnchor, [f32; 4]>,
    drag: Option<DragOrigin>,
    pub armed: Option<GraphAnchor>,
    link_preview: Option<GraphLinkPreview>,
    canvas_click_release: Option<[f32; 2]>,
}
enum DragOrigin {
    Node(String, GraphPoint, f32),
    Viewport(GraphViewport),
    Minimap(GraphViewport),
    Anchor(GraphAnchor),
}
impl GraphInteraction {
    pub fn size(&self) -> [f32; 2] {
        self.size
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn gesture_active(&self) -> bool {
        self.drag.is_some()
    }
    // Renderers must use their currently mounted business owner here.
    pub fn link_preview(&self, owner: u64) -> Option<GraphLinkPreview> {
        (self.owner == Some(owner))
            .then(|| self.link_preview.clone())
            .flatten()
    }
    pub fn fit(&self, nodes: &[GraphNode]) -> GraphViewport {
        GraphViewport::fit(self.size, nodes)
    }
    /// Refuse stale gestures; the consumer supplies the current owner, not the captured owner.
    pub fn reduce(&mut self, current: u64, event: GraphEvent) -> Option<GraphAction> {
        self.reduce_for(GraphViewportPolicy::Standard, current, event)
    }
    pub fn reduce_for(
        &mut self,
        policy: GraphViewportPolicy,
        current: u64,
        event: GraphEvent,
    ) -> Option<GraphAction> {
        if event.owner != current {
            return None;
        }
        if self.owner != Some(current) {
            self.reset();
            self.owner = Some(current);
        }
        match event.action {
            GraphAction::Measure { size } => {
                self.size = size;
                None
            }
            GraphAction::MeasureCanvas { rect } => {
                if self.canvas != rect {
                    self.link_preview = None;
                }
                self.canvas = rect;
                self.size = [rect[2], rect[3]];
                None
            }
            GraphAction::MeasureAnchor { anchor, rect } => {
                self.anchors.insert(anchor, rect);
                None
            }
            GraphAction::DragAnchor {
                from,
                phase,
                point,
                distance,
                available,
            } => match phase {
                GraphDrag::Begin => {
                    self.link_preview = None;
                    self.drag = Some(DragOrigin::Anchor(from));
                    None
                }
                GraphDrag::Move => {
                    if !matches!(&self.drag,Some(DragOrigin::Anchor(active)) if *active==from) {
                        return None;
                    }
                    self.link_preview = if distance >= 4.0 && available.contains(&from) {
                        self.anchors
                            .get(&from)
                            .and_then(|rect| project_link_preview(from, *rect, self.canvas, point))
                    } else {
                        None
                    };
                    None
                }
                GraphDrag::End | GraphDrag::Cancel => {
                    if !matches!(&self.drag,Some(DragOrigin::Anchor(active))if *active==from) {
                        return None;
                    }
                    self.drag = None;
                    self.link_preview = None;
                    if phase == GraphDrag::Cancel || distance < 4.0 || !contains(self.canvas, point)
                    {
                        return None;
                    }
                    let mut hits = available.iter().filter(|anchor| {
                        **anchor != from
                            && self
                                .anchors
                                .get(*anchor)
                                .is_some_and(|rect| contains(*rect, point))
                    });
                    let to = hits.next()?.clone();
                    if hits.next().is_some() {
                        return None;
                    }
                    self.armed = None;
                    Some(GraphAction::Link { from, to })
                }
            },
            GraphAction::ActivateAnchor { anchor } => match self.armed.take() {
                Some(from) if from != anchor => Some(GraphAction::Link { from, to: anchor }),
                Some(_) => None,
                None => {
                    self.armed = Some(anchor);
                    None
                }
            },
            GraphAction::DragNode {
                node,
                position,
                zoom,
                phase,
                delta,
            } => match phase {
                GraphDrag::Begin => {
                    self.link_preview = None;
                    self.drag = Some(DragOrigin::Node(node, position, zoom));
                    None
                }
                GraphDrag::End => {
                    if matches!(&self.drag, Some(DragOrigin::Node(id,_,_)) if *id==node) {
                        self.drag = None;
                    }
                    None
                }
                phase => {
                    let Some(DragOrigin::Node(id, origin, z)) = &self.drag else {
                        return None;
                    };
                    if *id != node {
                        return None;
                    }
                    let scale = z.max(policy.limits().0);
                    let position = if phase == GraphDrag::Cancel {
                        *origin
                    } else {
                        GraphPoint {
                            x: origin.x + delta.x / scale,
                            y: origin.y + delta.y / scale,
                        }
                    };
                    if phase == GraphDrag::Cancel {
                        self.drag = None;
                    }
                    Some(GraphAction::Move { node, position })
                }
            },
            GraphAction::DragViewport {
                viewport,
                phase,
                delta,
                point,
            } => match phase {
                GraphDrag::Begin => {
                    self.link_preview = None;
                    self.canvas_click_release = None;
                    self.drag = Some(DragOrigin::Viewport(viewport));
                    None
                }
                GraphDrag::End => {
                    if matches!(&self.drag, Some(DragOrigin::Viewport(_))) {
                        self.drag = None;
                        // Rune dispatches same-target Drag Up immediately before
                        // an actual primary, non-moving DoublePress. Retain only
                        // that releasable local point; a canvas drag never pairs.
                        self.canvas_click_release = (policy
                            == GraphViewportPolicy::EntityRelationship
                            && delta.x.hypot(delta.y) <= 4.0
                            && point.iter().all(|v| v.is_finite())
                            && point[0] >= 0.0
                            && point[0] < self.size[0]
                            && point[1] >= 0.0
                            && point[1] < self.size[1])
                            .then_some(point);
                    }
                    None
                }
                phase => {
                    let Some(DragOrigin::Viewport(origin)) = self.drag.as_ref() else {
                        return None;
                    };
                    let mut viewport = *origin;
                    if phase != GraphDrag::Cancel {
                        viewport.pan_x += delta.x;
                        viewport.pan_y += delta.y;
                    } else {
                        self.drag = None;
                    }
                    Some(GraphAction::Viewport { viewport })
                }
            },
            GraphAction::DoublePressViewport { viewport }
                if policy == GraphViewportPolicy::EntityRelationship =>
            {
                let [x, y] = self.canvas_click_release.take()?;
                Some(GraphAction::Viewport {
                    viewport: viewport.zoom_for(policy, 2.0, x, y),
                })
            }
            GraphAction::DragMinimap {
                initial,
                target,
                phase,
            } => match phase {
                GraphDrag::Begin => {
                    self.link_preview = None;
                    self.drag = Some(DragOrigin::Minimap(initial));
                    target.map(|viewport| GraphAction::Viewport { viewport })
                }
                _ => {
                    let Some(DragOrigin::Minimap(original)) = self.drag else {
                        return None;
                    };
                    if matches!(phase, GraphDrag::End | GraphDrag::Cancel) {
                        self.drag = None;
                    }
                    let next = if phase == GraphDrag::Cancel {
                        Some(original)
                    } else {
                        target
                    };
                    next.map(|viewport| GraphAction::Viewport { viewport })
                }
            },
            action @ GraphAction::Viewport { .. } => {
                self.link_preview = None;
                Some(action)
            }
            action => Some(action),
        }
    }
}

fn contains([x, y, w, h]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    w > 0.0 && h > 0.0 && px >= x && px <= x + w && py >= y && py <= y + h
}

fn project_link_preview(
    source: GraphAnchor,
    [sx, sy, sw, sh]: [f32; 4],
    canvas: [f32; 4],
    point: [f32; 2],
) -> Option<GraphLinkPreview> {
    let centre = [sx + sw * 0.5, sy + sh * 0.5];
    if !contains([sx, sy, sw, sh], centre) || !contains(canvas, centre) || !contains(canvas, point)
    {
        return None;
    }
    Some(GraphLinkPreview {
        source,
        start: GraphPoint {
            x: centre[0] - canvas[0],
            y: centre[1] - canvas[1],
        },
        end: GraphPoint {
            x: point[0] - canvas[0],
            y: point[1] - canvas[1],
        },
    })
}

pub fn edge_points(view: &GraphView, edge: &GraphEdge) -> Option<Vec<[f32; 2]>> {
    edge_points_with(view, edge, GraphMetrics::default())
}

pub fn edge_points_with(
    view: &GraphView,
    edge: &GraphEdge,
    metrics: GraphMetrics,
) -> Option<Vec<[f32; 2]>> {
    let from = unique_node(view, &edge.from.node)?;
    let to = unique_node(view, &edge.to.node)?;
    let ay = anchor_y(from, &edge.from, metrics)?;
    let by = anchor_y(to, &edge.to, metrics)?;
    if from.id == to.id {
        let x = from.position.x + metrics.width;
        let y = if (by - ay).abs() < 1.0 { by + 8.0 } else { by };
        return Some(vec![[x, ay], [x + 25.0, ay], [x + 25.0, y], [x, y]]);
    }
    let forward = from.position.x <= to.position.x;
    let (a, b) = if forward {
        (from.position.x + metrics.width, to.position.x)
    } else {
        (from.position.x, to.position.x + metrics.width)
    };
    let sign = if forward { 1.0 } else { -1.0 };
    if (b - a) * sign >= 28.0 {
        let mid = (a + b) * 0.5;
        return Some(vec![[a, ay], [mid, ay], [mid, by], [b, by]]);
    }
    let y = from.position.y.min(to.position.y) - 16.0;
    Some(vec![
        [a, ay],
        [a + sign * 12.0, ay],
        [a + sign * 12.0, y],
        [b - sign * 12.0, y],
        [b - sign * 12.0, by],
        [b, by],
    ])
}
fn edge_arrow(points: &[[f32; 2]]) -> [[f32; 2]; 3] {
    let [x, y] = points[points.len() - 1];
    let [px, py] = points[points.len() - 2];
    let [dx, dy] = [x - px, y - py];
    let length = dx.hypot(dy).max(f32::EPSILON);
    let [ux, uy] = [dx / length, dy / length];
    let [bx, by] = [x - ux * 7.0, y - uy * 7.0];
    [
        [x, y],
        [bx - uy * 3.5, by + ux * 3.5],
        [bx + uy * 3.5, by - ux * 3.5],
    ]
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

fn unique_node<'a>(view: &'a GraphView, id: &str) -> Option<&'a GraphNode> {
    let mut iter = view.nodes.iter().filter(|n| n.id == id);
    let found = iter.next()?;
    iter.next().is_none().then_some(found)
}
fn anchor_y(node: &GraphNode, anchor: &GraphAnchor, metrics: GraphMetrics) -> Option<f32> {
    Some(node.position.y + graph_anchor_offset(node, anchor, metrics)?)
}

pub(crate) fn graph_anchor_offset(
    node: &GraphNode,
    anchor: &GraphAnchor,
    metrics: GraphMetrics,
) -> Option<f32> {
    let y = if let Some(name) = &anchor.column {
        let mut rows = node
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| &c.id == name);
        let (i, _) = rows.next()?;
        if rows.next().is_some() {
            return None;
        }
        if node.summary.is_some() {
            metrics.header * 0.5
        } else {
            metrics.header + metrics.row * (i as f32 + 0.5)
        }
    } else {
        metrics.header * 0.5
    };
    Some(y)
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
                text(label.to_owned())
                    .key(format!("{prefix}-relation-caption-{}", edge.id))
                    .font(static_font)
                    .color(tone)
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
                chip = crate::ui::dialog::focused_enter(
                    chip.key(key.clone())
                        .role("button")
                        .label(label.to_owned())
                        .help(label.to_owned())
                        .focusable(true)
                        .focus_ring(2.0, 1.0, palette.accent)
                        .on_press_tx(select.clone()),
                    key,
                    select,
                );
            }
            world = world.child(chip);
        }
    }
    for n in &view.nodes {
        let id = n.id.clone();
        let select = id.clone();
        let h = port.event.clone();
        let search = decor.search_tones.get(&id).copied();
        let highlighted = search == Some(GraphSearchTone::Highlighted);
        let head_ink = if highlighted {
            palette.accent
        } else {
            palette.text
        };
        let accessory = decor
            .header_accessory
            .as_ref()
            .filter(|_| unique_node(view, &id).is_some())
            .and_then(|make| make(&id));
        let has_accessory = accessory.is_some();
        let drag_handler = port.event.clone();
        let pos = n.position;
        let drag_id = id.clone();
        let primary_node_click = decor.primary_node_click && !has_accessory;
        let drag = move |s: &mut S, d: &mut rune::Drag, tx: &mut Tx| {
            let phase = phase(d);
            emit(
                &drag_handler,
                s,
                tx,
                owner,
                GraphAction::DragNode {
                    node: drag_id.clone(),
                    position: pos,
                    zoom: viewport.zoom,
                    phase,
                    delta: GraphPoint { x: d.dx, y: d.dy },
                },
            );
            if !primary_node_click || tx.button() != rune::PointerButton::Primary {
                return;
            }
            let within_slop = d.dx.hypot(d.dy) <= 4.0;
            match phase {
                GraphDrag::Begin => d.data = 1.0,
                GraphDrag::Move if !within_slop => d.data = 0.0,
                GraphDrag::End
                    if within_slop
                        && d.data == 1.0
                        && contains([0.0, 0.0, d.w, d.h], [d.x, d.y]) =>
                {
                    d.data = 0.0;
                    emit(
                        &drag_handler,
                        s,
                        tx,
                        owner,
                        GraphAction::OpenNode {
                            node: drag_id.clone(),
                        },
                    );
                }
                GraphDrag::End | GraphDrag::Cancel => d.data = 0.0,
                _ => {}
            }
        };

        let mut header = row().h(m.header).w_full().px(8.0).center_y().gap(4.0);
        if let Some(style) = decor.collapse.as_ref().filter(|_| !n.columns.is_empty()) {
            let action_id = id.clone();
            let handler = port.event.clone();
            let key = format!("{prefix}-collapse-{id}");
            let expanded = n.summary.is_none();
            let label = if expanded {
                &style.collapse
            } else {
                &style.expand
            };
            let toggle = move |s: &mut S, tx: &mut Tx| {
                emit(
                    &handler,
                    s,
                    tx,
                    owner,
                    GraphAction::ToggleCollapse {
                        node: action_id.clone(),
                    },
                )
            };
            let button = row()
                .key(key.clone())
                .role("button")
                .label(format!("{} · {}", label, n.title))
                .help(label.clone())
                .focusable(true)
                .checked(expanded)
                .size(18.0, m.header - 6.0)
                .center()
                .focus_ring(2.0, 1.0, palette.accent)
                .child(
                    text(if expanded { "⌄" } else { "›" })
                        .font(type_::LABEL)
                        .color(palette.muted),
                )
                .on_press_tx(toggle.clone());
            header = header.child(crate::ui::dialog::focused_enter(button, key, toggle));
        }
        let title = text(n.title.clone())
            .key(format!("{prefix}-title-{id}"))
            .font(type_::TITLE)
            .color(head_ink)
            .grow(1.0)
            .truncate();
        header = if has_accessory {
            // Opt-in cards move only via this actual title strip. Input clicks,
            // drag selection and nested buttons are outside the graph drag hit target.
            header.child(
                row()
                    .key(format!("{prefix}-drag-title-{id}"))
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .center_y()
                    .child(title)
                    .on_drag(drag.clone()),
            )
        } else {
            header.child(title)
        };
        if let Some(fill) = decor.heading_fill {
            header = header.radius(6.0).fill(if highlighted {
                fill.mix(palette.accent, 0.15)
            } else {
                fill
            });
        }
        if decor.column_count {
            header = header.child(
                text(n.columns.len().to_string())
                    .font(type_::LABEL)
                    .color(palette.muted),
            );
        }
        if let Some(accessory) = accessory {
            header = header.child(
                row()
                    .key(format!("{prefix}-header-accessory-{id}"))
                    .center_y()
                    .child(accessory)
                    .on_press(|_: &mut S| {}),
            );
        }
        if n.removable {
            let h = port.event.clone();
            let id = id.clone();
            header = header.child(
                row()
                    .key(format!("{prefix}-remove-{id}"))
                    .role("button")
                    .label(format!("Remove {}", n.title))
                    .focusable(true)
                    .px(4.0)
                    .child(text("×").color(palette.muted))
                    .on_press_tx(move |s, tx| {
                        emit(
                            &h,
                            s,
                            tx,
                            owner,
                            GraphAction::RemoveNode { node: id.clone() },
                        )
                    }),
            );
        }
        let mut card = col()
            .key(format!("{prefix}-box-{id}"))
            .absolute(n.position.x, n.position.y)
            .w(m.width)
            .h(n.height_with(m))
            .radius(8.0)
            .fill(if highlighted {
                palette.card.mix(palette.accent, 0.05)
            } else {
                palette.card
            })
            .border(
                1.0,
                if n.selected || highlighted {
                    palette.accent
                } else {
                    decor.border.unwrap_or(Color::TRANSPARENT)
                },
            )
            .role("button")
            .label(n.title.clone())
            .checked(n.selected)
            .focusable(true)
            .on_press_tx(move |s, tx| {
                emit(
                    &h,
                    s,
                    tx,
                    owner,
                    GraphAction::Select {
                        node: select.clone(),
                    },
                )
            })
            .child(header);
        if !has_accessory {
            card = card.on_drag(drag);
        }
        if let Some(summary) = &n.summary {
            let status = if n.columns.is_empty() {
                "pending"
            } else {
                "collapsed"
            };
            card = card.child(
                row().px(8.0).h(m.row).child(
                    text(summary.clone())
                        .key(format!("{prefix}-{status}-{id}"))
                        .font(type_::LABEL)
                        .color(palette.muted),
                ),
            );
        } else {
            for (i, c) in n.columns.iter().enumerate() {
                let anchor = GraphAnchor {
                    node: id.clone(),
                    column: Some(c.id.clone()),
                };
                let mut cell = row().h(m.row).w_full().px(8.0).gap(4.0).center_y();
                if let Some(badges) = decor.badges.get(&anchor) {
                    if let Some(badge) = badges.last() {
                        cell = cell.fill(badge.color.alpha(0.05));
                    }
                    for badge in badges {
                        cell = cell.child(
                            row()
                                .gap(0.0)
                                .center_y()
                                .px(3.0)
                                .radius(3.0)
                                .fill(badge.color.alpha(0.16))
                                .child(
                                    text(badge.label)
                                        .key(format!("{prefix}-badge-{id}-{i}-{}", badge.label))
                                        .font(rune::tok::TextStyle::new(9.0, 700.0))
                                        .color(badge.color),
                                ),
                        );
                    }
                }
                if let Some(checked) = c.checked {
                    let h = port.event.clone();
                    let a = anchor.clone();
                    cell = cell.child(
                        row()
                            .key(format!("{prefix}-toggle-{id}-{i}"))
                            .role("checkbox")
                            .label(c.label.clone())
                            .checked(checked)
                            .focusable(true)
                            .child(text(if checked { "☑" } else { "☐" }).color(palette.text))
                            .on_press_tx(move |s, tx| {
                                emit(
                                    &h,
                                    s,
                                    tx,
                                    owner,
                                    GraphAction::ToggleColumn { anchor: a.clone() },
                                )
                            }),
                    );
                }
                cell = cell.child(
                    text(c.label.clone())
                        .key(format!("{prefix}-col-{id}-{i}"))
                        .font(type_::LABEL)
                        .color(palette.text)
                        .grow(1.0)
                        .truncate(),
                );
                if let Some(kind) = &c.kind {
                    cell = cell.child(
                        text(kind.clone())
                            .font(type_::LABEL)
                            .color(palette.muted)
                            .truncate(),
                    );
                }
                if c.linkable {
                    let h = port.event.clone();
                    let paint = h.clone();
                    let drag = h.clone();
                    let armed = view.armed.as_ref() == Some(&anchor);
                    let a = anchor.clone();
                    let from = anchor.clone();
                    let available = available.clone();
                    cell = cell.child(
                        row()
                            .key(format!("{prefix}-anchor-{id}-{i}"))
                            .role("button")
                            .label(format!("Link {}.{}", n.title, c.label))
                            .checked(armed)
                            .focusable(true)
                            .size(22.0, m.row)
                            .center()
                            .child(text(if armed { "●" } else { "○" }).color(palette.accent))
                            .on_drawn_layout_tx(move |s, rect, tx| {
                                emit(
                                    &paint,
                                    s,
                                    tx,
                                    owner,
                                    GraphAction::MeasureAnchor {
                                        anchor: a.clone(),
                                        rect,
                                    },
                                );
                                tx.live_only();
                            })
                            .on_drag(move |s, d, tx| {
                                emit(
                                    &drag,
                                    s,
                                    tx,
                                    owner,
                                    GraphAction::DragAnchor {
                                        from: from.clone(),
                                        phase: phase(d),
                                        point: d.window_point(),
                                        distance: d.dx.hypot(d.dy),
                                        available: available.clone(),
                                    },
                                )
                            })
                            .on_press_tx(move |s, tx| {
                                emit(
                                    &h,
                                    s,
                                    tx,
                                    owner,
                                    GraphAction::ActivateAnchor {
                                        anchor: anchor.clone(),
                                    },
                                )
                            }),
                    );
                }
                card = card.child(cell);
            }
        }
        if search == Some(GraphSearchTone::Dimmed) {
            card = card.opacity(0.30);
        }
        world = world.child(match &port.decorate_node {
            Some(decorate) => decorate(&id, card),
            None => card,
        });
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
    let root = col()
        .key(format!("{prefix}-canvas"))
        .w_full()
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
        root.on_double_press_tx(move |s, tx| {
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
