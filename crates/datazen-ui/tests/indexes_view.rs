//! Exercise the visible Indexes route through the application's actual
//! AppState, StructureRead and per-owner review/submit ports. The former
//! isolated list shell was not mounted by the product. These assertions keep
//! its original obligations while checking the connected list's actual
//! metadata, ownership, modal and controls. Real driver SQL and writes are
//! tested separately in the SQLite/PostgreSQL Native journeys.

use datazen_sql::schema::{
    PlanStatement, StatementRisk, StructureCapabilities, StructureChangePlan,
};
use datazen_ui::i18n::t;
use datazen_ui::test_support::{
    AdapterJob, NativeIndexChange, NativeIndexReview, NativeReviewedIndexPlan, TableStructure,
    TableView,
};

#[path = "indexes_view/connected_fixture.rs"]
mod connected_fixture;
use connected_fixture::{index, structure, target, Mounted, DESIGN, MIN, TABLE};

const LOADING: &str = "idx-loading";
const ERROR: &str = "idx-error";
const CREATE: &str = "idx-create-dialog";
const DELETE: &str = "idx-delete-dialog";

fn capabilities() -> StructureCapabilities {
    StructureCapabilities {
        create_index: true,
        drop_index: true,
        index_type: true,
        index_methods: vec!["btree".into(), "hash".into(), "gin".into(), "gist".into()],
        ..Default::default()
    }
}

fn answer_capabilities(mounted: &mut Mounted) {
    mounted.poll();
    let request = mounted.review();
    assert_eq!(request.target, target());
    assert!(
        request.change.is_none(),
        "opening a create dialog reads capability authority only"
    );
    request
        .answer
        .send(Ok(NativeIndexReview {
            capabilities: capabilities(),
            reviewed: None,
        }))
        .unwrap();
    mounted.poll();
}

fn review_for(change: NativeIndexChange, revision: u64, sql: &str) -> NativeReviewedIndexPlan {
    NativeReviewedIndexPlan {
        target: target(),
        revision,
        change,
        proof: format!("synthetic-worker-receipt-{revision}"),
        plan: StructureChangePlan {
            statements: vec![PlanStatement {
                sql: sql.into(),
                summary: "Driver-provided create index".into(),
                risk: StatementRisk::Additive,
            }],
            warnings: vec!["driver advisory".into()],
        },
    }
}

#[test]
fn mounted_indexes_distinguish_loading_failure_and_loaded_empty() {
    let mut mounted = Mounted::new(MIN, false);
    assert!(mounted.has(LOADING));
    assert!(!mounted.has("indexes-list"));
    let old = mounted.generation();
    mounted.deliver(Err("test metadata failure".into()));
    assert!(mounted.has(ERROR));
    mounted.expect_text("idx-error-text", "test metadata failure");
    assert!(!mounted.has("indexes-list"));
    mounted.press("idx-retry");
    assert!(mounted.has(LOADING));
    assert_ne!(mounted.generation(), old);
    mounted.deliver_generation(old, Ok(structure()));
    assert!(
        mounted.has(LOADING),
        "a superseded structure must not become visible"
    );
    mounted.deliver(Ok(TableStructure::default()));
    assert!(mounted.has("indexes-list"));
    assert!(mounted.has("indexes-empty"));
    assert!(!mounted.has(LOADING));
    assert!(!mounted.has(ERROR));
    assert!(!mounted.has("index-row-0"));
}

#[test]
fn the_six_headers_and_count_are_the_exact_react_copy() {
    let mounted = Mounted::loaded(DESIGN, true, structure());
    for (field, label) in [
        ("name", t("indexes.colName")),
        ("columns", t("indexes.colColumns")),
        ("type", t("indexes.colType")),
        ("unique", t("indexes.colUnique")),
        ("primary", t("indexes.colPrimary")),
        ("actions", t("indexes.colActions")),
    ] {
        mounted.expect_text(&format!("connected-index-header-{field}"), label);
    }
    mounted.expect_text("connected-index-summary", TABLE);
    let count = t("common.indexCount").replace("{count}", "4");
    mounted.expect_text("connected-index-summary", &count);
    mounted.expect_text("idx-new-index", t("common.newIndex"));
    for key in [
        "indexes-list",
        "connected-index-summary",
        "indexes-header",
        "connected-indexes-scroll",
        "index-row-0",
    ] {
        assert!(mounted.has(key), "{key} is composed by the product");
    }
}

#[test]
fn rows_carry_ordered_columns_flags_and_unknown_type_without_invention() {
    // The old isolated renderer invented btree when the driver supplied no
    // index type. The actual list must display unknown rather than create
    // metadata, while retaining ordered columns and every real flag.
    let mounted = Mounted::loaded(MIN, false, structure());
    mounted.expect_text("connected-index-name-1", "idx_users_email");
    mounted.expect_text("connected-index-columns-1", "email");
    mounted.expect_text("connected-index-columns-3", "name, email");
    mounted.expect_text("connected-index-unique-1", "YES");
    mounted.expect_text("connected-index-unique-2", "NO");
    mounted.expect_text("connected-index-primary-0", "YES");
    mounted.expect_text("connected-index-primary-1", "NO");
    mounted.expect_text("connected-index-primary-3", "—");
    mounted.expect_text("connected-index-type-0", "btree");
    mounted.expect_text("connected-index-type-1", "—");
    mounted.expect_text("connected-index-type-2", "hash");
    mounted.expect_text("connected-index-type-3", "—");
}

#[test]
fn delete_is_hidden_for_primary_indexes_and_emits_a_request() {
    let mut mounted = Mounted::loaded(DESIGN, true, structure());
    assert!(mounted.has("idx-delete-index-idx_users_email"));
    assert!(!mounted.has("idx-delete-index-users_pkey"));
    assert!(!mounted.has("idx-delete-index-idx_unknown"));
    mounted.press("idx-delete-index-idx_users_email");
    assert!(mounted.has(DELETE));
    mounted.expect_text("idx-delete-title", t("indexes.confirmDeleteTitle"));
    let message = t("indexes.confirmDeleteMsg").replace("{name}", "idx_users_email");
    mounted.expect_text("idx-delete-msg", &message);
    mounted.no_submit();
    mounted.press("idx-delete-cancel");
    assert!(!mounted.has(DELETE));
    mounted.no_submit();
}

#[test]
fn the_delete_confirm_emits_only_the_typed_drop_intent() {
    let mut mounted = Mounted::loaded(MIN, false, structure());
    let original = mounted.generation();
    mounted.press("idx-delete-index-idx_users_email");
    mounted.no_submit();
    mounted.press("idx-delete-confirm");
    let submission = mounted.submitted();
    assert_eq!(submission.target, target());
    assert_eq!(
        submission.change,
        NativeIndexChange::Drop {
            name: "idx_users_email".into()
        }
    );
    assert!(
        submission.reviewed.is_none(),
        "the real host reviews the explicit drop"
    );
    submission.answer.send(Ok(())).unwrap();
    mounted.poll();
    assert!(!mounted.has(DELETE));
    assert_ne!(
        mounted.generation(),
        original,
        "a successful receipt reloads the exact table"
    );
    let mut refreshed = structure();
    refreshed.indexes.retain(|i| i.name != "idx_users_email");
    mounted.deliver(Ok(refreshed));
    assert!(!mounted.has("idx-delete-index-idx_users_email"));
}

#[test]
fn safe_mode_never_emits_a_drop_command() {
    let mut mounted = Mounted::loaded(MIN, true, structure());
    mounted.press("idx-delete-index-idx_users_email");
    assert!(mounted.has(DELETE));
    mounted.set_safe(true);
    assert!(
        mounted.has(DELETE),
        "a previously opened confirm still presents the owner's safe-mode state"
    );
    assert!(
        mounted.element("idx-delete-confirm").disabled
            || !mounted.element("idx-delete-confirm").focusable
    );
    mounted.press("idx-delete-confirm");
    mounted.no_submit();
    mounted.press("idx-delete-cancel");
    assert!(!mounted.has(DELETE));
    assert!(!mounted.has("idx-delete-index-idx_users_email"));
}

#[test]
fn create_dialog_requires_exact_driver_review_and_emits_typed_intent() {
    let mut mounted = Mounted::loaded(DESIGN, true, structure());
    mounted.press("idx-new-index");
    assert!(mounted.has(CREATE));
    mounted.expect_text("idx-create-title", t("common.newIndex"));
    answer_capabilities(&mut mounted);
    mounted.press("idx-col-toggle-email");
    mounted.expect_text("idx-col-order-email", "#1");
    mounted.press("idx-unique-toggle");
    mounted.press("idx-method-trigger");
    mounted.press("option2");
    assert!(
        !mounted.has("idx-sql-text"),
        "there is no locally fabricated preview"
    );
    mounted.no_submit();

    let expected = NativeIndexChange::Create {
        name: "idx_users_email".into(),
        columns: vec!["email".into()],
        unique: true,
        method: "gin".into(),
    };
    let sql = r#"CREATE UNIQUE INDEX "idx_users_email" ON "public"."users" USING gin ("email")"#;
    mounted.poll();
    let first = mounted.review();
    assert_eq!(first.target, target());
    assert_eq!(first.change.as_ref(), Some(&expected));
    let first_review = review_for(expected.clone(), 2, sql);
    first
        .answer
        .send(Ok(NativeIndexReview {
            capabilities: capabilities(),
            reviewed: Some(first_review),
        }))
        .unwrap();
    mounted.poll();
    mounted.expect_text("idx-sql-text", sql);
    mounted.expect_text("idx-sql-warning-0", "driver advisory");

    // Editing must retire the now-stale proof; a late answer for the previous
    // unique flag is not usable even if the user returns to the original draft.
    mounted.press("idx-unique-toggle");
    assert!(!mounted.has("idx-sql-text"));
    mounted.press("idx-create-submit");
    mounted.no_submit();
    mounted.poll();
    let stale = mounted.review();
    let mut stale_change = expected.clone();
    if let NativeIndexChange::Create { unique, .. } = &mut stale_change {
        *unique = false;
    }
    assert_eq!(stale.change.as_ref(), Some(&stale_change));
    mounted.press("idx-unique-toggle");
    assert!(
        !mounted.has("idx-sql-text"),
        "reverting requires a new actual worker reply"
    );
    stale
        .answer
        .send(Ok(NativeIndexReview {
            capabilities: capabilities(),
            reviewed: Some(review_for(stale_change, 3, "stale worker SQL")),
        }))
        .unwrap();
    mounted.poll();
    assert!(
        !mounted.has("idx-sql-text"),
        "late stale receipt cannot display or submit"
    );
    mounted.no_submit();
    let current = mounted.review();
    assert_eq!(current.target, target());
    assert_eq!(current.change.as_ref(), Some(&expected));
    let proof = review_for(expected.clone(), 4, sql);
    current
        .answer
        .send(Ok(NativeIndexReview {
            capabilities: capabilities(),
            reviewed: Some(proof.clone()),
        }))
        .unwrap();
    mounted.poll();
    mounted.expect_text("idx-sql-text", sql);
    mounted.press("idx-create-submit");
    let submitted = mounted.submitted();
    assert_eq!(submitted.target, target());
    assert_eq!(submitted.change, expected);
    assert_eq!(submitted.reviewed, Some(proof));
}

#[test]
fn empty_loading_and_error_branches_pin_their_keys() {
    let mut mounted = Mounted::new(MIN, true);
    assert!(mounted.has(LOADING));
    mounted.expect_text("idx-loading-text", t("indexes.loading"));
    mounted.deliver(Err("disk gone".into()));
    assert!(mounted.has(ERROR));
    mounted.expect_text("idx-error-text", "disk gone");
    let old = mounted.generation();
    mounted.press("idx-retry");
    assert_ne!(mounted.generation(), old);
    assert!(mounted.has(LOADING));
    let mut empty = structure();
    empty.indexes.clear();
    mounted.deliver(Ok(empty));
    mounted.expect_text("indexes-empty", t("indexes.noIndexes"));
    assert!(mounted.has("idx-edit-in-structure-empty"));
    assert!(mounted.has("idx-create-first"));
    mounted.press("idx-create-first");
    assert!(mounted.has(CREATE));
    mounted.no_submit();
}

#[test]
fn the_edit_structure_port_navigates_with_the_table_name() {
    for (metadata, key) in [
        (structure(), "idx-edit-in-structure"),
        (TableStructure::default(), "idx-edit-in-structure-empty"),
    ] {
        let mut mounted = Mounted::loaded(DESIGN, true, metadata);
        let before = mounted.rt.state.tabs.selected_table().unwrap().id;
        let generation = mounted.generation();
        mounted.press(key);
        assert_eq!(mounted.rt.state.table_view, TableView::Columns);
        let selected = mounted.rt.state.tabs.selected_table().unwrap();
        assert_eq!(selected.id, before);
        assert_eq!(selected.title, TABLE);
        assert!(mounted.calls.jobs.borrow().iter().any(|job| matches!(
            job, AdapterJob::ReadStructure { generation: actual, table } if *actual != generation && table == TABLE
        )));
        mounted.no_submit();
    }
}

#[test]
fn geometry_stays_inside_both_windows_in_both_themes() {
    for (width, height) in [MIN, DESIGN] {
        for dark in [true, false] {
            let mut metadata = structure();
            metadata.indexes.extend(
                (0..8).map(|i| index(&format!("idx_extra_{i}"), &["id"], false, Some(false), None)),
            );
            let mut mounted = Mounted::loaded((width, height), dark, metadata);
            assert!(mounted.has("connected-indexes-scroll"));
            for phase in ["indexes-list", CREATE, DELETE] {
                match phase {
                    CREATE => mounted.press("idx-new-index"),
                    DELETE => {
                        mounted.press("idx-create-cancel");
                        mounted.press("idx-delete-index-idx_users_email");
                    }
                    _ => {}
                }
                let [x, y, w, h] = mounted.element(phase).rect;
                assert!(
                    x >= -0.5 && y >= -0.5 && x + w <= width + 0.5 && y + h <= height + 0.5,
                    "actual {phase} crosses viewport: {x},{y} {w}x{h}"
                );
                // The connected list has a true scroll viewport, so only
                // painted rects of off-screen rows are relevant. The actual
                // list/modal root and header/control geometry is not cropped.
                let mut visible = 0;
                for e in mounted
                    .rt
                    .elements()
                    .into_iter()
                    .filter(|e| !e.exiting && e.path.split('/').any(|part| part == phase))
                {
                    let [x, y, w, h] = e.visible;
                    if w <= 0.0 || h <= 0.0 {
                        continue;
                    }
                    visible += 1;
                    assert!(
                        x >= -0.5 && y >= -0.5 && x + w <= width + 0.5 && y + h <= height + 0.5,
                        "{width}x{height} dark={dark} {phase}: {:?} {:?} crosses viewport",
                        e.key,
                        e.visible
                    );
                }
                assert!(
                    visible > 8,
                    "the scoped list/modal visibly mounted, not a vacuous geometry check"
                );
                mounted.no_submit();
            }
        }
    }
}

#[test]
fn no_host_port_keeps_the_view_read_only() {
    let mut mounted = Mounted::new(MIN, true);
    mounted.set_supported(false);
    mounted.deliver(Ok(structure()));
    assert!(mounted.has("indexes-list"), "metadata remains available");
    mounted.expect_text("connected-index-name-1", "idx_users_email");
    // The connected route refuses to offer a fake inert edit capability.
    for key in [
        "idx-new-index",
        "idx-edit-in-structure",
        "idx-delete-index-idx_users_email",
        CREATE,
        DELETE,
    ] {
        assert!(!mounted.has(key), "unsupported owner cannot offer {key}");
    }
    assert!(mounted.calls.reviews.borrow().is_empty());
    mounted.no_submit();
}

// Actual connected fixes are independent of removal of the old test renderer.
#[test]
fn connected_live_actions_header_keeps_the_existing_action_owner() {
    let mut mounted = Mounted::loaded(MIN, false, structure());
    mounted.expect_text("connected-index-header-actions", t("indexes.colActions"));
    assert!(mounted.has("idx-delete-index-idx_users_email"));
    assert!(!mounted.has("idx-delete-index-users_pkey"));
    assert!(!mounted.has("idx-delete-index-idx_unknown"));
    mounted.set_safe(true);
    assert!(!mounted.has("connected-index-header-actions"));
    assert!(!mounted.has("idx-delete-index-idx_users_email"));
    mounted.expect_text("connected-index-name-1", "idx_users_email");
    mounted.no_submit();
}

#[test]
fn connected_empty_worker_error_preserves_the_translated_failure_and_retry() {
    let mut mounted = Mounted::new(MIN, false);
    assert!(mounted.has(LOADING));
    let old = mounted.generation();
    mounted.deliver(Err(String::new()));
    mounted.expect_text("idx-error-text", t("indexes.loadFailed"));
    mounted.press("idx-retry");
    assert!(mounted.has(LOADING));
    assert_ne!(mounted.generation(), old);
    mounted.deliver_generation(old, Err("stale error".into()));
    assert!(mounted.has(LOADING));
    mounted.deliver(Ok(TableStructure::default()));
    mounted.expect_text("indexes-empty", t("indexes.noIndexes"));
    assert!(mounted.has("idx-create-first"));
    assert!(!mounted.has(ERROR));
    mounted.no_submit();
}

#[test]
fn connected_owner_controls_use_visible_ink_in_both_themes() {
    let mut light_ink = None;
    for dark in [false, true] {
        let mounted = Mounted::loaded(MIN, dark, structure());
        let text_color = |mounted: &Mounted, key: &str, text: &str| {
            mounted
                .rt
                .elements()
                .into_iter()
                .find(|element| {
                    !element.exiting
                        && element.path.split('/').any(|part| part == key)
                        && element.text.as_deref() == Some(text)
                })
                .and_then(|element| element.text_color)
                .unwrap_or_else(|| panic!("missing the actual label of {key}"))
        };
        let ink = text_color(&mounted, "connected-index-name-0", "users_pkey");
        if dark {
            assert_ne!(Some(ink), light_ink, "both themes must actually be mounted");
        } else {
            light_ink = Some(ink);
        }
        for (key, label) in [
            ("idx-edit-in-structure", t("indexes.editInStructure")),
            ("idx-new-index", t("common.newIndex")),
            ("idx-delete-index-idx_users_email", t("common.delete")),
        ] {
            let actual = text_color(&mounted, key, label);
            assert_eq!(actual, ink, "{key} must follow the owning table's text role");
            assert!(actual.contrast(mounted.element("indexes-list").fill) >= 4.5);
        }
        let empty = Mounted::loaded(MIN, dark, TableStructure::default());
        for (key, label) in [
            ("idx-edit-in-structure-empty", t("indexes.editInStructure")),
            ("idx-create-first", t("indexes.createFirst")),
        ] {
            let actual = text_color(&empty, key, label);
            assert_eq!(actual, ink);
            assert!(actual.contrast(empty.element("indexes-list").fill) >= 4.5);
        }
    }
}
