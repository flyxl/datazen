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
    assert!(svg.contains("<path transform") && !svg.contains("<text") && !svg.contains("href="));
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

#[test]
fn read_only_svg_exports_ports_for_exact_unique_rows_in_original_side_order() {
    use crate::graph_canvas::GraphColumn;
    let make_node = |id: &str, x, column_ids: &[&str]| GraphNode {
        id: id.into(),
        title: id.into(),
        position: GraphPoint { x, y: 10.0 },
        columns: column_ids
            .iter()
            .map(|name| GraphColumn {
                id: (*name).into(),
                label: (*name).into(),
                kind: None,
                checked: None,
                linkable: false,
            })
            .collect(),
        summary: None,
        selected: false,
        removable: false,
    };
    let nodes = vec![
        make_node("a", 0.0, &["dup", "dup", "id"]),
        make_node("b", 300.0, &["id"]),
    ];
    let edges: Vec<_> = [Some("id"), Some("dup"), None, Some("stale")]
        .into_iter()
        .enumerate()
        .map(|(i, name)| GraphEdge {
            id: i.to_string(),
            from: GraphAnchor {
                node: "a".into(),
                column: name.map(String::from),
            },
            to: GraphAnchor {
                node: "b".into(),
                column: Some("id".into()),
            },
            label: None,
            selectable: false,
            selected: false,
        })
        .collect();
    let decor = GraphDecorations {
        read_only_ports: true,
        edge_routes: Some(std::rc::Rc::new(
            edges
                .iter()
                .map(|e| (e.id.clone(), vec![[200.0, 40.0], [300.0, 40.0]]))
                .collect(),
        )),
        ..GraphDecorations::default()
    };
    let view = GraphView {
        owner: 1,
        key_prefix: "er".into(),
        viewport: GraphViewport::default(),
        nodes,
        edges,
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
    let svg = viewport_svg(&view, palette, &decor, [639.0, 464.0]).unwrap();
    let row_ports: Vec<_> = svg
        .match_indices("<circle")
        .map(|(start, _)| svg[start..].split('>').next().unwrap())
        .filter(|circle| circle.contains("r=\"2.9\""))
        .map(|circle| circle.split(" stroke-width").next().unwrap())
        .collect();
    assert_eq!(
        row_ports,
        [
            "<circle cx=\"0.00\" cy=\"86.50\" r=\"2.9\"",
            "<circle cx=\"200.00\" cy=\"86.50\" r=\"2.9\"",
            "<circle cx=\"300.00\" cy=\"48.50\" r=\"2.9\"",
            "<circle cx=\"500.00\" cy=\"48.50\" r=\"2.9\"",
        ]
    );
    assert_eq!(
        svg.matches("r=\"3.2\"").count(),
        4,
        "header ports remain separate"
    );
    let bytes =
        render_viewport_export(&view, palette, &decor, [639.0, 464.0], ExportFormat::Svg).unwrap();
    assert_eq!(svg.as_bytes(), bytes.as_slice());
}
