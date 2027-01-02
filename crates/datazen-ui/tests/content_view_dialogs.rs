
use datazen_ui::{AppState, Section, view};
use datazen_ui_api::{DemoAdapter, WorkspaceApi};
use rune::{Env, Runtime};

const DIALOGS: &[&str] = &[
    "content-view-dialogs",
    "content-view-export-dialog",
    "data-export-dialog",
    "batch-export-dialog",
    "content-view-import-dialog",
    "content-view-sql-file-dialog",
    "admin-create-dialog",
    "content-view-create-user-dialog",
];

fn assert_unrequested_dialogs_absent(state: AppState, size: (f32, f32), dark: bool) {
    let mut runtime = Runtime::new(state, view, size, Env { system_dark: dark, scale: 1.0 });
    runtime.frame(0.0);
    assert!(!runtime.elements().is_empty(), "actual application is mounted");
    for key in DIALOGS {
        assert!(!runtime.elements().iter().any(|node| node.key.as_deref() == Some(*key) && !node.exiting), "{key} unexpectedly mounted at {size:?}, dark={dark}");
    }
}

#[test]
fn disconnected_application_has_no_unrequested_connection_dialogs() {
    for size in [(960.0, 640.0), (1440.0, 816.0)] {
        for dark in [false, true] {
            assert_unrequested_dialogs_absent(AppState::default(), size, dark);
        }
    }
}

#[test]
fn connected_demo_table_has_no_unrequested_connection_dialogs() {
    for size in [(960.0, 640.0), (1440.0, 816.0)] {
        for dark in [false, true] {
            let mut state = AppState::default();
            state.desktop = Box::new(DemoAdapter::default());
            state.workspace.connect("local").unwrap();
            state.active = Section::Workspace;
            state.open_table_tab("customers").unwrap();
            assert_eq!(state.table.active.grid.total_rows(), 40);
            assert_unrequested_dialogs_absent(state, size, dark);
        }
    }
}
