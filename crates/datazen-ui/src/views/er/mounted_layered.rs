//! Mounted ER adapter. It owns UI metrics and pin overrides, not layer order
//! or the initial orthogonal routes. Inferred edges can use this same graph
//! input once their catalog/interaction owners are independently wired.
use crate::graph_canvas::{
    graph_anchor_offset, GraphAnchor, GraphEdge, GraphMetrics, GraphNode, GraphPoint,
};
use datazen_er_layout::{
    Direction, Edge, Endpoint, Graph, Layout, LayoutError, Node, Options, Port, PortSide,
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
};

pub(crate) type Routes = HashMap<String, Vec<[f32; 2]>>;

fn row_port(node: &GraphNode, anchor: &GraphAnchor, m: GraphMetrics, source: bool) -> Option<Port> {
    let offset = graph_anchor_offset(node, anchor, m)?;
    let prefix = if source { "r" } else { "l" };
    let column = anchor.column.as_deref().filter(|_| node.summary.is_none());
    let id = match column {
        Some(name) => format!("{prefix}:{name}"),
        None => prefix.to_owned(),
    };
    Some(Port {
        id,
        side: if source {
            PortSide::Right
        } else {
            PortSide::Left
        },
        offset: f64::from(if column.is_some() {
            offset
        } else {
            node.height_with(m) * 0.5
        }),
    })
}

fn graph_input(nodes: &[GraphNode], edges: &[GraphEdge], m: GraphMetrics) -> Result<Graph, ()> {
    let indices: HashMap<_, _> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    if indices.len() != nodes.len() {
        return Err(());
    }
    let mut input = Graph {
        nodes: nodes
            .iter()
            .map(|n| Node {
                id: n.id.clone(),
                width: m.width.into(),
                height: n.height_with(m).into(),
                ports: vec![],
            })
            .collect(),
        edges: Vec::with_capacity(edges.len()),
    };
    let mut known_ports = HashSet::new();
    for edge in edges {
        let a = *indices.get(edge.from.node.as_str()).ok_or(())?;
        let b = *indices.get(edge.to.node.as_str()).ok_or(())?;
        let source_port = row_port(&nodes[a], &edge.from, m, true).ok_or(())?;
        let target_port = row_port(&nodes[b], &edge.to, m, false).ok_or(())?;
        let source = source_port.id.clone();
        let target = target_port.id.clone();
        if known_ports.insert((a, source.clone())) {
            input.nodes[a].ports.push(source_port);
        }
        if known_ports.insert((b, target.clone())) {
            input.nodes[b].ports.push(target_port);
        }
        input.edges.push(Edge {
            id: edge.id.clone(),
            source: Endpoint {
                node: edge.from.node.clone(),
                port: Some(source),
            },
            target: Endpoint {
                node: edge.to.node.clone(),
                port: Some(target),
            },
            weight: 2,
        });
    }
    Ok(input)
}

fn profile() -> Options {
    Options {
        direction: Direction::Right,
        node_spacing: 40.0,
        layer_spacing: 110.0,
        component_spacing: 40.0,
        margin: 24.0,
    }
}

/// One exact, bounded layout receipt per mounted ER graph. Presentation
/// repaint/hover/drag/camera changes never recompute ranks or routes. The key
/// includes graph epoch, dimensions, exact owned ports/edges, but not pins.
#[derive(Default)]
pub(crate) struct LayoutCache {
    entry: RefCell<Option<(u64, Graph, Result<Rc<Layout>, LayoutError>)>>,
}
impl LayoutCache {
    fn solve(&self, epoch: u64, graph: Graph) -> Result<Rc<Layout>, LayoutError> {
        let mut entry = self.entry.borrow_mut();
        if let Some((last_epoch, last_graph, layout)) = &*entry {
            if *last_epoch == epoch && *last_graph == graph {
                return layout.clone();
            }
        }
        let layout = datazen_er_layout::layout(&graph, &profile()).map(Rc::new);
        *entry = Some((epoch, graph, layout.clone()));
        layout
    }

    pub(crate) fn clear(&self) {
        self.entry.borrow_mut().take();
    }
}

pub(crate) fn place(
    nodes: &mut [GraphNode],
    edges: &[GraphEdge],
    m: GraphMetrics,
    pins: &BTreeMap<String, (f32, f32)>,
    cache: &LayoutCache,
    epoch: u64,
) -> Result<Routes, ()> {
    let input = graph_input(nodes, edges, m)?;
    let indices: HashMap<_, _> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let layout = cache.solve(epoch, input).map_err(|_| ())?;
    let positions: HashMap<_, _> = layout
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), [n.x as f32, n.y as f32]))
        .collect();
    if positions.len() != nodes.len()
        || layout.edges.len() != edges.len()
        || positions.values().flatten().any(|v| !v.is_finite())
        || pins.values().any(|(x, y)| !x.is_finite() || !y.is_finite())
    {
        return Err(());
    }
    let mut by_id: HashMap<_, _> = layout
        .edges
        .iter()
        .map(|route| (route.id.as_str(), &route.points))
        .collect();
    let mut routes = Routes::with_capacity(edges.len());
    for edge in edges {
        let mut points: Vec<_> = by_id
            .remove(edge.id.as_str())
            .ok_or(())?
            .iter()
            .map(|p| [p.x as f32, p.y as f32])
            .collect();
        if points.iter().flatten().any(|v| !v.is_finite()) {
            return Err(());
        }
        points.dedup();
        if points.len() < 2 {
            return Err(());
        }
        let delta = |endpoint: &str| {
            let [x, y] = positions.get(endpoint).copied().ok_or(())?;
            let (px, py) = pins.get(endpoint).copied().unwrap_or((x, y));
            Ok::<_, ()>([px - x, py - y])
        };
        let endpoint = |anchor: &GraphAnchor, is_source: bool| {
            let [x, y] = positions.get(anchor.node.as_str()).copied().ok_or(())?;
            let i = *indices.get(anchor.node.as_str()).ok_or(())?;
            let offset = row_port(&nodes[i], anchor, m, is_source).ok_or(())?.offset as f32;
            Ok::<_, ()>([x + if is_source { m.width } else { 0.0 }, y + offset])
        };
        let near =
            |p: [f32; 2], q: [f32; 2]| (p[0] - q[0]).abs() < 0.05 && (p[1] - q[1]).abs() < 0.05;
        if !near(points[0], endpoint(&edge.from, true)?)
            || !near(points[points.len() - 1], endpoint(&edge.to, false)?)
        {
            return Err(());
        }
        let from = delta(&edge.from.node)?;
        let to = delta(&edge.to.node)?;
        reanchor(&mut points, from, to);
        routes.insert(edge.id.clone(), points);
    }
    drop(indices);
    for node in nodes {
        let [x, y] = positions.get(node.id.as_str()).copied().ok_or(())?;
        let (x, y) = pins.get(&node.id).copied().unwrap_or((x, y));
        node.position = GraphPoint { x, y };
    }
    Ok(routes)
}

// Pins are user-owned positions in scene coordinates, not an engine hint.
// Keep the routed trunk and reconnect moved endpoints with orthogonal stems.
// Dragging both endpoints by the same delta (in particular self loops)
// translates the entire route. Relayout clears pins and restores the engine.
fn reanchor(points: &mut Vec<[f32; 2]>, from: [f32; 2], to: [f32; 2]) {
    if from == to {
        for [x, y] in points {
            *x += from[0];
            *y += from[1];
        }
        return;
    }
    let [sx, sy] = points[0];
    let [tx, ty] = points[points.len() - 1];
    if from != [0.0, 0.0] {
        let [x, y] = [sx + from[0], sy + from[1]];
        let elbow = x + 10.0;
        points.splice(..0, [[x, y], [elbow, y], [elbow, sy]]);
    }
    if to != [0.0, 0.0] {
        let [x, y] = [tx + to[0], ty + to[1]];
        let elbow = x - 10.0;
        points.extend([[elbow, ty], [elbow, y], [x, y]]);
    }
    points.dedup();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_receipt_reuses_exact_layout_but_not_new_shape_or_owner() {
        let cache = LayoutCache::default();
        let mut input = Graph {
            nodes: vec![Node {
                id: "a".into(),
                width: 100.0,
                height: 50.0,
                ports: vec![],
            }],
            edges: vec![],
        };
        let first = cache.solve(11, input.clone()).unwrap();
        assert!(Rc::ptr_eq(&first, &cache.solve(11, input.clone()).unwrap()));
        let new_owner = cache.solve(12, input.clone()).unwrap();
        assert!(!Rc::ptr_eq(&first, &new_owner));
        input.nodes[0].height += 24.0;
        let after_collapse = cache.solve(12, input.clone()).unwrap();
        assert!(!Rc::ptr_eq(&new_owner, &after_collapse));
        assert_eq!(after_collapse.nodes[0].height, 74.0);
        cache.clear();
        assert!(!Rc::ptr_eq(
            &after_collapse,
            &cache.solve(12, input).unwrap()
        ));
    }

    #[test]
    fn native_packet_matches_the_shared_declared_composite_fixture() {
        use crate::graph_canvas::GraphColumn;
        use serde_json::{json, Value};

        let expected: Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/er-layered/canonical-declared.json"
        ))
        .unwrap();
        let catalog = expected["catalog"].as_array().unwrap();
        let name = |table: &Value| table["name"].as_str().unwrap().to_owned();
        let mut nodes: Vec<_> = catalog
            .iter()
            .map(|table| GraphNode {
                id: name(table),
                title: name(table),
                position: GraphPoint::default(),
                columns: table["columns"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|column| {
                        let label = column.as_str().unwrap().to_owned();
                        GraphColumn {
                            id: label.clone(),
                            label,
                            kind: None,
                            checked: None,
                            linkable: false,
                        }
                    })
                    .collect(),
                summary: table["collapsed"]
                    .as_bool()
                    .unwrap()
                    .then(|| "3 columns".into()),
                selected: false,
                removable: false,
            })
            .collect();
        let fk = &catalog[0]["constraints"][0];
        let edge = GraphEdge {
            id: "inventory-0".into(),
            from: GraphAnchor {
                node: name(&catalog[0]),
                column: Some(fk["columns"][0].as_str().unwrap().into()),
            },
            to: GraphAnchor {
                node: name(&catalog[1]),
                column: Some(fk["target_columns"][0].as_str().unwrap().into()),
            },
            label: None,
            selectable: false,
            selected: false,
        };
        let edges = [edge];
        let m = GraphMetrics {
            width: 260.,
            header: 36.,
            row: 24.,
            footer: 2.,
        };
        let graph = graph_input(&nodes, &edges, m).unwrap();
        let side = |v| match v {
            PortSide::Right => "Right",
            PortSide::Left => "Left",
            PortSide::Top => "Top",
            PortSide::Bottom => "Bottom",
        };
        let observed = json!({
            "nodes": graph.nodes.iter().map(|n| json!({
                "id": n.id, "width": n.width, "height": n.height,
                "ports": n.ports.iter().map(|p| json!({
                    "id": p.id, "side": side(p.side), "offset": p.offset,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "edges": graph.edges.iter().map(|e| json!({
                "id": e.id, "weight": e.weight,
                "source": {"node": e.source.node, "port": e.source.port},
                "target": {"node": e.target.node, "port": e.target.port},
            })).collect::<Vec<_>>(),
        });
        assert_eq!(observed, expected["graph"]);
        let options = profile();
        assert_eq!(
            json!({
                "direction": match options.direction { Direction::Right => "Right", Direction::Down => "Down" },
                "nodeSpacing": options.node_spacing, "layerSpacing": options.layer_spacing,
                "componentSpacing": options.component_spacing, "margin": options.margin,
            }),
            expected["options"]
        );
        let routes = place(
            &mut nodes,
            &edges,
            m,
            &BTreeMap::new(),
            &LayoutCache::default(),
            0,
        )
        .unwrap();
        let route = &routes["inventory-0"];
        assert_eq!(
            route.first(),
            Some(&[nodes[0].position.x + 260., nodes[0].position.y + 72.])
        );
        assert_eq!(
            route.last(),
            Some(&[nodes[1].position.x, nodes[1].position.y + 31.])
        );
        assert!(route
            .windows(2)
            .all(|p| p[0][0] == p[1][0] || p[0][1] == p[1][1]));
    }

    #[test]
    fn drag_preserves_the_layered_trunk_and_port_ends() {
        let base = vec![[10., 20.], [40., 20.], [40., 50.], [80., 50.]];
        let mut moved = base.clone();
        reanchor(&mut moved, [12., -3.], [-7., 2.]);
        assert_eq!(moved.first(), Some(&[22., 17.]));
        assert_eq!(moved.last(), Some(&[73., 52.]));
        assert!(moved
            .windows(base.len())
            .any(|window| window == base.as_slice()));
        assert!(moved
            .windows(2)
            .all(|p| p[0][0] == p[1][0] || p[0][1] == p[1][1]));
        let mut same = base;
        reanchor(&mut same, [1., 2.], [1., 2.]);
        assert_eq!(same, vec![[11., 22.], [41., 22.], [41., 52.], [81., 52.]]);
    }
}
