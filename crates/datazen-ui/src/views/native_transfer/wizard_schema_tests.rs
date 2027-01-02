use super::*;
use datazen_ui_api::{
    native_schema_deploy::{DeployResult, DeployStatus, ReviewedPlan, Risk, Statement},
    native_transfer::{NativeSchemaDiff, NativeSqlScope},
    AdapterDelivery,
};
use std::{cell::RefCell, rc::Rc};

type Requests = Rc<RefCell<Vec<AdapterJob>>>;

fn schema(step: MigrationStep) -> (AppState, Requests) {
    let mut s = state(SchemaDiff, step);
    let requests = Requests::default();
    s.desktop = Box::new(WindowAdapter {
        recovery_jobs: Some(requests.clone()),
        schema_deploy: true,
        ..WindowAdapter::default()
    });
    s.connection.desktop_connections = Some(vec![
        ConnectionProfile {
            id: "source".into(),
            name: "Source database".into(),
            engine: "sqlite".into(),
            host: None,
        },
        ConnectionProfile {
            id: "target".into(),
            name: "Target database".into(),
            engine: "sqlite".into(),
            host: None,
        },
    ]);
    for (endpoint, id) in [
        (&mut s.tools.native_transfer.source, "source"),
        (&mut s.tools.native_transfer.target, "target"),
    ] {
        let mut value = catalog(id);
        value.sql_scope = Some(NativeSqlScope {
            engine: "sqlite".into(),
            database: "main".into(),
            schema: None,
        });
        endpoint.install_import_catalog(Some(value));
    }
    (s, requests)
}

fn review() -> ReviewedPlan {
    ReviewedPlan {
        token: "reviewed-capability".into(),
        statements: vec![Statement {
            sql: "ALTER TABLE t1 ADD COLUMN note TEXT".into(),
            summary: "Add note".into(),
            risk: Risk::Additive,
            rollback_sql: Some("ALTER TABLE t1 DROP COLUMN note".into()),
            requires_transaction: false,
        }],
        warnings: Vec::new(),
        requirements: Vec::new(),
        rollback_complete: true,
        transactional: true,
    }
}

fn prepared_epoch(requests: &Requests) -> u32 {
    let requests = requests.borrow();
    match requests
        .last()
        .expect("prepare must issue a real adapter job")
    {
        AdapterJob::PrepareNativeUnifiedSchemaPlan { epoch, request } => {
            assert_eq!(request.endpoints.source.identity, "source");
            assert_eq!(request.endpoints.target.identity, "target");
            assert_eq!(
                request.table_pairs,
                [
                    ("t1".to_owned(), "t1".to_owned()),
                    ("t2".to_owned(), "t2".to_owned())
                ]
            );
            *epoch
        }
        other => panic!("unexpected prepare job {other:?}"),
    }
}

fn repaint(rt: &mut Runtime<AppState>) {
    rt.invalidate();
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
}

fn deliver(rt: &mut Runtime<AppState>, epoch: u32, plan: ReviewedPlan) {
    rt.state
        .deliver_host_job(AdapterDelivery::NativeSchemaPlanPrepared {
            epoch,
            result: Ok(plan),
        });
    repaint(rt);
}

fn prepared(plan: ReviewedPlan, allow_destructive: bool) -> (AppState, Requests) {
    let (mut s, requests) = schema(Plan);
    s.tools.native_transfer.profiles.schema_options.allow_destructive = allow_destructive;
    s.prepare_schema_plan();
    let epoch = prepared_epoch(&requests);
    s.schema_plan_prepared(epoch, Ok(plan));
    requests.borrow_mut().clear();
    s.tools.native_transfer.step = Deploy;
    (s, requests)
}

#[test]
fn schema_plan_mounted_preserves_empty_loading_review_copy_and_regenerate() {
    let (s, requests) = schema(Plan);
    let mut rt = mount(s, DESIGN, false);
    assert!(node(&rt, "schema-diff-right-panel-empty").rect[3] >= 96.0);
    assert!(!has(&rt, "schema-diff-tabs"));
    assert!(!node(&rt, "schema-diff-next").focusable);
    assert!(!has(&rt, "schema-diff-copy-sql"));
    click(&mut rt, "schema-diff-generate-plan");
    let epoch = prepared_epoch(&requests);
    node(&rt, "schema-diff-plan-generating");
    assert_eq!(requests.borrow().len(), 1);
    let mut plan = review();
    plan.warnings.push("Existing column retained".into());
    deliver(&mut rt, epoch, plan.clone());
    assert!(!has(&rt, "schema-diff-plan-generating"));
    node(&rt, "schema-diff-plan-actions");
    node(&rt, "schema-diff-right-panel-body");
    node(&rt, "schema-diff-plan-panel");
    assert!(!has(&rt, "schema-diff-deploy-panel"));
    assert!(has_text(&rt, "Existing column retained"));
    assert!(has_text(&rt, "ALTER TABLE t1 ADD COLUMN note TEXT"));
    assert!(has_text(&rt, t("schemaDiff.rollback.available")));
    assert!(node(&rt, "schema-diff-next").focusable);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    click(&mut rt, "schema-diff-copy-sql");
    assert_eq!(
        clipboard.text().as_deref().map(String::as_str),
        Some("ALTER TABLE t1 ADD COLUMN note TEXT")
    );
    assert_eq!(
        requests.borrow().len(),
        1,
        "copy is not a database operation"
    );
    click(&mut rt, "schema-diff-allow-destructive");
    assert!(
        rt.state
            .tools.native_transfer
            .profiles
            .schema_options
            .allow_destructive
    );
    let old_indexes = rt
        .state
        .tools.native_transfer
        .profiles
        .schema_options
        .include_indexes;
    click(&mut rt, "schema-diff-include-indexes");
    assert_ne!(
        rt.state
            .tools.native_transfer
            .profiles
            .schema_options
            .include_indexes,
        old_indexes
    );
    click(&mut rt, "schema-diff-regenerate-plan");
    let new_epoch = prepared_epoch(&requests);
    assert_ne!(new_epoch, epoch);
    match requests.borrow().last().expect("new review request") {
        AdapterJob::PrepareNativeUnifiedSchemaPlan { request, .. } => {
            assert!(request.allow_destructive);
            assert_ne!(request.include_indexes, old_indexes);
        }
        other => panic!("unexpected job {other:?}"),
    }
    deliver(&mut rt, epoch, plan.clone());
    assert!(
        rt.state.tools.native_transfer.schema_deployment.review.is_none(),
        "stale plan cannot replace current review"
    );
    deliver(&mut rt, new_epoch, plan);
    assert!(rt.state.tools.native_transfer.schema_deployment.review.is_some());
    assert_eq!(requests.borrow().len(), 2);
}

#[test]
fn schema_compare_mounted_selects_exact_table_and_copies_actual_summary_without_jobs() {
    let (mut s, requests) = schema(Compare);
    s.tools.native_transfer.schema_tables.active = Some("t1".into());
    for (name, missing) in [("t1", vec!["note".into()]), ("t2", Vec::new())] {
        s.tools.native_transfer.schema_tables.results.insert(
            name.into(),
            NativeSchemaDiff {
                missing_on_target: missing,
                extra_on_target: Vec::new(),
                changed: Vec::new(),
                objects: None,
                unresolved: Vec::new(),
            },
        );
    }
    let mut rt = mount(s, DESIGN, false);
    node(&rt, "schema-diff-compare-row");
    node(&rt, "schema-diff-table-list-resizer");
    assert!(node(&rt, "schema-diff-detail-panel").rect[2] > 300.0);
    assert!(has_text(&rt, "note"));
    click(&mut rt, "schema-diff-table-row-t2");
    assert_eq!(
        rt.state.tools.native_transfer.schema_tables.active.as_deref(),
        Some("t2")
    );
    node(&rt, "native-schema-equal");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    click(&mut rt, "schema-diff-copy-summary");
    let expected = format!(
        "-- Schema diff: t1\n+ note\n\n-- Schema diff: t2\n({})",
        t("schemaDiff.identical")
    );
    assert_eq!(
        clipboard.text().as_deref().map(String::as_str),
        Some(expected.as_str())
    );
    assert!(requests.borrow().is_empty());
    rt.state.tools.native_transfer.comparing_schema = true;
    rt.state.tools.native_transfer.schema_tables.results.clear();
    repaint(&mut rt);
    assert!(!node(&rt, "schema-diff-copy-summary").focusable);
    assert!(has_text(&rt, t("common.loading")));
}

#[test]
fn schema_deploy_mounted_uses_reviewed_authority_and_consumes_exact_capability() {
    let mut plan = review();
    plan.statements[0].risk = Risk::Rewrite;
    plan.statements[0].requires_transaction = true;
    let (mut s, requests) = prepared(plan, true);
    s.tools.native_transfer.schema_deployment.without_transaction = true;
    s.tools.native_transfer.profiles.schema_options.require_rollback = true;
    let mut rt = mount(s, DESIGN, false);
    node(&rt, "schema-diff-deploy-panel");
    assert!(!has(&rt, "schema-diff-tabs"));
    assert!(has_text(
        &rt,
        &format!(
            "{}: Target database (sqlite)\n{}: t1, t2\n{}: 1",
            t("sync.target"),
            t("schemaDiff.tables"),
            t("schemaDiff.statements")
        )
    ));
    assert!(!node(&rt, "schema-diff-use-transaction").focusable);
    node(&rt, "schema-diff-require-rollback");
    node(&rt, "schema-diff-confirm-text");
    assert!(!node(&rt, "schema-diff-execute").focusable);
    for wrong in ["deploy", " DEPLOY ", "DELETE"] {
        rt.state.tools.native_transfer.schema_deployment.confirmation.text = wrong.into();
        repaint(&mut rt);
        assert!(!node(&rt, "schema-diff-execute").focusable);
    }
    rt.state.tools.native_transfer.schema_deployment.confirmation = rune::TextEdit::default();
    repaint(&mut rt);
    click(&mut rt, "schema-diff-confirm-text");
    rt.key(rune::KeyEvent::from(rune::Key::Text("DEPLOY".into())));
    repaint(&mut rt);
    assert_eq!(
        rt.state.tools.native_transfer.schema_deployment.confirmation.text,
        "DEPLOY"
    );
    assert!(node(&rt, "schema-diff-execute").focusable);
    click(&mut rt, "schema-diff-execute");
    let epoch = match requests.borrow().as_slice() {
        [AdapterJob::DeployNativeUnifiedSchemaPlan { epoch, request }] => {
            assert_eq!(request.token, "reviewed-capability");
            assert_eq!(request.confirmation, "DEPLOY");
            assert!(request.use_transaction && request.require_rollback);
            assert_eq!(request.plan.endpoints.target.identity, "target");
            *epoch
        }
        other => panic!(
            "expected exactly one authorized deployment, got {} jobs",
            other.len()
        ),
    };
    assert!(!node(&rt, "schema-diff-execute").focusable);
    rt.state
        .deliver_host_job(AdapterDelivery::NativeSchemaPlanDeployed {
            epoch,
            result: Ok(DeployResult {
                status: DeployStatus::RolledBack,
                executed_count: 0,
                statement_count: 1,
                error: Some("Target constraint rejected DDL".into()),
            }),
        });
    repaint(&mut rt);
    node(&rt, "schema-diff-deploy-result");
    assert!(has_text(
        &rt,
        &format!("{}: rolled_back", t("schemaDiff.deployStatus"))
    ));
    assert!(has_text(&rt, "Target constraint rejected DDL"));
    assert!(has_text(&rt, &format!("0/1 {}", t("schemaDiff.executed"))));
    assert!(!node(&rt, "schema-diff-execute").focusable);
    assert_eq!(requests.borrow().len(), 1);
}

#[test]
fn schema_deploy_mounted_blocks_missing_scope_empty_requirements_rollback_and_transactions() {
    let make = |plan| prepared(plan, false).0;
    let blocked = |s| {
        let rt = mount(s, DESIGN, false);
        assert!(!node(&rt, "schema-diff-execute").focusable);
        assert!(!rt.state.schema_deploy_ready());
    };
    let mut plan = review();
    plan.statements.clear();
    blocked(make(plan));
    let mut plan = review();
    plan.requirements.push("Unsupported prerequisite".into());
    blocked(make(plan));
    let mut s = make(review());
    s.tools.native_transfer
        .target
        .catalog
        .as_mut()
        .expect("test catalog")
        .read_only = true;
    blocked(s);
    let mut s = make(review());
    s.tools.native_transfer.profiles.schema_options.include_indexes =
        !s.tools.native_transfer.profiles.schema_options.include_indexes;
    blocked(s);
    let mut plan = review();
    plan.rollback_complete = false;
    plan.statements[0].rollback_sql = None;
    let mut s = make(plan);
    s.tools.native_transfer.profiles.schema_options.require_rollback = true;
    blocked(s);
    let mut plan = review();
    plan.transactional = false;
    plan.statements[0].requires_transaction = true;
    let s = make(plan);
    let rt = mount(s, DESIGN, false);
    assert!(!node(&rt, "schema-diff-use-transaction").focusable);
    assert!(!node(&rt, "schema-diff-execute").focusable);
}

#[test]
fn schema_deploy_mounted_displays_each_actual_terminal_receipt_without_retry() {
    for (status, wire, count, error) in [
        (DeployStatus::Committed, "committed", 1, None),
        (
            DeployStatus::Failed,
            "failed",
            0,
            Some("Real execution failed"),
        ),
        (
            DeployStatus::Unknown,
            "unknown",
            0,
            Some("Outcome is unknown"),
        ),
    ] {
        let (mut s, requests) = prepared(review(), false);
        s.tools.native_transfer.profiles.schema_options.require_rollback = false;
        s.tools.native_transfer.schema_deployment.result = Some(DeployResult {
            status,
            executed_count: count,
            statement_count: 1,
            error: error.map(str::to_owned),
        });
        let rt = mount(s, DESIGN, false);
        node(&rt, "schema-diff-deploy-result");
        assert!(has_text(
            &rt,
            &format!("{}: {wire}", t("schemaDiff.deployStatus"))
        ));
        assert!(has_text(
            &rt,
            &format!("{count}/1 {}", t("schemaDiff.executed"))
        ));
        if let Some(message) = error {
            assert!(has_text(&rt, message));
        }
        assert!(!node(&rt, "schema-diff-execute").focusable);
        assert!(requests.borrow().is_empty());
    }
}

#[test]
fn schema_deploy_mounted_transaction_and_rollback_toggles_change_real_gate() {
    let (mut s, requests) = prepared(review(), false);
    s.tools.native_transfer.profiles.schema_options.require_rollback = true;
    let mut rt = mount(s, DESIGN, false);
    assert!(node(&rt, "schema-diff-execute").focusable);
    click(&mut rt, "schema-diff-use-transaction");
    assert!(
        rt.state
            .tools.native_transfer
            .schema_deployment
            .without_transaction
    );
    assert!(!node(&rt, "schema-diff-execute").focusable);
    click(&mut rt, "schema-diff-require-rollback");
    assert!(
        !rt.state
            .tools.native_transfer
            .profiles
            .schema_options
            .require_rollback
    );
    assert!(node(&rt, "schema-diff-execute").focusable);
    assert!(requests.borrow().is_empty());

    let mut plan = review();
    plan.transactional = false;
    let (mut s, _) = prepared(plan, false);
    s.tools.native_transfer.profiles.schema_options.require_rollback = false;
    let mut rt = mount(s, DESIGN, false);
    assert!(!node(&rt, "schema-diff-use-transaction").focusable);
    assert!(has_text(
        &rt,
        &format!(
            "{} ({})",
            t("schemaDiff.useTransaction"),
            t("schemaDiff.txUnsupported")
        )
    ));
    assert!(node(&rt, "schema-diff-execute").focusable);
    click(&mut rt, "schema-diff-require-rollback");
    assert!(
        rt.state
            .tools.native_transfer
            .profiles
            .schema_options
            .require_rollback
    );
    assert!(
        !node(&rt, "schema-diff-execute").focusable,
        "rollback cannot be promised when the review lacks transaction capability"
    );
}

fn schema_objects_layout_fixture(objects: bool) -> (AppState, Requests) {
    use datazen_ui_api::native_schema_deploy::{ObjectCatalog, SchemaObject};

    let (mut state, requests) = schema(Objects);
    state.load_schema_objects(None, false);
    let epoch = match requests.borrow().last().unwrap() {
        AdapterJob::ReadNativeSchemaObjects { epoch, endpoints } => {
            assert_eq!(endpoints.source.identity, "source");
            assert_eq!(endpoints.target.identity, "target");
            *epoch
        }
        request => panic!("expected scoped schema catalog request, got {request:?}"),
    };
    let catalog = |side: &str| ObjectCatalog {
        objects: if objects {
            vec![
                SchemaObject {
                    kind: "view".into(),
                    schema: None,
                    name: format!("{side}_view"),
                    signature: None,
                    target_schema: None,
                    target_name: None,
                },
                SchemaObject {
                    kind: "trigger".into(),
                    schema: None,
                    name: format!("{side}_trigger"),
                    signature: None,
                    target_schema: None,
                    target_name: Some("t1".into()),
                },
            ]
        } else {
            Vec::new()
        },
        errors: Vec::new(),
    };
    state.deliver_host_job(AdapterDelivery::NativeSchemaObjectsRead {
        epoch,
        result: Ok((catalog("source"), catalog("target"))),
    });
    requests.borrow_mut().clear();
    (state, requests)
}

fn assert_wizard_clip_contains(rt: &Runtime<AppState>, key: &str) {
    let viewport = node(rt, "migration-wizard-scroll").rect;
    let rect = node(rt, key).rect;
    assert!(
        rect[0] >= viewport[0]
            && rect[1] >= viewport[1]
            && rect[0] + rect[2] <= viewport[0] + viewport[2]
            && rect[1] + rect[3] <= viewport[1] + viewport[3],
        "{key} outside scroll clip: rect={rect:?}, viewport={viewport:?}"
    );
    let (x, y) = rt.find(key).expect("visible click point");
    assert!(
        rt.element_at(x, y)
            .is_some_and(|hit| hit.path().contains(key)),
        "{key} must also be physically hit-testable"
    );
}

fn wheel_schema_layout(rt: &mut Runtime<AppState>, delta: f32) {
    let [x, y, w, h] = node(rt, "migration-wizard-scroll").rect;
    rt.wheel(x + w / 2.0, y + h / 2.0, delta);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn schema_objects_mounted_reveals_the_lower_target_and_keeps_the_footer() {
    let (state, requests) = schema_objects_layout_fixture(true);
    let mut rt = mount(state, (900.0, 640.0), false);
    let nav = node(&rt, "schema-diff-wizard-nav").rect;
    let footer = node(&rt, "schema-diff-status-bar").rect;
    click(&mut rt, "schema-diff-object-kind-toggle-source-trigger");
    let viewport = node(&rt, "migration-wizard-scroll").rect;
    let content = node(&rt, "migration-wizard-content").rect;
    assert!(
        content[3] > viewport[3],
        "overflow must belong to the scroll body: content={content:?}, viewport={viewport:?}"
    );
    assert!(node(&rt, "vertical-scrollbar").rect[3] > 0.0);
    let header = "schema-diff-object-kind-toggle-target-trigger";
    let original = node(&rt, header).rect;
    assert!(original[1] + original[3] > viewport[1] + viewport[3]);
    wheel_schema_layout(&mut rt, -240.0);
    assert!(node(&rt, header).rect[1] < original[1]);
    assert_wizard_clip_contains(&rt, header);
    click(&mut rt, header);
    let target = "schema-diff-object-row-target-trigger-0";
    assert_wizard_clip_contains(&rt, target);
    click(&mut rt, target);
    let (source_objects, target_objects) = rt.state.tools.native_transfer.schema_objects.selected();
    assert!(source_objects.is_empty());
    assert_eq!(target_objects.len(), 1);
    assert_eq!(target_objects[0].name, "target_trigger");
    assert_eq!(target_objects[0].target_name.as_deref(), Some("t1"));
    assert_eq!(node(&rt, "schema-diff-wizard-nav").rect, nav);
    assert_eq!(node(&rt, "schema-diff-status-bar").rect, footer);
    assert!(
        requests.borrow().is_empty(),
        "catalog interactions must not dispatch a schema write"
    );

    click(&mut rt, "schema-diff-object-select-none-target");
    wheel_schema_layout(&mut rt, 240.0);
    assert_wizard_clip_contains(&rt, "schema-diff-objects-select-none");
    click(&mut rt, "schema-diff-objects-select-none");
    click(&mut rt, "native-schema-compare");
    let message = t("schemaDiff.selectionRequired");
    let error = rt
        .elements()
        .into_iter()
        .find(|element| element.text.as_deref() == Some(message) && !element.exiting)
        .expect("actual empty selection status");
    let viewport = node(&rt, "migration-wizard-scroll").rect;
    assert!(
        error.rect[1] >= viewport[1] && error.rect[1] + error.rect[3] <= viewport[1] + viewport[3],
        "empty selection error outside scroll clip: error={:?}, viewport={viewport:?}",
        error.rect
    );
    assert_eq!(rt.state.tools.native_transfer.step, Objects);
    assert_eq!(node(&rt, "schema-diff-wizard-nav").rect, nav);
    assert_eq!(node(&rt, "schema-diff-status-bar").rect, footer);
    assert!(requests.borrow().is_empty());
}

#[test]
fn schema_objects_mounted_short_selection_error_keeps_the_bottom_margin() {
    for size in [(900.0, 640.0), DESIGN] {
        let (state, requests) = schema_objects_layout_fixture(false);
        let mut rt = mount(state, size, false);
        let nav = node(&rt, "schema-diff-wizard-nav").rect;
        let footer = node(&rt, "schema-diff-status-bar").rect;
        click(&mut rt, "schema-diff-objects-select-none");
        click(&mut rt, "native-schema-compare");
        let viewport = node(&rt, "migration-wizard-scroll").rect;
        let content = node(&rt, "migration-wizard-content").rect;
        let message = t("schemaDiff.selectionRequired");
        let error = rt
            .elements()
            .into_iter()
            .find(|element| element.text.as_deref() == Some(message) && !element.exiting)
            .expect("actual empty selection status");
        assert!(
            (content[3] - viewport[3]).abs() <= 0.5,
            "short body fills the viewport: content={content:?}, viewport={viewport:?}"
        );
        assert!(
            (viewport[1] + viewport[3] - error.rect[1] - error.rect[3] - 24.0).abs() <= 0.5,
            "short error keeps the existing bottom padding: error={:?}, viewport={viewport:?}",
            error.rect
        );
        assert_eq!(node(&rt, "vertical-scrollbar").rect[3], 0.0);
        assert_eq!(node(&rt, "schema-diff-wizard-nav").rect, nav);
        assert_eq!(node(&rt, "schema-diff-status-bar").rect, footer);
        assert_eq!(rt.state.tools.native_transfer.step, Objects);
        assert!(requests.borrow().is_empty());
    }
}
