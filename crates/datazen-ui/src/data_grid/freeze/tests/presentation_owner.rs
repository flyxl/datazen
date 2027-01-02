//! Production-mounted Detail action and real column-header owner contract.
//! The fixture supplies only a read-only settings port; no writer is invoked.
use super::*;
use crate::data_grid::native_column_presentation as presentation;
use datazen_ui_api::native_navigator_objects::EditorProfile;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use std::cell::Cell;

struct PresentationGrid {
    reads: Rc<Cell<u32>>,
    writes: Rc<Cell<u32>>,
}

datazen_ui_api::default_desktop_ports!(PresentationGrid, except PreferencesPort, QueryPort);

impl datazen_ui_api::ports::ConnectionPort for PresentationGrid {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Err("unused connection inventory".into())
    }
}
impl datazen_ui_api::ports::QueryPort for PresentationGrid {
    fn native_editor_profile(&self, engine: &str) -> Option<EditorProfile<'_>> {
        crate::data_grid::tests::editor_profile(engine)
    }
}
impl datazen_ui_api::ports::TablePort for PresentationGrid {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err("no extra table read in mounted owner fixture".into())
    }
    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        self.writes.set(self.writes.get() + 1);
        Err("no writes in mounted owner fixture".into())
    }
}
impl datazen_ui_api::ports::PreferencesPort for PresentationGrid {
    fn read_native_value_presentation_settings(&self) -> Result<serde_json::Value, String> {
        self.reads.set(self.reads.get() + 1);
        Ok(serde_json::json!({"version": 1, "renderers": {}}))
    }
    fn update_native_value_presentation_settings(
        &mut self,
        _: datazen_ui_api::NativeValuePresentationUpdate,
    ) -> Result<serde_json::Value, String> {
        self.writes.set(self.writes.get() + 1);
        Err("no writes in mounted owner fixture".into())
    }
}
impl DesktopAdapter for PresentationGrid {}

const DIALOG: &str = "column-presentation-dialog";
const ENTRY: &str = "detail-field-presentation-first name";

fn mounted(rt: &Runtime<AppState>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting && e.rect[2] > 0.0 && e.rect[3] > 0.0)
}

#[test]
fn actual_detail_presentation_mounts_only_for_open_current_living_column() {
    let reads = Rc::new(Cell::new(0));
    let writes = Rc::new(Cell::new(0));
    let mut state = customer_table_with_copy_data(true);
    state.desktop = Box::new(PresentationGrid {
        reads: Rc::clone(&reads),
        writes: Rc::clone(&writes),
    });
    let mut rt = Runtime::new(state, crate::view, (1440.0, 900.0), Env::new(false, 1.0));
    rt.frame(0.0);
    rt.try_click("content-toolbar-detail-toggle")
        .expect("actual Table Detail opens");
    assert!(mounted(&rt, ENTRY));
    assert!(!mounted(&rt, DIALOG), "closed actual dialog mounts nothing");
    let before = reads.get();
    let lease = column_header_lease(&rt.state).expect("actual loaded table's column owner");
    rt.try_click(ENTRY).expect("actual field action");
    assert!(
        mounted(&rt, DIALOG),
        "current living column mounts the real shared dialog"
    );
    assert_eq!(reads.get(), before + 1);
    assert_eq!(writes.get(), 0);

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(0.0);
    assert!(
        !mounted(&rt, DIALOG),
        "actual Escape closes the shared dialog"
    );
    assert!(mounted(&rt, ENTRY));
    rt.try_click(ENTRY)
        .expect("same still-current field opens again");
    assert!(mounted(&rt, DIALOG));
    assert_eq!(reads.get(), before + 2);

    // A newer table read returns a real page without the old column.
    // The previously captured owner is stale before the normal poll
    // retires its dialog. Test both that old owner and a fresh missing-
    // column request; neither can open or read presentation settings.
    rt.update(|s, _| {
        use datazen_ui_api::{NativeCellCopyKind, NativeTablePage, NativeTableRowCount};
        s.next_read_generation();
        s.grid.load_native_table_page_owned(NativeTablePage {
            page: TablePage {
                table: "customers".into(),
                columns: vec!["id".into(), "分数".into()],
                rows: vec![vec!["1".into(), "7".into()]],
                page: 0,
                page_size: 25,
                total_rows: 1,
                sort: None,
                filter: None,
                primary_key: vec!["id".into()],
                read_only: None,
            },
            column_types: vec!["INTEGER".into(), "INTEGER".into()],
            primitive_identity_proven: false,
            bounded_offset: false,
            applied_plan: None,
            row_count: NativeTableRowCount::Exact(1),
            cell_copy_kinds: vec![vec![NativeCellCopyKind::Text, NativeCellCopyKind::Text]],
        });
        s.grid.select(0, 0);
        assert_ne!(column_header_lease(s), Some(lease));
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(0.0);
    assert!(
        !mounted(&rt, DIALOG),
        "old dialog may not mount after field removal"
    );
    assert!(!mounted(&rt, ENTRY));
    rt.update(|s, _| {
        assert!(presentation::retire_stale(s));
        presentation::open_from_detail(s, lease, "first name");
        let fresh = column_header_lease(s).expect("same actual table, new loaded page");
        presentation::open_from_detail(s, fresh, "first name");
    });
    rt.frame(1.0 / 60.0);
    assert!(
        !mounted(&rt, DIALOG),
        "stale or absent field cannot reopen the real dialog"
    );
    assert_eq!(
        reads.get(),
        before + 2,
        "missing or stale targets never read preferences"
    );
    rt.try_click("content-toolbar-detail-toggle")
        .expect("actual new page Detail opens");
    assert!(!mounted(&rt, ENTRY));
    let live = "detail-field-presentation-id";
    assert!(mounted(&rt, live));
    rt.try_click(live)
        .expect("living column of the new page opens");
    assert!(mounted(&rt, DIALOG));
    assert_eq!(reads.get(), before + 3);
    assert_eq!(writes.get(), 0);
    assert_eq!(rt.state.grid.dirty_cells(), 0);
}
