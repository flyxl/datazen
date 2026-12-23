//! Independent implementation of the bounded DataZen ER profile of layered graph layout.
//! This is not a generic Eclipse Layout Kernel runtime or a claim of conformance
//! to ELK defaults. See README for exact strategies and reference status.
#![forbid(unsafe_code)]

mod layers;
mod route;

use std::collections::{BTreeMap, BTreeSet};
use std::{error::Error, fmt};

const MAX_NODES: usize = 512;
/// Maximum number of edges accepted in a layout input.
pub const MAX_EDGES: usize = 4096;
const MAX_PORTS: usize = 256;
const MAX_DUMMIES: usize = 16_384;
const MAX_LENGTH: f64 = 100_000.0;

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase", deny_unknown_fields)
)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase", deny_unknown_fields)
)]
pub struct Node {
    pub id: String,
    pub width: f64,
    pub height: f64,
    pub ports: Vec<Port>,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase", deny_unknown_fields)
)]
pub struct Port {
    pub id: String,
    pub side: PortSide,
    pub offset: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PortSide {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase", deny_unknown_fields)
)]
pub struct Endpoint {
    pub node: String,
    pub port: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase", deny_unknown_fields)
)]
pub struct Edge {
    pub id: String,
    pub source: Endpoint,
    pub target: Endpoint,
    pub weight: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Direction {
    Right,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase", deny_unknown_fields)
)]
pub struct Options {
    pub direction: Direction,
    pub node_spacing: f64,
    pub layer_spacing: f64,
    pub component_spacing: f64,
    pub margin: f64,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            direction: Direction::Right,
            node_spacing: 40.0,
            layer_spacing: 110.0,
            component_spacing: 40.0,
            margin: 24.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase", deny_unknown_fields)
)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase", deny_unknown_fields)
)]
pub struct PlacedNode {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase", deny_unknown_fields)
)]
pub struct RoutedEdge {
    pub id: String,
    pub points: Vec<Point>,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "camelCase", deny_unknown_fields)
)]
pub struct Layout {
    pub nodes: Vec<PlacedNode>,
    pub edges: Vec<RoutedEdge>,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    InputLimit,
    InvalidSize,
    InvalidSpacing,
    InvalidNodeId,
    InvalidEdgeId,
    InvalidPort,
    MissingEndpoint,
    UnsupportedPortSide,
    ZeroWeight,
    RankLimit,
    RoutingUnavailable,
}
impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl Error for LayoutError {}

#[derive(Clone, Copy)]
pub(crate) struct Arc {
    pub from: usize,
    pub to: usize,
    pub weight: u32,
}
fn length(v: f64) -> bool {
    (0.0..=MAX_LENGTH).contains(&v)
}
fn id(v: &str) -> bool {
    !v.is_empty() && v.len() <= 1024 && !v.contains('\0')
}

pub fn layout(graph: &Graph, options: &Options) -> Result<Layout, LayoutError> {
    if graph.nodes.len() > MAX_NODES || graph.edges.len() > MAX_EDGES {
        return Err(LayoutError::InputLimit);
    }
    if ![
        options.node_spacing,
        options.layer_spacing,
        options.component_spacing,
        options.margin,
    ]
    .into_iter()
    .all(length)
        || options.node_spacing < 12.0
        || options.layer_spacing < 24.0
        || options.component_spacing < 12.0
    {
        return Err(LayoutError::InvalidSpacing);
    }

    let mut nodes: Vec<_> = graph.nodes.iter().collect();
    nodes.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    let mut edges: Vec<_> = graph.edges.iter().collect();
    edges.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    let mut names = BTreeMap::new();
    for (i, node) in nodes.iter().enumerate() {
        if !id(&node.id) || names.insert(node.id.as_str(), i).is_some() {
            return Err(LayoutError::InvalidNodeId);
        }
        if !length(node.width) || !length(node.height) || node.width <= 0.0 || node.height <= 0.0 {
            return Err(LayoutError::InvalidSize);
        }
        if node.ports.len() > MAX_PORTS {
            return Err(LayoutError::InputLimit);
        }
        let mut port_ids = BTreeSet::new();
        for port in &node.ports {
            let extent = match port.side {
                PortSide::Left | PortSide::Right => node.height,
                _ => node.width,
            };
            if !id(&port.id) || !port_ids.insert(&port.id) || !(0.0..=extent).contains(&port.offset)
            {
                return Err(LayoutError::InvalidPort);
            }
        }
    }
    let (output_side, input_side) = match options.direction {
        Direction::Right => (PortSide::Right, PortSide::Left),
        Direction::Down => (PortSide::Bottom, PortSide::Top),
    };
    let mut validated = Vec::with_capacity(edges.len());
    let mut edge_ids = BTreeSet::new();
    for edge in edges {
        if !id(&edge.id) || !edge_ids.insert(&edge.id) {
            return Err(LayoutError::InvalidEdgeId);
        }
        if edge.weight == 0 {
            return Err(LayoutError::ZeroWeight);
        }
        let endpoint = |end: &Endpoint, side: PortSide| {
            let index = names
                .get(end.node.as_str())
                .copied()
                .ok_or(LayoutError::MissingEndpoint)?;
            let offset = if let Some(ref name) = end.port {
                let port = nodes[index]
                    .ports
                    .iter()
                    .find(|port| port.id == *name)
                    .ok_or(LayoutError::InvalidPort)?;
                if port.side != side {
                    return Err(LayoutError::UnsupportedPortSide);
                }
                Some(port.offset)
            } else {
                None
            };
            Ok((index, offset))
        };
        let from = endpoint(&edge.source, output_side)?;
        let to = endpoint(&edge.target, input_side)?;
        validated.push((edge, from, to));
    }
    let mut pairs = BTreeMap::new();
    for (edge, (from, _), (to, _)) in &validated {
        if from != to {
            *pairs.entry((*from, *to)).or_default() += u32::from(edge.weight);
        }
    }
    let arcs: Vec<_> = pairs
        .into_iter()
        .map(|((from, to), weight)| Arc { from, to, weight })
        .collect();
    let positions = layers::place(&nodes, &arcs, options)?;
    let mut routed = Vec::with_capacity(validated.len());
    for (edge, (from, from_offset), (to, to_offset)) in validated {
        let source = &positions[from];
        let target = &positions[to];
        let offset = |n: &PlacedNode, explicit: Option<f64>| {
            explicit.unwrap_or(match options.direction {
                Direction::Right => n.height / 2.0,
                Direction::Down => n.width / 2.0,
            })
        };
        let (start, finish) = match options.direction {
            Direction::Right => (
                Point {
                    x: source.x + source.width,
                    y: source.y + offset(source, from_offset),
                },
                Point {
                    x: target.x,
                    y: target.y + offset(target, to_offset),
                },
            ),
            Direction::Down => (
                Point {
                    x: source.x + offset(source, from_offset),
                    y: source.y + source.height,
                },
                Point {
                    x: target.x + offset(target, to_offset),
                    y: target.y,
                },
            ),
        };
        let points = route::route(&positions, from, to, start, finish, options)?;
        routed.push(RoutedEdge {
            id: edge.id.clone(),
            points,
        });
    }
    // Backward/loop routes can use the outer clearance. Shift the entire
    // diagram together so every point remains inside the requested padding.
    let mut xmin = options.margin;
    let mut ymin = options.margin;
    let mut xmax = options.margin;
    let mut ymax = options.margin;
    for p in &positions {
        xmin = xmin.min(p.x);
        ymin = ymin.min(p.y);
        xmax = xmax.max(p.x + p.width);
        ymax = ymax.max(p.y + p.height);
    }
    for point in routed.iter().flat_map(|route| &route.points) {
        xmin = xmin.min(point.x);
        ymin = ymin.min(point.y);
        xmax = xmax.max(point.x);
        ymax = ymax.max(point.y);
    }
    let dx = options.margin - xmin;
    let dy = options.margin - ymin;
    let mut nodes = positions;
    for node in &mut nodes {
        node.x += dx;
        node.y += dy;
    }
    for point in routed.iter_mut().flat_map(|route| &mut route.points) {
        point.x += dx;
        point.y += dy;
    }
    Ok(Layout {
        nodes,
        edges: routed,
        width: xmax + dx + options.margin,
        height: ymax + dy + options.margin,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, w: f64, h: f64) -> Node {
        Node {
            id: id.into(),
            width: w,
            height: h,
            ports: vec![],
        }
    }
    fn edge(id: &str, from: &str, to: &str) -> Edge {
        Edge {
            id: id.into(),
            source: Endpoint {
                node: from.into(),
                port: None,
            },
            target: Endpoint {
                node: to.into(),
                port: None,
            },
            weight: 2,
        }
    }
    fn orthogonal(edge: &RoutedEdge) -> bool {
        edge.points.len() > 1
            && edge
                .points
                .iter()
                .all(|p| p.x.is_finite() && p.y.is_finite())
            && edge
                .points
                .windows(2)
                .all(|p| p[0].x == p[1].x || p[0].y == p[1].y)
    }
    fn no_overlaps(nodes: &[PlacedNode]) -> bool {
        nodes.iter().enumerate().all(|(i, a)| {
            nodes[i + 1..].iter().all(|b| {
                a.x + a.width <= b.x
                    || b.x + b.width <= a.x
                    || a.y + a.height <= b.y
                    || b.y + b.height <= a.y
            })
        })
    }
    #[test]
    fn chain_places_real_parents_forward_and_components_apart() {
        let graph = Graph {
            nodes: vec![
                node("grand", 80., 30.),
                node("orphan", 90., 50.),
                node("parent", 80., 30.),
                node("child", 80., 30.),
            ],
            edges: vec![edge("cp", "child", "parent"), edge("pg", "parent", "grand")],
        };
        let opt = Options::default();
        let result = layout(&graph, &opt).unwrap();
        let at = |id| result.nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(at("parent").x - at("child").x, 80. + opt.layer_spacing);
        assert_eq!(at("grand").x - at("parent").x, 80. + opt.layer_spacing);
        assert_eq!(at("child").y, at("parent").y);
        assert_eq!(at("orphan").y - at("child").y, 30. + opt.component_spacing);
        assert!(no_overlaps(&result.nodes) && result.edges.iter().all(orthogonal));
    }

    #[test]
    fn disconnected_catalog_uses_both_axes_without_overlaps() {
        let nodes = (0..200)
            .map(|i| node(&format!("table{i:03}"), 260.0, 100.0))
            .collect();
        let edges = (0..40)
            .map(|i| {
                edge(
                    &format!("fk{i}"),
                    &format!("table{i:03}"),
                    &format!("table{:03}", 100 + i),
                )
            })
            .collect();
        let placed = layout(&Graph { nodes, edges }, &Options::default()).unwrap();
        let width = placed
            .nodes
            .iter()
            .map(|n| n.x + n.width)
            .fold(0.0, f64::max);
        let height = placed
            .nodes
            .iter()
            .map(|n| n.y + n.height)
            .fold(0.0, f64::max);
        assert!((0.5..2.5).contains(&(width / height)));
        assert!(no_overlaps(&placed.nodes));
        assert_eq!(placed.edges.len(), 40);
    }

    #[test]
    fn direction_change_transposes_geometry_and_fixed_port_offsets() {
        let mut a = node("a", 64., 36.);
        let mut b = node("b", 90., 50.);
        a.ports.push(Port {
            id: "child".into(),
            side: PortSide::Right,
            offset: 8.,
        });
        b.ports.push(Port {
            id: "parent".into(),
            side: PortSide::Left,
            offset: 30.,
        });
        let mut fk = edge("fk", "a", "b");
        fk.source.port = Some("child".into());
        fk.target.port = Some("parent".into());
        let mut graph = Graph {
            nodes: vec![a, b],
            edges: vec![fk],
        };
        let before = layout(&graph, &Options::default()).unwrap();
        let [a, b] = before.nodes.as_slice() else {
            panic!("two nodes");
        };
        assert_eq!(
            before.edges[0].points[0],
            Point {
                x: a.x + a.width,
                y: a.y + 8.
            }
        );
        assert_eq!(
            *before.edges[0].points.last().unwrap(),
            Point {
                x: b.x,
                y: b.y + 30.
            }
        );
        for node in &mut graph.nodes {
            std::mem::swap(&mut node.width, &mut node.height);
            for port in &mut node.ports {
                port.side = if port.side == PortSide::Right {
                    PortSide::Bottom
                } else {
                    PortSide::Top
                };
            }
        }
        let after = layout(
            &graph,
            &Options {
                direction: Direction::Down,
                ..Options::default()
            },
        )
        .unwrap();
        for (a, b) in before.nodes.iter().zip(&after.nodes) {
            assert_eq!((a.x, a.y), (b.y, b.x));
        }
        assert_eq!(
            before.edges[0].points[0],
            Point {
                x: after.edges[0].points[0].y,
                y: after.edges[0].points[0].x
            }
        );
        assert!(after.edges.iter().all(orthogonal));
    }

    #[test]
    fn cycles_loops_long_and_parallel_links_keep_stable_id_and_direction() {
        let mut graph = Graph {
            nodes: vec![
                node("表", 130., 45.),
                node("β", 75., 40.),
                node("γ", 90., 36.),
                node("孤立", 90., 24.),
            ],
            edges: vec![
                edge("a", "表", "β"),
                edge("b", "β", "γ"),
                edge("c", "γ", "表"),
                edge("loop", "β", "β"),
                edge("parallel", "表", "β"),
                edge("long", "表", "γ"),
            ],
        };
        let result = layout(&graph, &Options::default()).unwrap();
        assert!(no_overlaps(&result.nodes));
        for route in &result.edges {
            assert!(orthogonal(route));
            let edge = graph.edges.iter().find(|e| e.id == route.id).unwrap();
            let from = result
                .nodes
                .iter()
                .find(|n| n.id == edge.source.node)
                .unwrap();
            let to = result
                .nodes
                .iter()
                .find(|n| n.id == edge.target.node)
                .unwrap();
            assert_eq!(
                route.points[0],
                Point {
                    x: from.x + from.width,
                    y: from.y + from.height * 0.5
                }
            );
            assert_eq!(
                *route.points.last().unwrap(),
                Point {
                    x: to.x,
                    y: to.y + to.height * 0.5
                }
            );
        }
        graph.nodes.reverse();
        graph.edges.reverse();
        assert_eq!(result, layout(&graph, &Options::default()).unwrap());
    }

    #[test]
    fn rejects_unknown_duplicate_or_invalid_graph_data() {
        let mut graph = Graph {
            nodes: vec![node("a", 50., 22.)],
            edges: vec![edge("a", "a", "missing")],
        };
        assert_eq!(
            layout(&graph, &Options::default()),
            Err(LayoutError::MissingEndpoint)
        );
        graph.edges.clear();
        graph.nodes.push(node("a", 50., 22.));
        assert_eq!(
            layout(&graph, &Options::default()),
            Err(LayoutError::InvalidNodeId)
        );
        graph.nodes.pop();
        graph.nodes[0].height = f64::NAN;
        assert_eq!(
            layout(&graph, &Options::default()),
            Err(LayoutError::InvalidSize)
        );
    }
}
