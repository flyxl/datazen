use super::*;

fn send(
    interaction: &mut GraphInteraction,
    policy: GraphViewportPolicy,
    current: u64,
    owner: u64,
    action: GraphAction,
) -> Option<GraphAction> {
    interaction.reduce_for(policy, current, GraphEvent { owner, action })
}

fn anchor(id: &str) -> GraphAnchor {
    GraphAnchor {
        node: id.into(),
        column: Some("id".into()),
    }
}

#[test]
fn er_double_press_requires_a_valid_local_release_and_consumes_it_once() {
    let er = GraphViewportPolicy::EntityRelationship;
    let mut state = GraphInteraction::default();
    let viewport = GraphViewport::default();
    let dispatch = |state: &mut GraphInteraction, action| send(state, er, 7, 7, action);
    let point = [160.0, 90.0];
    let double = GraphAction::DoublePressViewport { viewport };
    let drag = |phase, delta, point| GraphAction::DragViewport {
        viewport,
        phase,
        delta,
        point,
    };
    dispatch(
        &mut state,
        GraphAction::Measure {
            size: [400.0, 300.0],
        },
    );
    assert_eq!(dispatch(&mut state, double.clone()), None);

    dispatch(
        &mut state,
        drag(GraphDrag::Begin, GraphPoint::default(), point),
    );
    dispatch(
        &mut state,
        drag(GraphDrag::End, GraphPoint { x: 4.0, y: 0.0 }, point),
    );
    assert_eq!(
        dispatch(&mut state, double.clone()),
        Some(GraphAction::Viewport {
            viewport: viewport.zoom_for(er, 2.0, point[0], point[1]),
        })
    );
    assert_eq!(dispatch(&mut state, double.clone()), None);

    for (delta, where_at) in [
        (GraphPoint { x: 5.0, y: 0.0 }, point),
        (GraphPoint::default(), [400.0, 90.0]),
        (GraphPoint::default(), [f32::NAN, 90.0]),
    ] {
        dispatch(
            &mut state,
            drag(GraphDrag::Begin, GraphPoint::default(), point),
        );
        dispatch(&mut state, drag(GraphDrag::End, delta, where_at));
        assert_eq!(dispatch(&mut state, double.clone()), None);
    }

    dispatch(
        &mut state,
        drag(GraphDrag::Begin, GraphPoint::default(), point),
    );
    assert_eq!(
        dispatch(
            &mut state,
            drag(GraphDrag::Cancel, GraphPoint { x: 20.0, y: 5.0 }, point)
        ),
        Some(GraphAction::Viewport { viewport })
    );
    assert_eq!(dispatch(&mut state, double.clone()), None);
    assert_eq!(
        send(
            &mut state,
            GraphViewportPolicy::Standard,
            7,
            7,
            double.clone()
        ),
        Some(double)
    );
}

#[test]
fn replacing_the_owner_resets_gestures_without_accepting_late_events() {
    let policy = GraphViewportPolicy::Standard;
    let mut state = GraphInteraction::default();
    send(
        &mut state,
        policy,
        1,
        1,
        GraphAction::Measure {
            size: [500.0, 300.0],
        },
    );
    send(
        &mut state,
        policy,
        1,
        1,
        GraphAction::ActivateAnchor {
            anchor: anchor("a"),
        },
    );
    let drag = |phase| GraphAction::DragNode {
        node: "a".into(),
        position: GraphPoint { x: 10.0, y: 20.0 },
        zoom: 1.0,
        phase,
        delta: GraphPoint { x: 5.0, y: 5.0 },
    };
    send(&mut state, policy, 1, 1, drag(GraphDrag::Begin));
    assert!(state.gesture_active());

    assert_eq!(send(&mut state, policy, 1, 2, drag(GraphDrag::End)), None);
    assert!(state.gesture_active());
    assert_eq!(state.armed, Some(anchor("a")));

    assert_eq!(
        send(
            &mut state,
            policy,
            2,
            2,
            GraphAction::Measure {
                size: [300.0, 180.0]
            },
        ),
        None
    );
    assert_eq!(state.size(), [300.0, 180.0]);
    assert!(!state.gesture_active());
    assert_eq!(state.armed, None);
    assert!(state.link_preview(1).is_none());
    assert_eq!(
        send(&mut state, policy, 2, 1, drag(GraphDrag::Cancel)),
        None
    );
    assert_eq!(send(&mut state, policy, 2, 2, drag(GraphDrag::Move)), None);
}

#[test]
fn overlapping_destination_ports_cannot_commit_an_ambiguous_link() {
    let policy = GraphViewportPolicy::Standard;
    let mut state = GraphInteraction::default();
    let source = anchor("from");
    let first = anchor("one");
    let second = anchor("two");
    let dispatch = |state: &mut GraphInteraction, action| send(state, policy, 4, 4, action);
    dispatch(
        &mut state,
        GraphAction::MeasureCanvas {
            rect: [0.0, 0.0, 400.0, 300.0],
        },
    );
    for dest in [&first, &second] {
        dispatch(
            &mut state,
            GraphAction::MeasureAnchor {
                anchor: dest.clone(),
                rect: [200.0, 100.0, 20.0, 20.0],
            },
        );
    }
    let drag = |phase, point, distance, available: Rc<[GraphAnchor]>| GraphAction::DragAnchor {
        from: source.clone(),
        phase,
        point,
        distance,
        available,
    };
    let ambiguous: Rc<[GraphAnchor]> = vec![source.clone(), first.clone(), second].into();
    dispatch(
        &mut state,
        drag(GraphDrag::Begin, [0.0, 0.0], 0.0, ambiguous.clone()),
    );
    assert_eq!(
        dispatch(
            &mut state,
            drag(GraphDrag::End, [210.0, 110.0], 200.0, ambiguous),
        ),
        None
    );
    assert!(!state.gesture_active());
    assert!(state.link_preview(4).is_none());

    let unique: Rc<[GraphAnchor]> = vec![source.clone(), first.clone()].into();
    dispatch(
        &mut state,
        drag(GraphDrag::Begin, [0.0, 0.0], 0.0, unique.clone()),
    );
    assert_eq!(
        dispatch(
            &mut state,
            drag(GraphDrag::End, [210.0, 110.0], 200.0, unique),
        ),
        Some(GraphAction::Link {
            from: source,
            to: first,
        })
    );
}
