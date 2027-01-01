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
        "../../../../../../fixtures/er-layered/canonical-declared.json"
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
