use super::*;
use crate::graph_canvas::{GraphColumn, GraphPoint, GraphViewport};

const METRICS: GraphMetrics = GraphMetrics {
    width: 100.0,
    header: 20.0,
    row: 10.0,
    footer: 7.0,
};

fn node(id: &str, x: f32, y: f32) -> GraphNode {
    GraphNode {
        id: id.into(),
        title: id.into(),
        position: GraphPoint { x, y },
        columns: ["id", "value"]
            .into_iter()
            .map(|id| GraphColumn {
                id: id.into(),
                label: id.into(),
                kind: None,
                checked: None,
                linkable: true,
            })
            .collect(),
        summary: None,
        selected: false,
        removable: false,
    }
}

fn anchor(node: &str, column: &str) -> GraphAnchor {
    GraphAnchor {
        node: node.into(),
        column: Some(column.into()),
    }
}

fn edge(from: GraphAnchor, to: GraphAnchor) -> GraphEdge {
    GraphEdge {
        id: "relation".into(),
        from,
        to,
        label: None,
        selectable: false,
        selected: false,
    }
}

fn view(nodes: Vec<GraphNode>) -> GraphView {
    GraphView {
        owner: 1,
        key_prefix: "geometry".into(),
        viewport: GraphViewport::default(),
        nodes,
        edges: Vec::new(),
        armed: None,
        link_preview: None,
    }
}

#[test]
fn separated_cards_route_forward_and_back_through_the_same_midpoint() {
    let view = view(vec![node("a", 0.0, 0.0), node("b", 220.0, 40.0)]);
    let forward = edge(anchor("a", "id"), anchor("b", "id"));
    let backward = edge(forward.to.clone(), forward.from.clone());
    let points = [[100.0, 25.0], [160.0, 25.0], [160.0, 65.0], [220.0, 65.0]];
    assert_eq!(
        edge_points_with(&view, &forward, METRICS).as_deref(),
        Some(points.as_slice())
    );
    assert_eq!(
        edge_points_with(&view, &backward, METRICS),
        Some(points.into_iter().rev().collect())
    );
}

#[test]
fn close_cards_keep_the_existing_detour_and_straight_route_threshold() {
    let mut view = view(vec![node("a", 0.0, 10.0), node("b", 120.0, 30.0)]);
    let edge = edge(anchor("a", "id"), anchor("b", "id"));
    assert_eq!(
        edge_points_with(&view, &edge, METRICS),
        Some(vec![
            [100.0, 35.0],
            [112.0, 35.0],
            [112.0, -6.0],
            [108.0, -6.0],
            [108.0, 55.0],
            [120.0, 55.0],
        ])
    );

    view.nodes[1].position.x = 128.0;
    assert_eq!(
        edge_points_with(&view, &edge, METRICS),
        Some(vec![
            [100.0, 35.0],
            [114.0, 35.0],
            [114.0, 55.0],
            [128.0, 55.0],
        ])
    );
}

#[test]
fn self_loops_keep_same_port_offset_and_route_to_distinct_columns() {
    let view = view(vec![node("a", 0.0, 0.0)]);
    assert_eq!(
        edge_points_with(&view, &edge(anchor("a", "id"), anchor("a", "id")), METRICS),
        Some(vec![
            [100.0, 25.0],
            [125.0, 25.0],
            [125.0, 33.0],
            [100.0, 33.0]
        ])
    );
    assert_eq!(
        edge_points_with(
            &view,
            &edge(anchor("a", "id"), anchor("a", "value")),
            METRICS
        ),
        Some(vec![
            [100.0, 25.0],
            [125.0, 25.0],
            [125.0, 35.0],
            [100.0, 35.0]
        ])
    );
}

#[test]
fn ambiguous_nodes_missing_columns_and_duplicate_columns_never_form_edges() {
    let mut view = view(vec![node("a", 0.0, 0.0), node("b", 220.0, 40.0)]);
    let valid = edge(anchor("a", "id"), anchor("b", "id"));
    let missing = edge(anchor("a", "missing"), anchor("b", "id"));
    assert!(edge_points_with(&view, &valid, METRICS).is_some());
    assert!(edge_points_with(&view, &missing, METRICS).is_none());

    view.nodes.push(node("b", 500.0, 200.0));
    assert!(edge_points_with(&view, &valid, METRICS).is_none());
    view.nodes.pop();

    let duplicate = view.nodes[0].columns[0].clone();
    view.nodes[0].columns.push(duplicate);
    assert!(edge_points_with(&view, &valid, METRICS).is_none());
}

#[test]
fn collapsing_rows_moves_only_valid_anchors_to_the_header_midpoint() {
    let mut node = node("a", 0.0, 50.0);
    let header = GraphAnchor {
        node: "a".into(),
        column: None,
    };
    let row = anchor("a", "value");
    assert_eq!(graph_anchor_offset(&node, &header, METRICS), Some(10.0));
    assert_eq!(anchor_y(&node, &row, METRICS), Some(85.0));

    node.summary = Some("2 columns".into());
    assert_eq!(graph_anchor_offset(&node, &header, METRICS), Some(10.0));
    assert_eq!(anchor_y(&node, &row, METRICS), Some(60.0));
    assert_eq!(anchor_y(&node, &anchor("a", "missing"), METRICS), None);

    let duplicate = node.columns[1].clone();
    node.columns.push(duplicate);
    assert_eq!(anchor_y(&node, &row, METRICS), None);
}

#[test]
fn arrows_keep_the_tip_and_existing_degenerate_segment_behavior() {
    assert_eq!(
        edge_arrow(&[[10.0, 10.0], [20.0, 10.0]]),
        [[20.0, 10.0], [13.0, 13.5], [13.0, 6.5]]
    );
    assert_eq!(edge_arrow(&[[20.0, 10.0], [20.0, 10.0]]), [[20.0, 10.0]; 3]);
}
