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
        HashSet::from([("a", Some("id")), ("b", Some("id"))])
    );
    assert!(!visible.contains(&("unused", Some("id"))));
}

#[test]
fn read_only_port_geometry_preserves_exact_names_duplicates_and_header_identity() {
    let mut left = node("raw.schema", 0.0, 10.0);
    let first = left.columns[0].clone();
    left.columns.extend([
        first.clone(),
        GraphColumn {
            id: "".into(),
            ..first.clone()
        },
        GraphColumn {
            id: "Case".into(),
            ..first
        },
    ]);
    let mut right = node("other", 300.0, 40.0);
    right.summary = Some("collapsed".into());
    let edges: Vec<_> = [None, Some("id"), Some(""), Some("case"), Some("missing")]
        .into_iter()
        .enumerate()
        .map(|(i, name)| GraphEdge {
            id: i.to_string(),
            from: GraphAnchor {
                node: left.id.clone(),
                column: name.map(String::from),
            },
            to: anchor("other"),
            label: None,
            selectable: false,
            selected: false,
        })
        .collect();
    let decor = GraphDecorations {
        edge_routes: Some(Rc::new(
            edges
                .iter()
                .map(|e| (e.id.clone(), vec![[0.0, 0.0], [1.0, 1.0]]))
                .collect(),
        )),
        ..GraphDecorations::default()
    };
    let graph = GraphView {
        owner: 1,
        key_prefix: "er".into(),
        viewport: GraphViewport::default(),
        nodes: vec![left, right],
        edges,
        armed: None,
        link_preview: None,
    };
    let touched = touched_read_only_ports(&graph, &decor);
    let left = &graph.nodes[0];
    let right = &graph.nodes[1];
    let metrics = decor.metrics;
    assert!(touched.contains(&("raw.schema", None)));
    assert!(touched.contains(&("raw.schema", Some(""))));
    let header = touched.get(&("raw.schema", None)).unwrap();
    assert!(std::ptr::eq(
        header.0.as_ptr(),
        graph.edges[0].from.node.as_ptr()
    ));
    assert_eq!(read_only_port_y(&touched, left, "id", metrics), None);
    assert_eq!(read_only_port_y(&touched, left, "", metrics), Some(86.5));
    assert_eq!(read_only_port_y(&touched, left, "case", metrics), None);
    assert_eq!(read_only_port_y(&touched, left, "Case", metrics), None);
    assert_eq!(read_only_port_y(&touched, left, "missing", metrics), None);
    assert_eq!(read_only_port_y(&touched, right, "id", metrics), Some(54.5));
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
    assert!(er.wheel(v, false, [0.0, -120.0], at).zoom > 1.0);
    let qb = standard.wheel(v, false, [0.0, -120.0], at);
    assert_eq!(qb.zoom, 1.0);
    assert_eq!(qb.pan_y, 120.0);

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

#[test]
fn explicit_routes_borrow_exact_points_without_changing_legacy_fallback() {
    let graph = GraphView {
        owner: 1,
        key_prefix: "test".into(),
        viewport: GraphViewport::default(),
        nodes: vec![
            node("a", 0.0, 0.0),
            node("b", 300.0, 100.0),
            node("c", 600.0, 200.0),
            node("missing", 900.0, 300.0),
        ],
        edges: [
            ("valid", "a", "b"),
            ("short", "b", "c"),
            ("missing", "c", "missing"),
        ]
        .map(|(id, from, to)| GraphEdge {
            id: id.into(),
            from: anchor(from),
            to: anchor(to),
            label: None,
            selectable: false,
            selected: false,
        })
        .into(),
        armed: None,
        link_preview: None,
    };
    let explicit = vec![
        [200.0, 38.5],
        [231.0, 38.5],
        [231.0, 138.5],
        [300.0, 138.5],
    ];
    let routes = Rc::new(HashMap::from([
        ("valid".into(), explicit),
        ("short".into(), vec![[300.0, 138.5]]),
    ]));
    let decor = GraphDecorations {
        edge_routes: Some(routes.clone()),
        ..GraphDecorations::default()
    };
    let points = rendered_edge_points(&graph, &graph.edges[0], &decor).unwrap();
    assert!(matches!(&points, Cow::Borrowed(_)));
    assert_eq!(points.as_ref(), routes["valid"].as_slice());
    assert!(std::ptr::eq(points.as_ptr(), routes["valid"].as_ptr()));
    assert!(rendered_edge_points(&graph, &graph.edges[1], &decor).is_none());
    assert!(rendered_edge_points(&graph, &graph.edges[2], &decor).is_none());
    let valid_ports = touched_read_only_ports(&graph, &decor);
    assert_eq!(
        valid_ports,
        HashSet::from([("a", Some("id")), ("b", Some("id"))])
    );

    let fallback = GraphDecorations::default();
    for edge in &graph.edges {
        let legacy = edge_points_with(&graph, edge, fallback.metrics).unwrap();
        let points = rendered_edge_points(&graph, edge, &fallback).unwrap();
        assert!(matches!(&points, Cow::Owned(_)));
        assert_eq!(points.as_ref(), legacy.as_slice());
    }
}
