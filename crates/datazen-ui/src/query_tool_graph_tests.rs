use super::*;
use crate::graph_canvas::{
    GraphAction, GraphDrag, GraphEvent, GraphNode, GraphPoint, GraphViewport,
};
use rune::Color;

struct GraphFixture(Rc<RefCell<Vec<GraphEvent>>>);

impl NativeQueryTool for GraphFixture {
    fn entry_label(&self, _: &QueryToolScope, _: BuiltinLanguage) -> Option<String> {
        Some("Graph fixture".into())
    }

    fn render(
        &self,
        _: &QueryToolContext<'_>,
        _: Theme,
        _: bool,
        _: &BindQueryToolAction<'_>,
        _: &BindQueryToolField<'_>,
    ) -> El {
        rune::row().key("fixture-legacy-graph-render")
    }

    fn render_with_graph(
        &self,
        _: &QueryToolContext<'_>,
        _: Theme,
        _: bool,
        _: &BindQueryToolAction<'_>,
        _: &BindQueryToolField<'_>,
        bind_graph: &BindQueryToolGraph<'_>,
    ) -> El {
        let view = GraphView {
            owner: 17,
            key_prefix: "fixture-graph".into(),
            viewport: GraphViewport::default(),
            nodes: vec![GraphNode {
                id: "opaque".into(),
                title: "Actual card".into(),
                position: GraphPoint { x: 40., y: 40. },
                columns: vec![],
                summary: Some("Ready".into()),
                selected: false,
                removable: false,
            }],
            edges: vec![],
            armed: None,
            link_preview: None,
        };
        bind_graph(
            &view,
            GraphPalette {
                background: Color::WHITE,
                card: Color::WHITE,
                text: Color::BLACK,
                muted: Color::BLACK,
                accent: Color::BLACK,
            },
            &GraphDecorations::default(),
        )
    }

    fn action(&mut self, _: &QueryToolContext<'_>, action: QueryToolAction) -> QueryToolEffect {
        if let Ok(event) = action.downcast::<GraphEvent>() {
            self.0.borrow_mut().push((*event).clone());
        }
        QueryToolEffect::None
    }
}

#[test]
fn optional_graph_binder_delivers_actual_dynamic_events_and_rejects_retired_mount() {
    let (mut state, _) = fixture(false);
    let events = Rc::new(RefCell::new(Vec::new()));
    state.query.query_tool.provider = Some(Box::new(GraphFixture(events.clone())));
    let mut rt = Runtime::new(state, crate::app::view, (1300., 800.), Env::new(true, 1.0));
    rt.frame(0.0);
    click(&mut rt, "query-tool-toggle", 1.0);
    assert!(rt.find("fixture-legacy-graph-render").is_none());
    let mount = rt.state.current_mount().unwrap().clone();
    let (x, y) = rt
        .find("fixture-graph-box-opaque")
        .expect("actual shared card");
    rt.pointer_down(x, y);
    rt.pointer_move(x + 30., y + 17.);
    rt.frame(2.0);
    rt.pointer_up(x + 30., y + 17.);
    rt.frame(2.1);
    assert!(events.borrow().iter().any(
        |event| event.owner == 17 && matches!(&event.action, GraphAction::MeasureCanvas { .. })
    ));
    assert!(events.borrow().iter().any(|event| event.owner == 17 && matches!(&event.action, GraphAction::DragNode { node, phase: GraphDrag::Move, delta, .. } if node == "opaque" && delta.x.abs() > 0.)));
    click(&mut rt, "query-tool-toggle", 3.0);
    assert!(rt.state.current_mount().is_none());
    let count = events.borrow().len();
    assert!(!rt.state.dispatch_query_tool(
        mount.token,
        Rc::new(GraphEvent {
            owner: 17,
            action: GraphAction::RemoveNode {
                node: "opaque".into()
            }
        })
    ));
    assert_eq!(events.borrow().len(), count);
    assert_eq!(rt.state.query.active_editor.sql.doc(), "SELECT 7;");
    assert!(rt.state.query.query_loading.is_none());
}
