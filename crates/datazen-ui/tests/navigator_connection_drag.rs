
use datazen_ui::views::navigator::build_flat_rows::deps::locator::{
    PINNED_GROUP_KEY, RECENT_GROUP_KEY,
};
use datazen_ui::views::navigator::use_connection_drag::{
    ConnectionDragMachine, ConnectionDropTarget, DragConnectionSnapshot, DragEffect, DragFeedback,
    GroupDropTarget,
};

fn conn(id: &str, group: Option<&str>) -> DragConnectionSnapshot {
    DragConnectionSnapshot {
        id: id.to_owned(),
        name: format!("Conn {id}"),
        group: group.map(str::to_owned),
    }
}

fn conns() -> Vec<DragConnectionSnapshot> {
    vec![
        conn("c1", Some("team-a")),
        conn("c2", Some("team-a")),
        conn("c3", None),
        conn("c4", Some("team-b")),
    ]
}

fn drag_a_over_top_of_b() -> ConnectionDragMachine {
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c1", &conns());
    let _ = m.drag_over("c2", Some("team-a"), 10.0, 0.0, 28.0);
    m
}


#[test]
fn drag_start_publishes_the_payload_and_shows_the_named_ghost() {
    let mut m = ConnectionDragMachine::default();
    let effects = m.drag_start("c2", &conns());
    assert_eq!(
        effects,
        vec![
            DragEffect::SetDragPayload {
                conn_id: "c2".to_owned()
            },
            DragEffect::ShowDragGhost {
                label: "Conn c2".to_owned(),
                offset_x: 16.0,
                offset_y: 14.0,
            },
        ]
    );
    assert_eq!(m.drag_conn_id(), Some("c2"));
}

#[test]
fn drag_start_falls_back_to_the_id_when_the_connection_is_unknown() {
    let mut m = ConnectionDragMachine::default();
    let effects = m.drag_start("gone", &conns());
    assert_eq!(
        effects[1],
        DragEffect::ShowDragGhost {
            label: "gone".to_owned(),
            offset_x: 16.0,
            offset_y: 14.0,
        }
    );
}

#[test]
fn drag_end_clears_everything_and_hides_the_ghost() {
    let mut m = drag_a_over_top_of_b();
    assert!(m.drop_target().is_some());
    let effects = m.drag_end();
    assert_eq!(effects, vec![DragEffect::HideDragGhost]);
    assert_eq!(m.drag_conn_id(), None);
    assert!(m.drop_target().is_none());
    assert!(m.group_drop_target().is_none());
}


#[test]
fn drag_over_above_the_midline_targets_before_and_below_targets_after() {
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c1", &conns());
    assert_eq!(
        m.drag_over("c2", Some("team-a"), 5.0, 0.0, 28.0),
        DragFeedback::AllowMove
    );
    assert_eq!(
        m.drop_target(),
        Some(&ConnectionDropTarget {
            id: "c2".to_owned(),
            before: true,
            target_group: Some("team-a".to_owned()),
        })
    );
    assert_eq!(
        m.drag_over("c2", Some("team-a"), 14.0, 0.0, 28.0),
        DragFeedback::AllowMove
    );
    assert_eq!(m.drop_target().unwrap().before, false);
}

#[test]
fn drag_over_keeps_the_previous_object_when_nothing_changed() {
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c1", &conns());
    let _ = m.drag_over("c2", Some("team-a"), 5.0, 0.0, 28.0);
    let before = m.drop_target().unwrap().clone();
    let _ = m.drag_over("c2", Some("team-a"), 6.0, 0.0, 28.0);
    assert_eq!(m.drop_target(), Some(&before));
}

#[test]
fn a_row_drag_over_clears_the_group_target() {
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c1", &conns());
    let _ = m.group_drag_over("team-b", false);
    assert!(m.group_drop_target().is_some());
    let _ = m.drag_over("c2", Some("team-a"), 5.0, 0.0, 28.0);
    assert!(m.group_drop_target().is_none());
}

#[test]
fn drag_over_the_dragged_row_itself_is_ignored_and_clears_the_target() {
    let mut m = drag_a_over_top_of_b();
    assert!(m.drop_target().is_some());
    assert_eq!(
        m.drag_over("c1", Some("team-a"), 5.0, 0.0, 28.0),
        DragFeedback::Ignore
    );
    assert!(m.drop_target().is_none());
    let mut idle = ConnectionDragMachine::default();
    assert_eq!(
        idle.drag_over("c2", Some("team-a"), 5.0, 0.0, 28.0),
        DragFeedback::Ignore
    );
    assert!(idle.drop_target().is_none());
}

#[test]
fn the_reserved_sections_refuse_the_drop_without_clearing_the_group_target_first() {
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c1", &conns());
    assert_eq!(
        m.drag_over("c2", Some(RECENT_GROUP_KEY), 5.0, 0.0, 28.0),
        DragFeedback::RejectNone
    );
    assert!(m.drop_target().is_none());
    let _ = m.group_drag_over("team-b", false);
    assert_eq!(
        m.drag_over("c2", Some(PINNED_GROUP_KEY), 5.0, 0.0, 28.0),
        DragFeedback::RejectNone
    );
    assert!(m.group_drop_target().is_none());
    assert!(m.drop_target().is_none());
}

#[test]
fn row_dragleave_and_group_dragleave_are_deliberate_no_ops() {
    let mut m = drag_a_over_top_of_b();
    let target = m.drop_target().unwrap().clone();
    m.drag_leave_row();
    assert_eq!(m.drop_target(), Some(&target));
    m.group_drag_leave();
    assert_eq!(m.drop_target(), Some(&target));
}


#[test]
fn group_drag_over_sets_the_group_target_and_clears_the_row_target() {
    let mut m = drag_a_over_top_of_b();
    assert!(m.drop_target().is_some());
    assert_eq!(m.group_drag_over("team-b", false), DragFeedback::AllowMove);
    assert!(m.drop_target().is_none());
    assert_eq!(
        m.group_drop_target(),
        Some(&GroupDropTarget {
            group_name: "team-b".to_owned(),
            empty: false,
        })
    );
    assert_eq!(m.group_drag_over("team-b", true), DragFeedback::AllowMove);
    assert_eq!(m.group_drop_target().unwrap().empty, true);
    assert_eq!(m.group_drag_over("team-b", true), DragFeedback::AllowMove);

    let mut idle = ConnectionDragMachine::default();
    assert_eq!(idle.group_drag_over("team-b", false), DragFeedback::Ignore);
    assert!(idle.group_drop_target().is_none());
}

#[test]
fn a_group_drop_moves_the_connection_and_refreshes_every_window() {
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c3", &conns());
    let _ = m.group_drag_over("team-b", false);
    let effects = m.group_drop(None, "team-b", &conns()).expect("our drop");
    assert_eq!(
        effects,
        vec![
            DragEffect::MoveConnectionToGroup {
                conn_id: "c3".to_owned(),
                group: Some("team-b".to_owned()),
            },
            DragEffect::FetchConnections,
            DragEffect::EmitConnectionsChanged,
        ]
    );
    assert_eq!(m.drag_conn_id(), None);
    assert!(m.drop_target().is_none());
    assert!(m.group_drop_target().is_none());
}

#[test]
fn a_group_drop_on_an_empty_group_name_moves_to_ungrouped() {
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c1", &conns());
    let effects = m.group_drop(None, "", &conns()).expect("our drop");
    assert_eq!(
        effects[0],
        DragEffect::MoveConnectionToGroup {
            conn_id: "c1".to_owned(),
            group: None
        }
    );
}

#[test]
fn a_foreign_drop_on_a_group_passes_through_untouched() {
    let mut m = ConnectionDragMachine::default();
    assert!(m.group_drop(None, "team-b", &conns()).is_none());
    assert!(m
        .group_drop(Some("public.users"), "team-b", &conns())
        .is_none());
    assert!(m.group_drop(Some("gone"), "team-b", &conns()).is_none());
    assert!(m.group_drop(None, "team-b", &conns()).is_none());
}

#[test]
fn the_transfer_payload_only_counts_when_it_names_a_live_connection() {
    let mut m = ConnectionDragMachine::default();
    let effects = m
        .group_drop(Some("c4"), "team-a", &conns())
        .expect("foreign but live");
    assert_eq!(
        effects[0],
        DragEffect::MoveConnectionToGroup {
            conn_id: "c4".to_owned(),
            group: Some("team-a".to_owned())
        }
    );
}

#[test]
fn the_in_memory_id_wins_when_the_transfer_disagrees() {
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c1", &conns());
    let effects = m
        .group_drop(Some("c2"), "team-b", &conns())
        .expect("our drop");
    assert_eq!(
        effects[0],
        DragEffect::MoveConnectionToGroup {
            conn_id: "c1".to_owned(),
            group: Some("team-b".to_owned())
        }
    );

    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c1", &conns());
    let _ = m.drag_over("c3", None, 20.0, 0.0, 28.0);
    let effects = m.drop(Some("c4"), &conns()).expect("our drop");
    assert!(matches!(
        &effects[0],
        DragEffect::ReorderConnections { ordered_ids }
            if ordered_ids == &["c2", "c3", "c1", "c4"].map(|s| s.to_owned()).to_vec()
    ));
}


#[test]
fn the_pinned_and_recent_section_headers_swallow_the_drag() {
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c1", &conns());
    assert_eq!(m.section_drag_over("pinned"), DragFeedback::RejectNone);
    assert_eq!(m.section_drag_over("recent"), DragFeedback::RejectNone);
    assert_eq!(m.section_drag_over("team-a"), DragFeedback::Ignore);
    let mut idle = ConnectionDragMachine::default();
    assert_eq!(idle.section_drag_over("pinned"), DragFeedback::Ignore);
}

#[test]
fn a_section_drop_unwinds_the_markers_without_reordering() {
    let mut m = drag_a_over_top_of_b();
    let effects = m.section_drop().expect("our drop");
    assert!(effects.is_empty());
    assert!(m.drop_target().is_none());
    assert!(m.group_drop_target().is_none());
    assert_eq!(m.drag_conn_id(), Some("c1"));
    let mut idle = ConnectionDragMachine::default();
    assert!(idle.section_drop().is_none());
}


#[test]
fn dropping_before_and_after_reorders_relative_to_the_reduced_list() {
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c1", &conns());
    let _ = m.drag_over("c3", None, 20.0, 0.0, 28.0);
    let effects = m.drop(None, &conns()).expect("our drop");
    assert_eq!(
        effects,
        vec![
            DragEffect::ReorderConnections {
                ordered_ids: vec![
                    "c2".to_owned(),
                    "c3".to_owned(),
                    "c1".to_owned(),
                    "c4".to_owned(),
                ],
            },
            DragEffect::FetchConnections,
            DragEffect::EmitConnectionsChanged,
            DragEffect::HideDragGhost,
        ]
    );

    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c4", &conns());
    let _ = m.drag_over("c3", None, 0.0, 0.0, 28.0);
    let effects = m.drop(None, &conns()).expect("our drop");
    assert_eq!(
        effects[0],
        DragEffect::ReorderConnections {
            ordered_ids: vec![
                "c1".to_owned(),
                "c2".to_owned(),
                "c4".to_owned(),
                "c3".to_owned(),
            ],
        }
    );
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c2", &conns());
    let _ = m.drag_over("c1", Some("team-a"), 27.0, 0.0, 28.0);
    let effects = m.drop(None, &conns()).expect("our drop");
    assert_eq!(
        effects[0],
        DragEffect::ReorderConnections {
            ordered_ids: vec![
                "c1".to_owned(),
                "c2".to_owned(),
                "c3".to_owned(),
                "c4".to_owned(),
            ],
        }
    );
}

#[test]
fn crossing_into_another_group_persists_the_group_before_the_reorder() {
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c3", &conns());
    let _ = m.drag_over("c4", Some("team-b"), 0.0, 0.0, 28.0);
    let effects = m.drop(None, &conns()).expect("our drop");
    assert_eq!(
        effects[0],
        DragEffect::SaveConnectionGroup {
            conn_id: "c3".to_owned(),
            group: Some("team-b".to_owned()),
        }
    );
    assert!(matches!(effects[1], DragEffect::ReorderConnections { .. }));
}

#[test]
fn dropping_into_the_same_group_does_not_persist_a_group() {
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c1", &conns());
    let _ = m.drag_over("c2", Some("team-a"), 0.0, 0.0, 28.0);
    let effects = m.drop(None, &conns()).expect("our drop");
    assert!(matches!(effects[0], DragEffect::ReorderConnections { .. }));

    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c3", &conns());
    let _ = m.drag_over("c3x", None, 0.0, 0.0, 28.0);
    let conns2 = vec![conn("c3", None), conn("c5", None)];
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c3", &conns2);
    let _ = m.drag_over("c5", None, 0.0, 0.0, 28.0);
    let effects = m.drop(None, &conns2).expect("our drop");
    assert!(matches!(effects[0], DragEffect::ReorderConnections { .. }));
}

#[test]
fn a_cross_group_drop_onto_the_ungrouped_section_clears_the_group() {
    let conns2 = vec![conn("c1", Some("team-a")), conn("c2", None)];
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c1", &conns2);
    let _ = m.drag_over("c2", Some(""), 0.0, 0.0, 28.0);
    let effects = m.drop(None, &conns2).expect("our drop");
    assert_eq!(
        effects[0],
        DragEffect::SaveConnectionGroup {
            conn_id: "c1".to_owned(),
            group: None
        }
    );
}

#[test]
fn a_drop_with_no_target_or_a_noop_reorder_still_unwinds_the_drag() {
    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c1", &conns());
    let effects = m.drop(None, &conns()).expect("our drop");
    assert_eq!(effects, vec![DragEffect::HideDragGhost]);
    assert_eq!(m.drag_conn_id(), None);

    let mut m = ConnectionDragMachine::default();
    let _ = m.drag_start("c1", &conns());
    let _ = m.drag_over("c2", Some("team-a"), 0.0, 0.0, 28.0);
    let shrunk = vec![conn("c2", Some("team-a")), conn("c3", None)];
    let effects = m.drop(None, &shrunk).expect("our drop");
    assert_eq!(effects, vec![DragEffect::HideDragGhost]);

    let mut m = ConnectionDragMachine::default();
    let effects = m
        .drop(Some("public.users"), &conns())
        .expect("container consumes");
    assert_eq!(effects, vec![DragEffect::HideDragGhost]);
    assert_eq!(m.drag_conn_id(), None);
}


#[test]
fn the_container_may_clear_a_target_it_never_saw_set() {
    let mut m = drag_a_over_top_of_b();
    m.set_drop_target(None);
    assert!(m.drop_target().is_none());
    let _ = m.group_drag_over("team-b", false);
    m.set_group_drop_target(None);
    assert!(m.group_drop_target().is_none());
}

#[test]
fn mounted_rows_dispatch_drag_targets_and_manage_pin_to_the_host() {
    use datazen_ui::test_support::*;
    use datazen_ui_api::native_connection_folders::*;
    use std::{cell::RefCell, rc::Rc};

    struct Host {
        view: Rc<RefCell<NativeFolderView>>,
        edits: Rc<RefCell<Vec<NativeNavigatorEdit>>>,
        stale: Rc<RefCell<Vec<(NativeFolderView, NativeNavigatorEdit)>>>,
    }

    impl NativeConnectionFolders for Host {
        fn snapshot(&self) -> Result<NativeFolderView, NativeFolderError> {
            Ok(self.view.borrow().clone())
        }
        fn begin(&self, _: NativeFolderIntent) -> Result<NativeFolderDraft, NativeFolderError> {
            Err(NativeFolderError::Unavailable)
        }
        fn cancel(&self, _: &str) {}
        fn submit(&self, _: &str, _: &str) -> Result<NativeFolderOutcome, NativeFolderError> {
            Err(NativeFolderError::Unavailable)
        }
        fn edit_navigator(
            &self,
            expected: &NativeFolderView,
            edit: &NativeNavigatorEdit,
        ) -> Result<NativeFolderOutcome, NativeFolderError> {
            if &*self.view.borrow() != expected {
                self.stale.borrow_mut().push((expected.clone(), edit.clone()));
                return Ok(NativeFolderOutcome::Stale);
            }
            self.edits.borrow_mut().push(edit.clone());
            Ok(NativeFolderOutcome::Unchanged)
        }
    }

    datazen_ui_api::default_desktop_ports!(Host);

    impl datazen_ui_api::ports::ConnectionPort for Host {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(conns()
                .into_iter()
                .map(|row| ConnectionProfile {
                    id: row.id,
                    name: row.name,
                    engine: "sqlite".into(),
                    host: None,
                })
                .collect())
        }

        fn native_connection_folders(&self) -> Option<&dyn NativeConnectionFolders> {
            Some(self)
        }
    }

    impl datazen_ui_api::ports::TablePort for Host {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("Navigator pin/reorder must not open a connection")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("Navigator pin/reorder must not write rows")
        }
    }

    impl DesktopAdapter for Host {}

    let edits = Rc::new(RefCell::new(Vec::new()));
    let view_snapshot = NativeFolderView {
        deletable_names: Vec::new(),
        names: vec!["team-a".into(), "team-b".into()],
        memberships: conns()
            .iter()
            .filter_map(|row| Some((row.id.clone(), row.group.clone()?)))
            .collect(),
        navigator: Some(
            conns()
                .into_iter()
                .map(|row| NativeNavigatorEntry {
                    id: row.id,
                    group: row.group,
                    pinned: false,
                    last_connected_at: None,
                })
                .collect(),
        ),
    };
    let external_view = Rc::new(RefCell::new(view_snapshot.clone()));
    let stale = Rc::new(RefCell::new(Vec::new()));
    let mut state = AppState::default();
    state.desktop = Box::new(Host {
        view: external_view.clone(),
        edits: edits.clone(),
        stale: stale.clone(),
    });
    state.sync_desktop_connections();
    let mut rt = Runtime::new(
        state,
        view,
        (1200.0, 800.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    let settle = |rt: &mut Runtime<AppState>| {
        for _ in 0..6 {
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
    };
    settle(&mut rt);
    let (x, y) = rt.find("nav-conn-c2").expect("source");
    let (tx, ty) = rt.find("nav-conn-c1").expect("target");
    rt.pointer_down(x, y);
    settle(&mut rt);
    rt.pointer_move(tx, ty - 5.0);
    settle(&mut rt);
    assert!(rt.find("nav-conn-drop-before").is_some());
    assert!(rt.find("datazen-drag-ghost").is_some());
    rt.pointer_up(tx, ty - 5.0);
    settle(&mut rt);
    assert_eq!(
        edits.borrow().as_slice(),
        [NativeNavigatorEdit::Move {
            id: "c2".into(),
            group: Some("team-a".into()),
            ordered_ids: Some(
                ["c2", "c1", "c3", "c4"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect()
            ),
        }]
    );
    assert!(rt.find("nav-conn-drop-before").is_none());
    assert!(rt.find("datazen-drag-ghost").is_none());

    let (x, y) = rt.find("nav-conn-c2").expect("source for menu");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    let click = |rt: &mut Runtime<AppState>, key| {
        let (x, y) = rt.find(key).expect(key);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    };
    click(&mut rt, "navigator-manage-connection");
    click(&mut rt, "navigator-pin-connection");
    assert_eq!(
        edits.borrow().last(),
        Some(&NativeNavigatorEdit::Pin {
            id: "c2".into(),
            pinned: true
        })
    );
    assert_eq!(edits.borrow().len(), 2);
    assert!(stale.borrow().is_empty());

    let (x, y) = rt.find("nav-conn-c2").expect("new menu opening");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    click(&mut rt, "navigator-manage-connection");
    {
        let mut view = external_view.borrow_mut();
        view.names.push("external-change".into());
        view.navigator.as_mut().unwrap()
            .iter_mut().find(|entry| entry.id == "c2").unwrap().pinned = true;
    }
    let externally_changed = external_view.borrow().clone();
    click(&mut rt, "navigator-pin-connection");
    assert_eq!(edits.borrow().len(), 2, "stale menu does not apply another edit");
    assert_eq!(
        stale.borrow().as_slice(),
        [(view_snapshot, NativeNavigatorEdit::Pin {
            id: "c2".into(),
            pinned: true,
        })],
        "the old menu carries the exact old inventory and displayed pin value"
    );
    assert_eq!(*external_view.borrow(), externally_changed);
}
