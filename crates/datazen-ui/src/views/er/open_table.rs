//! ER node activation and menu. Only adapter-authorized read-only targets are exposed.
use crate::{
    i18n::t,
    types::Section,
    ui::{
        kit::kit,
        menu::{context_menu, Item},
    },
    AppState,
};
use datazen_ui_api::NativeStructureTarget;
use rune::{el, El, PointerPress};

#[derive(Default)]
pub(crate) struct State {
    nonce: u64,
    menu: Option<(NativeStructureTarget, PointerPress)>,
    // Explicit bound subtab selections, keyed by both the live ID and owner.
    // Data is the default, so only Structure needs a retained entry.
    structure_tabs: std::collections::HashMap<u32, NativeStructureTarget>,
}
impl State {
    pub(crate) fn close(&mut self) {
        self.menu = None;
    }
    pub(crate) fn forget_tab(&mut self, id: u32) {
        self.structure_tabs.remove(&id);
    }
    pub(crate) fn clear_table_views(&mut self) {
        self.structure_tabs.clear();
    }
    pub(crate) fn remember_view(
        &mut self,
        id: u32,
        target: NativeStructureTarget,
        view: crate::types::TableView,
    ) {
        if view == crate::types::TableView::Columns {
            self.structure_tabs.insert(id, target);
        } else {
            self.forget_tab(id);
        }
    }
}

pub(crate) fn target(
    s: &AppState,
    database: &str,
    schema: &str,
    table: &str,
) -> Option<NativeStructureTarget> {
    if s.active != Section::Workspace
        || s.connect_loading.is_some()
        || s.grid.editing
        || s.grid.dirty_cells() != 0
        || s.commit_loading.is_some()
        || super::super::query_selected(s)
        || !s
            .er_schema
            .as_ref()
            .is_some_and(|(db, sc)| db == database && sc == schema)
        || table.is_empty()
        || table.contains('\0')
    {
        return None;
    }
    let (request, relation) = super::metadata::bulk_target(s, table)?;
    s.desktop
        .native_er_table_target(&request.attachment, database, schema, relation)
}
pub(crate) fn open_primary(s: &mut AppState, owner: &NativeStructureTarget) {
    if !s.database_row_er_foreground()
        || active(s)
        || target(s, &owner.database, &owner.schema, &owner.table).as_ref() != Some(owner)
    {
        return;
    }
    // Table display titles can repeat. Reuse only the exact bound identity
    // and an actual live table tab, never a same-titled unbound workspace tab.
    let existing = s
        .tabs
        .tabs()
        .iter()
        .find(|tab| {
            tab.kind == datazen_ui_api::TabKind::Table
                && s.bound_table_tabs.get(&tab.id) == Some(owner)
        })
        .map(|tab| tab.id);
    if let Some(id) = existing {
        use crate::types::TableView;
        s.table_view = if s.er_open_menu.structure_tabs.get(&id) == Some(owner) {
            TableView::Columns
        } else {
            TableView::Data
        };
        s.select_tab(id);
    } else {
        s.open_bound_table_tab(owner.clone());
    }
}

pub(crate) fn bind_target(owner: NativeStructureTarget, node: El) -> El {
    node.on_secondary_press(move |s: &mut AppState, point, _| {
        if target(s, &owner.database, &owner.schema, &owner.table).as_ref() != Some(&owner) {
            return;
        }
        s.er_open_menu.nonce = s.er_open_menu.nonce.wrapping_add(1);
        s.er_open_menu.menu = Some((owner.clone(), point));
    })
}
pub(crate) fn active(s: &AppState) -> bool {
    s.er_open_menu.menu.as_ref().is_some_and(|(owner, _)| {
        target(s, &owner.database, &owner.schema, &owner.table).as_ref() == Some(owner)
    })
}
fn owns_database_menu(s: &AppState, owner: &NativeStructureTarget, nonce: u64, epoch: u64) -> bool {
    s.database_row_er_foreground()
        && s.er_graph_epoch == epoch
        && s.er_open_menu.nonce == nonce
        && s.er_open_menu
            .menu
            .as_ref()
            .is_some_and(|(shown, _)| shown == owner)
        && target(s, &owner.database, &owner.schema, &owner.table).as_ref() == Some(owner)
}

pub(crate) fn mount(s: &AppState, dark: bool, layer: &mut Vec<El>) {
    if !active(s) {
        return;
    }
    let Some((owner, point)) = &s.er_open_menu.menu else {
        return;
    };
    let owner = owner.clone();
    let nonce = s.er_open_menu.nonce;
    let open_owner = owner.clone();
    let mut menu = context_menu::<AppState>(
        "er-open-table",
        el().size(0.0, 0.0).a11y_hidden(),
        Some(*point),
    )
    .item(Item::new(t("schemaTree.openTable")).on_select(move |s| {
        if !active(s) || s.er_open_menu.nonce != nonce {
            return;
        }
        s.open_bound_table_tab(open_owner.clone());
    }));
    if s.database_row_er_foreground() {
        let epoch = s.er_graph_epoch;
        let copy_owner = owner.clone();
        menu = menu
            .item(Item::new(t("common.copyName")).on_select_tx(move |s, tx| {
                if owns_database_menu(s, &copy_owner, nonce, epoch) {
                    tx.copy(copy_owner.table.clone());
                }
            }))
            .item(Item::new(t("erDiagram.focusTable")).on_select(move |s| {
                if !owns_database_menu(s, &owner, nonce, epoch) {
                    return;
                }
                if let Some((_, relation)) = super::metadata::bulk_target(s, &owner.table) {
                    s.focus_database_er_table(relation.clone());
                }
            }));
    }
    let _ = menu
        .on_close(move |s| {
            if s.er_open_menu.nonce == nonce {
                s.er_open_menu.close();
            }
        })
        .build(kit(dark), layer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        AdapterJob, Catalog, ColumnFilter, ColumnSort, ConnectionProfile, DatabaseNode,
        DesktopAdapter, SchemaNode, TablePage,
    };
    use rune::{Env, Runtime};

    struct ReadOnly;
    datazen_ui_api::default_desktop_ports!(ReadOnly, except SchemaPort);

    impl datazen_ui_api::ports::ConnectionPort for ReadOnly {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }

        fn native_navigator_objects_attachment(
            &self,
        ) -> Option<datazen_ui_api::native_navigator_objects::Attachment> {
            Some(owner())
        }
    }

    impl datazen_ui_api::ports::SchemaPort for ReadOnly {
        fn native_er_table_target(
            &self,
            attachment: &datazen_ui_api::native_navigator_objects::Attachment,
            db: &str,
            display: &str,
            id: &datazen_ui_api::native_er_catalog::Identity,
        ) -> Option<NativeStructureTarget> {
            if *attachment != owner()
                || db != "fixture"
                || display != "shown"
                || id.database != "fixture"
                || id.schema.as_deref() != Some("physical")
                || id.table != " shared.name "
            {
                return None;
            }
            Some(NativeStructureTarget {
                connection: "fixture".into(),
                session: 7,
                database: db.into(),
                schema: display.into(),
                table: id.table.clone(),
            })
        }
    }

    impl datazen_ui_api::ports::TablePort for ReadOnly {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("bare page")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("write")
        }
    }

    impl DesktopAdapter for ReadOnly {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            assert!(matches!(
                job,
                AdapterJob::ReadBoundTable { .. } | AdapterJob::ReadBoundStructure { .. }
            ));
            true
        }
    }
    fn owner() -> datazen_ui_api::native_navigator_objects::Attachment {
        datazen_ui_api::native_navigator_objects::Attachment {
            connection: "fixture".into(),
            generation: 7,
            attachment_token: "test".into(),
            engine: "test".into(),
            quote_char: '"',
            default_database: Some("fixture".into()),
            object_kinds: vec![],
            object_databases: vec![],
            database_counts: false,
            relation_reads: true,
            batch_export: false,
            file_csv_import: false,
            server_status: false,
            process_list: false,
            terminate_process: false,
            privileges: false,
            grant_options: Vec::new(),
            revoke_table_privilege: false,
            drop_privilege_role: false,
            document_reads: false,
            document_writes: false,
        }
    }

    #[test]
    fn mounted_er_secondary_click_opens_the_bound_read_only_tab() {
        let mut s = AppState::default();
        s.desktop = Box::new(ReadOnly);
        s.active = Section::Workspace;
        s.desktop_connection = Some("fixture".into());
        s.navigator_value_search_session_generation = Some(7);
        s.desktop_connections = Some(vec![ConnectionProfile {
            id: "fixture".into(),
            name: "Fixture".into(),
            engine: "test".into(),
            host: None,
        }]);
        s.desktop_catalog = Some(Catalog {
            databases: vec![DatabaseNode {
                name: "fixture".into(),
                schemas: vec![SchemaNode {
                    name: "shown".into(),
                    tables: vec![" shared.name ".into()],
                    views: vec![],
                }],
            }],
        });
        s.er_schema = Some(("fixture".into(), "shown".into()));
        use datazen_ui_api::native_er_catalog::{Column, Identity, Request, Table};
        s.er_metadata = crate::views::er::metadata::State::Ready(
            Request {
                attachment: owner(),
                epoch: s.er_graph_epoch,
                database: "fixture".into(),
                display_schema: "shown".into(),
                tables: vec![" shared.name ".into()],
            },
            [(
                " shared.name ".into(),
                Table {
                    prediction: datazen_ui_api::native_er_catalog::PredictionMetadata::Unsupported,
                    relation: Identity {
                        database: "fixture".into(),
                        schema: Some("physical".into()),
                        table: " shared.name ".into(),
                    },
                    columns: vec![Column {
                        name: "id".into(),
                        sql_type: "INTEGER".into(),
                    }],
                    primary_keys: vec!["id".into()],
                    foreign_keys: vec![],
                },
            )]
            .into_iter()
            .collect(),
            Default::default(),
        );
        let mut rt = Runtime::new(
            s,
            crate::app::view,
            (1440.0, 900.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        rt.settle_all();
        let (x, y) = rt.find("er-title- shared.name ").expect("mounted ER node");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(0.0);
        rt.settle_all();
        let (x, y) = rt
            .find("er-open-table-item0")
            .expect("stock ER context menu");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        rt.settle_all();
        assert_eq!(
            rt.state.selected_bound_table().unwrap().table,
            " shared.name "
        );
        assert_eq!(rt.state.selected_bound_table().unwrap().session, 7);
        assert!(rt.state.er_schema.is_none());
        for key in [
            "view-fks",
            "view-ddl",
            "view-indexes",
            "commit-staged",
            "content-toolbar",
        ] {
            assert!(
                rt.find(key).is_none(),
                "{key} is unsupported for the scoped read-only tab"
            );
        }
        assert!(rt.find("view-data").is_some());
        assert!(rt.find("view-columns").is_some());

        use crate::types::TableView;
        let tab = rt.state.tabs.selected().map(|t| t.id);
        let owner = rt.state.selected_bound_table().unwrap().clone();
        assert_eq!(rt.state.selected_table().as_deref(), Some(" shared.name "));
        assert!(rt.state.table_read_error.is_none());
        let (read, data_target, _) = rt.state.bound_table.as_ref().expect("bound data read");
        assert_eq!(data_target, &owner);
        let read = *read;
        let (structure, structure_target, _) = rt
            .state
            .bound_structure
            .as_ref()
            .expect("bound structure read");
        assert_eq!(structure_target, &owner);
        let structure = *structure;
        rt.state.reload_table_page();
        let (reload, reloaded_target, _) = rt.state.bound_table.as_ref().expect("bound reload");
        assert_ne!(*reload, read);
        assert_eq!(reloaded_target, &owner);

        let mut stale = owner.clone();
        stale.session = 6;
        rt.state
            .set_mounted_table_view(tab, Some(&stale), TableView::Columns);
        rt.state
            .set_mounted_table_view(None, Some(&owner), TableView::Columns);
        rt.state
            .set_mounted_table_view(tab, None, TableView::Columns);
        rt.state.set_table_view(TableView::ForeignKeys);
        assert_eq!(
            rt.state.table_view,
            TableView::Data,
            "obsolete or unsupported views do not change owner"
        );
        assert_eq!(rt.state.bound_structure.as_ref().unwrap().0, structure);
        rt.state
            .set_mounted_table_view(tab, Some(&owner), TableView::Columns);
        assert_eq!(rt.state.table_view, TableView::Columns);
        let (refresh, refreshed_target, _) = rt.state.bound_structure.as_ref().unwrap();
        assert_ne!(*refresh, structure);
        assert_eq!(refreshed_target, &owner);
    }
}
