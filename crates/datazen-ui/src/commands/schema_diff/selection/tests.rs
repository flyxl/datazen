use super::*;

fn object(kind: SchemaDiffObjectKindVm, name: &str, schema: Option<&str>) -> DatabaseObject {
    DatabaseObject {
        kind: kind.wire_str().to_owned(),
        schema: schema.map(str::to_owned),
        name: name.to_owned(),
        signature: None,
        target_schema: None,
        target_name: None,
    }
}

fn identity(
    kind: SchemaDiffObjectKindVm,
    name: &str,
    schema: Option<&str>,
) -> SchemaDiffObjectIdentityVm {
    SchemaDiffObjectIdentityVm {
        kind,
        schema: schema.map(str::to_owned),
        name: name.to_owned(),
        signature: None,
        target_schema: None,
        target_name: None,
    }
}

#[test]
fn the_kind_walk_is_the_react_order() {
    assert_eq!(
        OBJECT_KINDS.map(|kind| kind.wire_str()),
        [
            "view",
            "type",
            "sequence",
            "function",
            "procedure",
            "trigger"
        ]
    );
}

#[test]
fn normalize_takes_the_kind_from_the_walk_and_survives_the_optionals() {
    let mut trigger_row = object(SchemaDiffObjectKindVm::Trigger, "trg", Some("dbo"));
    trigger_row.target_schema = Some("dbo".to_owned());
    trigger_row.target_name = Some("orders".to_owned());
    let normalized = normalize_object(&trigger_row, SchemaDiffObjectKindVm::Trigger);
    assert_eq!(normalized.kind, SchemaDiffObjectKindVm::Trigger);
    assert_eq!(normalized.schema.as_deref(), Some("dbo"));
    assert_eq!(normalized.target_name.as_deref(), Some("orders"));
    // The row's own `kind` string is not consulted.
    let odd_row = object(SchemaDiffObjectKindVm::View, "v", None);
    let normalized = normalize_object(&odd_row, SchemaDiffObjectKindVm::Sequence);
    assert_eq!(normalized.kind, SchemaDiffObjectKindVm::Sequence);
    // Absent optionals are null.
    assert_eq!(normalized.signature, None);
    assert_eq!(normalized.target_schema, None);
}

#[test]
fn the_fold_collects_rows_and_captures_per_kind_errors() {
    let answers = vec![
        (
            SchemaDiffObjectKindVm::View,
            Ok(vec![object(SchemaDiffObjectKindVm::View, "v1", None)]),
        ),
        (
            SchemaDiffObjectKindVm::Type,
            Err("no permission".to_owned()),
        ),
        (
            SchemaDiffObjectKindVm::Function,
            Ok(vec![object(
                SchemaDiffObjectKindVm::Function,
                "f1",
                Some("public"),
            )]),
        ),
    ];
    let (objects, errors) = list_objects_fold(&answers);
    assert_eq!(objects.len(), 2);
    assert_eq!(objects[0].name, "v1");
    assert_eq!(objects[1].name, "f1");
    // A failed kind is one error entry; its rows are simply absent.
    assert_eq!(
        errors,
        vec![(SchemaDiffObjectKindVm::Type, "no permission".to_owned())]
    );
}

#[test]
fn a_load_completes_the_lifecycle_and_resets_the_selection() {
    let mut hook = ObjectSelectionState::default();
    assert_eq!(hook.catalog_load_state(), CatalogLoadState::NeverStarted);
    hook.toggle(
        ObjectSide::Source,
        &identity(SchemaDiffObjectKindVm::View, "stale", None),
    );
    let request = hook.begin_load();
    assert_eq!(hook.catalog_load_state(), CatalogLoadState::Loading);
    let source = (
        vec![identity(SchemaDiffObjectKindVm::View, "v1", None)],
        vec![(SchemaDiffObjectKindVm::Type, "boom".to_owned())],
    );
    let target = (
        vec![identity(SchemaDiffObjectKindVm::Sequence, "s1", None)],
        Vec::new(),
    );
    let catalog = hook
        .on_load_answer(request, source, target)
        .expect("publishes");
    assert_eq!(catalog.source_objects.len(), 1);
    assert_eq!(hook.catalog_load_state(), CatalogLoadState::Completed);
    assert_eq!(hook.source_objects().len(), 1);
    assert_eq!(hook.errors().source.len(), 1);
    // Opt-in: the pre-load selection did not survive.
    assert!(hook.selected_source_keys().is_empty());
}

#[test]
fn a_superseded_answer_is_dropped_whole() {
    let mut hook = ObjectSelectionState::default();
    let first = hook.begin_load();
    let second = hook.begin_load();
    let payload = (
        vec![identity(SchemaDiffObjectKindVm::View, "v", None)],
        Vec::new(),
    );
    assert!(hook
        .on_load_answer(first, payload.clone(), payload.clone())
        .is_none());
    assert_eq!(hook.catalog_load_state(), CatalogLoadState::Loading);
    assert!(
        hook.source_objects().is_empty(),
        "the stale answer published nothing"
    );
    assert!(hook
        .on_load_answer(second, payload.clone(), payload)
        .is_some());
    assert_eq!(hook.catalog_load_state(), CatalogLoadState::Completed);
}

#[test]
fn clear_invalidates_a_started_lifecycle_and_empties_everything() {
    let mut hook = ObjectSelectionState::default();
    // A never-started lifecycle stays never-started.
    hook.clear();
    assert_eq!(hook.catalog_load_state(), CatalogLoadState::NeverStarted);
    // After a load: invalidated, everything emptied.
    let request = hook.begin_load();
    let payload = (
        vec![identity(SchemaDiffObjectKindVm::View, "v", None)],
        Vec::new(),
    );
    hook.on_load_answer(request, payload.clone(), payload)
        .expect("publishes");
    hook.select_all(ObjectSide::Source, true);
    hook.clear();
    assert_eq!(hook.catalog_load_state(), CatalogLoadState::Invalidated);
    assert!(hook.source_objects().is_empty());
    assert!(hook.selected_source_keys().is_empty());
    assert!(hook.errors().source.is_empty());
    // And the in-flight load can no longer publish (its id is
    // superseded by the clear's bump).
    let replay = (
        vec![identity(SchemaDiffObjectKindVm::View, "v", None)],
        Vec::new(),
    );
    assert!(hook
        .on_load_answer(request, replay, (Vec::new(), Vec::new()))
        .is_none());
    let _ = payload;
}

#[test]
fn restore_selection_intersects_dedupes_and_counts_the_missing() {
    let mut hook = ObjectSelectionState::default();
    let catalog = SchemaDiffObjectCatalog {
        source_objects: vec![
            identity(SchemaDiffObjectKindVm::View, "v1", None),
            identity(SchemaDiffObjectKindVm::View, "v2", None),
        ],
        target_objects: vec![identity(SchemaDiffObjectKindVm::Sequence, "s1", None)],
    };
    // The catalog is what a fresh load published (the React
    // selectedSourceObjects derive over the LOADED objects, so
    // the hook must hold them before the restore).
    let request = hook.begin_load();
    hook.on_load_answer(
        request,
        (catalog.source_objects.clone(), Vec::new()),
        (catalog.target_objects.clone(), Vec::new()),
    )
    .expect("publishes");
    // Desired: one present twice (dedup), one absent, plus a
    // target miss.
    let desired_source = vec![
        identity(SchemaDiffObjectKindVm::View, "v1", None),
        identity(SchemaDiffObjectKindVm::View, "v1", None),
        identity(SchemaDiffObjectKindVm::View, "gone", None),
    ];
    let desired_target = vec![
        identity(SchemaDiffObjectKindVm::Sequence, "s1", None),
        identity(SchemaDiffObjectKindVm::Sequence, "missing", None),
    ];
    let restore = hook.restore_selection(&catalog, &desired_source, &desired_target);
    // React's arithmetic: desired.length - selected.length — a
    // duplicated desired entry counts toward missing (3 - 1 = 2).
    assert_eq!(restore.missing_source, 2);
    assert_eq!(restore.missing_target, 1);
    assert_eq!(hook.selected_source_keys().len(), 1);
    assert_eq!(hook.selected_source_objects().len(), 1);
    assert_eq!(hook.selected_source_objects()[0].name, "v1");
    assert_eq!(hook.selected_target_keys().len(), 1);
}

#[test]
fn toggle_flips_membership_in_insertion_order() {
    let mut hook = ObjectSelectionState::default();
    let v1 = identity(SchemaDiffObjectKindVm::View, "v1", None);
    let v2 = identity(SchemaDiffObjectKindVm::View, "v2", None);
    hook.toggle(ObjectSide::Source, &v1);
    hook.toggle(ObjectSide::Source, &v2);
    assert_eq!(hook.selected_source_keys().len(), 2);
    hook.toggle(ObjectSide::Source, &v1);
    assert_eq!(hook.selected_source_keys().len(), 1);
    // The sides are independent.
    assert!(hook.selected_target_keys().is_empty());
}

#[test]
fn select_all_takes_the_whole_side_or_nothing() {
    let mut hook = ObjectSelectionState::default();
    let request = hook.begin_load();
    let payload = (
        vec![
            identity(SchemaDiffObjectKindVm::View, "v1", None),
            identity(SchemaDiffObjectKindVm::View, "v2", None),
        ],
        Vec::new(),
    );
    hook.on_load_answer(request, payload.clone(), payload)
        .expect("publishes");
    hook.select_all(ObjectSide::Source, true);
    assert_eq!(hook.selected_source_keys().len(), 2);
    assert_eq!(hook.selected_source_objects().len(), 2);
    hook.select_all(ObjectSide::Source, false);
    assert!(hook.selected_source_keys().is_empty());
    assert!(hook.selected_source_objects().is_empty());
}
