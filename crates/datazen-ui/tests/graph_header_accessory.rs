use datazen_ui::graph_canvas::{
    GraphAction, GraphDecorations, GraphDrag, GraphHeaderAccessory, GraphNode, GraphPalette,
    GraphPoint, GraphPort, GraphView, GraphViewport, render_decorated_graph,
};
use rune::{Color, El, Env, Key, KeyEvent, Mods, Runtime, TextEdit, text_input, tok::type_};
use std::rc::Rc;

struct State {
    accessory: bool,
    owner: u64,
    draft: TextEdit,
    discard: TextEdit,
    receipts: Vec<String>,
    submitted: Vec<String>,
    gestures: Vec<GraphAction>,
}
fn frame(s: &State, _: &mut rune::Cx<State>) -> El {
    const MOUNT: u64 = 1;
    let child: GraphHeaderAccessory = {
        let input = s.draft.clone();
        Rc::new(move |id| (id == "fq:name/a").then(|| {
            text_input(&input, type_::LABEL).key("fixture-header-edit").w(80.0).h(22.0)
                .single_line().on_edit(|s: &mut State| {
                    if s.owner == MOUNT { &mut s.draft } else { &mut s.discard }
                })
                .on_input_change(|s: &mut State,_| {
                    if s.owner == MOUNT {s.receipts.push(s.draft.text.clone());}
                })
                .on_submit(|s: &mut State,_| {
                    if s.owner == MOUNT {s.submitted.push(s.draft.text.clone());}
                })
        }))
    };
    let model = GraphView {
        owner:MOUNT,key_prefix:"probe".into(),viewport:GraphViewport::default(),
        nodes:vec![GraphNode{id:"fq:name/a".into(),title:"Table A".into(),
            position:GraphPoint{x:20.0,y:20.0},columns:vec![],summary:Some("body".into()),
            selected:false,removable:false}],
        edges:vec![],armed:None,link_preview:None,
    };
    let port=GraphPort {
        event: Rc::new(|s:&mut State,e,_| match e.action {
            GraphAction::DragNode{..}|GraphAction::DragViewport{..}|GraphAction::Select{..} if s.owner==e.owner=>s.gestures.push(e.action),
            _=>{},
        }),
        decorate_node:None,
    };
    render_decorated_graph(&model,
        GraphPalette{background:Color::WHITE,card:Color::WHITE,text:Color::BLACK,muted:Color::BLACK,accent:Color::BLACK},
        port,&GraphDecorations{header_accessory:s.accessory.then_some(child),..Default::default()})
}
fn mount(accessory:bool)->Runtime<State>{
    let state=State{accessory,owner:1,draft:TextEdit::new(String::new()),discard:TextEdit::new(String::new()),
        receipts:vec![],submitted:vec![],gestures:vec![]};
    let mut rt=Runtime::new(state,frame,(760.0,500.0),Env{system_dark:false,scale:1.0});
    rt.frame(1.0);
    rt
}
fn drag(rt:&mut Runtime<State>,x:f32,y:f32){
    rt.pointer_down(x,y);rt.pointer_move(x+12.0,y+2.0);rt.pointer_up(x+12.0,y+2.0);rt.frame(0.0);
}

#[test]
fn owned_input_receives_live_text_without_selection_or_graph_drag_and_title_can_drag() {
    let mut rt=mount(true);
    let (x,y)=rt.find("fixture-header-edit").expect("actual text input");
    rt.pointer_down(x,y);rt.pointer_up(x,y);
    rt.frame(0.0);
    rt.key(KeyEvent{key:Key::Text("a".into()),mods:Mods::default()});
    rt.frame(0.0);
    assert_eq!(rt.state.draft.text,"a");
    assert_eq!(rt.state.receipts,["a"]);
    assert!(rt.state.submitted.is_empty());
    drag(&mut rt,x-8.0,y);
    assert!(rt.state.gestures.is_empty(),"input selection must not reach graph drag or card selection");
    rt.key(KeyEvent{key:Key::Enter,mods:Mods::default()});
    rt.frame(0.0);
    assert_eq!(rt.state.submitted,["a"]);
    // Keep the old mounted event closure momentarily, then retire its owner.
    rt.state.owner=2;
    rt.key(KeyEvent{key:Key::Text("z".into()),mods:Mods::default()});
    rt.frame(0.0);
    assert_eq!(rt.state.draft.text,"a");
    assert_eq!(rt.state.receipts,["a"],"stale input must not publish to active owner");
    assert_eq!(rt.state.submitted,["a"]);

    let mut rt=mount(true);
    let (tx,ty)=rt.find("probe-drag-title-fq:name/a").expect("title drag strip");
    drag(&mut rt,tx,ty);
    assert!(rt.state.gestures.iter().any(|event|matches!(event,
        GraphAction::DragNode{node,phase:GraphDrag::Move,..} if node=="fq:name/a")));
}
#[test]
fn default_card_keeps_existing_whole_card_drag_and_title_key(){
    let mut rt=mount(false);
    assert!(rt.find("probe-drag-title-fq:name/a").is_none());
    assert!(rt.find("probe-title-fq:name/a").is_some());
    let (x,y)=rt.find("probe-box-fq:name/a").expect("default card");
    drag(&mut rt,x,y+9.0);
    assert!(rt.state.gestures.iter().any(|event|matches!(event,
        GraphAction::DragNode{node,phase:GraphDrag::Move,..} if node=="fq:name/a")));
}
