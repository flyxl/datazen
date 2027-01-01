use super::*;
use datazen_ui_api::{
    AdapterDelivery, Catalog, DatabaseNode, MemoryWorkspace, SchemaNode, TableStructure,
};

#[test]
fn native_structure_queue_failure_does_not_turn_demo_metadata_into_live_data() {
    let mut state = AppState::default();
    state.workspace = MemoryWorkspace::new();
    state.begin_structure_read("customers");
    let demo = &state.structures["customers"];
    assert!(demo.error.is_none());
    assert!(demo
        .data
        .as_ref()
        .unwrap()
        .columns
        .iter()
        .any(|column| column.name == "city"));
    let old_generation = demo.generation;
    state.active = Section::Workspace;
    state.desktop_connection = Some("independent-live-profile".into());
    state.desktop_catalog = Some(Catalog {
        databases: vec![DatabaseNode {
            name: "main".into(),
            schemas: vec![SchemaNode {
                name: "main".into(),
                tables: vec!["customers".into()],
                views: Vec::new(),
            }],
        }],
    });

    // The default adapter declines the job, as a stopped Native worker does.
    state.begin_structure_read("customers");
    let waiting = &state.structures["customers"];
    assert!(waiting.generation > old_generation);
    assert!(!waiting.loading);
    assert!(waiting.data.is_none());
    let failure = crate::i18n::t("common.loadTableStructureFailed");
    assert_eq!(
        crate::views::structure::structure_notice(&state, "customers").as_deref(),
        Some(failure),
    );

    state.deliver_host_job(AdapterDelivery::StructureRead {
        generation: old_generation,
        table: "customers".into(),
        structure: Ok(TableStructure {
            ddl: "stale unrelated completion".into(),
            ..Default::default()
        }),
    });
    assert!(state.structures["customers"].data.is_none());
    assert_eq!(
        crate::views::structure::structure_notice(&state, "customers").as_deref(),
        Some(failure),
    );
}
