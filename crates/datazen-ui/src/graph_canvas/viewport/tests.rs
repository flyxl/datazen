use super::*;
use crate::graph_canvas::{minimap::Minimap, GraphPoint};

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
        columns: Vec::new(),
        summary: None,
        selected: false,
        removable: false,
    }
}

fn world_at(viewport: GraphViewport, screen: [f32; 2]) -> [f32; 2] {
    [
        (screen[0] - viewport.pan_x) / viewport.zoom,
        (screen[1] - viewport.pan_y) / viewport.zoom,
    ]
}

#[test]
fn zoom_preserves_the_world_point_at_both_policy_limits() {
    let view = GraphViewport {
        pan_x: 40.0,
        pan_y: -18.0,
        zoom: 1.5,
    };
    let point = [300.0, 160.0];
    let world = world_at(view, point);
    for (policy, limits) in [
        (GraphViewportPolicy::Standard, [0.3, 2.0]),
        (GraphViewportPolicy::EntityRelationship, [0.1, 10.0]),
    ] {
        for (factor, expected) in [(0.001, limits[0]), (100.0, limits[1])] {
            let next = view.zoom_for(policy, factor, point[0], point[1]);
            assert_eq!(next.zoom, expected);
            let world_after = world_at(next, point);
            for i in 0..2 {
                assert!((world_after[i] - world[i]).abs() < 0.001);
            }
        }
        for invalid in [0.0, -1.0, f32::INFINITY, f32::NAN] {
            assert_eq!(view.zoom_for(policy, invalid, point[0], point[1]), view);
        }
    }
}

#[test]
fn standard_wheel_pans_unless_modified_while_er_wheel_zooms() {
    let view = GraphViewport {
        pan_x: 40.0,
        pan_y: -18.0,
        zoom: 1.0,
    };
    let at = [300.0, 160.0];
    let delta = [14.0, -12.0];
    let standard = GraphViewportPolicy::Standard;
    let er = GraphViewportPolicy::EntityRelationship;
    assert_eq!(
        standard.wheel(view, false, delta, at),
        GraphViewport {
            pan_x: 26.0,
            pan_y: -6.0,
            zoom: 1.0,
        }
    );
    let zoomed = er.wheel(view, false, delta, at);
    assert!(zoomed.zoom > view.zoom);
    assert_eq!(standard.wheel(view, true, delta, at), zoomed);
}

#[test]
fn fit_includes_external_edge_routes_and_keeps_empty_and_invalid_viewports_unchanged() {
    let nodes = [node("a", 0.0, 0.0)];
    let size = [500.0, 350.0];
    let routes = HashMap::from([("fk".to_owned(), vec![[-50.0, -25.0], [375.0, 160.0]])]);
    let policy = GraphViewportPolicy::Standard;
    let cards_only = GraphViewport::fit_for(policy, size, &nodes, METRICS);
    let whole_scene = GraphViewport::fit_graph(policy, size, &nodes, METRICS, &routes);
    assert_eq!(cards_only.zoom, 2.0);
    assert!((whole_scene.zoom - 452.0 / 425.0).abs() < 0.001);
    for point in &routes["fk"] {
        let x = point[0] * whole_scene.zoom + whole_scene.pan_x;
        let y = point[1] * whole_scene.zoom + whole_scene.pan_y;
        assert!((23.999..=476.001).contains(&x));
        assert!((23.999..=326.001).contains(&y));
    }

    assert_eq!(
        GraphViewport::fit_graph(policy, size, &[], METRICS, &routes),
        GraphViewport::default()
    );
    for invalid in [[0.0, 350.0], [500.0, -1.0], [f32::NAN, 350.0]] {
        assert_eq!(
            GraphViewport::fit_graph(policy, invalid, &nodes, METRICS, &routes),
            GraphViewport::default()
        );
    }
}

#[test]
fn minimap_center_uses_the_same_zoom_limits_and_world_position() {
    let nodes = [node("a", 0.0, 0.0), node("b", 300.0, 120.0)];
    let map = Minimap::new(&nodes, METRICS, [200.0, 150.0]).unwrap();
    let world = [300.0, 120.0];
    let target = map.project(world);
    let size = [500.0, 350.0];
    for (policy, max) in [
        (GraphViewportPolicy::Standard, 2.0),
        (GraphViewportPolicy::EntityRelationship, 10.0),
    ] {
        let view = map.center(target, size, 99.0, policy).unwrap();
        assert_eq!(view.zoom, max);
        let recovered = world_at(view, [size[0] * 0.5, size[1] * 0.5]);
        for i in 0..2 {
            assert!((recovered[i] - world[i]).abs() < 0.001);
        }
    }
}
