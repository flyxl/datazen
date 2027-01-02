use super::super::{Port, Tool};
use super::*;
use crate::history::{
    migration_run_support::read_native_migration_history, FileMigrationRuns, FileQueryHistory,
};
use crate::live::{host_registry, HostJob};
use crate::store::{test_support::sqlite_config, FileConnectionRepository};
use datazen_driver_api::Value;
use datazen_ui_api::native_transfer::FileReadComparison;
use datazen_ui_api::{AdapterDelivery, AdapterJob, ConnectionProfile, DesktopAdapter};

struct Fixture {
    service: ConnectionService,
    registry: Arc<DriverRegistry>,
    driver: Arc<dyn DatabaseDriver>,
    source: ConnectionConfig,
    target: ConnectionConfig,
    request: PlanRequest,
}

impl Fixture {
    async fn new(dir: &std::path::Path) -> Self {
        let service = ConnectionService::new(Arc::new(
            FileConnectionRepository::open(&dir.join("connections.json")).unwrap(),
        ));
        let registry = Arc::new(host_registry());
        let driver = crate::live::transfer_support::file_driver(&registry)
            .await
            .unwrap();
        let mut configs = Vec::new();
        let mut endpoints = Vec::new();
        for (id, definition) in [
            (
                "source",
                "CREATE TABLE entries(id INTEGER PRIMARY KEY, payload TEXT)",
            ),
            ("target", "CREATE TABLE entries(id INTEGER PRIMARY KEY)"),
        ] {
            let path = dir.join(id);
            std::fs::File::create(&path).unwrap();
            let config = sqlite_config(id, Some(path.to_str().unwrap().into()));
            let handle = driver.connect(&config).await.unwrap();
            driver.execute(&handle, definition).await.unwrap();
            driver
                .execute(&handle, "INSERT INTO entries(id) VALUES (13)")
                .await
                .unwrap();
            let identity = live_transfer::identity(driver.as_ref(), &handle)
                .await
                .unwrap();
            driver.disconnect(handle).await.unwrap();
            service
                .save(&crate::host_connection_scope(), config.clone())
                .await
                .unwrap();
            configs.push(config);
            endpoints.push(TransferEndpoint {
                explicit_scope: false,
                connection_id: id.into(),
                table: "entries".into(),
                identity,
                sql_scope: None,
            });
        }
        let [source, target] = configs.try_into().ok().unwrap();
        let [source_endpoint, target_endpoint] = endpoints.try_into().ok().unwrap();
        let request = PlanRequest {
            comparison: FileReadComparison {
                source: source_endpoint,
                target: target_endpoint,
            },
            allow_destructive: false,
            include_indexes: true,
        };
        Self {
            service,
            registry,
            driver,
            source,
            target,
            request,
        }
    }

    async fn review(&self) -> Prepared {
        let slot = ReviewSlot::default();
        prepare(
            &self.service,
            &self.registry,
            self.request.clone(),
            Arc::clone(&slot),
        )
        .await
        .unwrap();
        let plan = slot.lock().unwrap().take().unwrap();
        plan
    }
}

#[test]
fn schema_config_export_writes_only_reviewed_selection_and_does_not_clobber() {
    use datazen_ui_api::native_schema_config::Config;
    use datazen_ui_api::native_schema_deploy::{SchemaEndpoint, SchemaEndpoints, SchemaObject};

    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let fixture = Fixture::new(dir.path()).await;
        let history = HistoryService::new(
            Arc::new(FileQueryHistory::open(&dir.path().join("query-history.json")).unwrap()),
            Arc::new(FileMigrationRuns::new(
                &dir.path().join("migration-runs.json"),
            )),
        );
        let source = fixture.driver.connect(&fixture.source).await.unwrap();
        fixture
            .driver
            .execute(&source, "CREATE VIEW entry_ids AS SELECT id FROM entries")
            .await
            .unwrap();
        let profiles = [&fixture.source, &fixture.target]
            .into_iter()
            .map(|config| ConnectionProfile {
                id: config.id.clone(),
                name: config.name.clone(),
                engine: "sqlite".into(),
                host: None,
            })
            .collect::<Vec<_>>();
        let endpoint = |table: &TransferEndpoint| SchemaEndpoint {
            explicit_scope: false,
            connection_id: table.connection_id.clone(),
            identity: table.identity.clone(),
            sql_scope: None,
        };
        let endpoints = SchemaEndpoints {
            source: endpoint(&fixture.request.comparison.source),
            target: endpoint(&fixture.request.comparison.target),
        };
        let config = Config {
            version: 2,
            source_database: None,
            source_schema: None,
            target_database: None,
            target_schema: None,
            source_connection_id: "source".into(),
            target_connection_id: "target".into(),
            tables: vec!["entries".into()],
            target_only_tables: Vec::new(),
            source_objects: vec![SchemaObject {
                kind: "view".into(),
                schema: None,
                name: "entry_ids".into(),
                signature: None,
                target_schema: None,
                target_name: None,
            }],
            target_objects: Vec::new(),
            allow_destructive: false,
            include_indexes: true,
            require_rollback: true,
        };
        let (worker, mut queue) = tokio::sync::mpsc::unbounded_channel();
        let mut other = Port::new(
            worker.clone(),
            profiles.clone(),
            Vec::new(),
            dir.path().to_path_buf(),
            Tool::Transfer,
        );
        let mut schema = Port::new(
            worker,
            profiles,
            Vec::new(),
            dir.path().to_path_buf(),
            Tool::Schema,
        );
        let request = |epoch, name: &str, config| AdapterJob::SaveNativeSchemaConfig {
            epoch,
            endpoints: endpoints.clone(),
            config,
            destination: dir.path().join(name),
        };
        assert!(!other.begin_job(request(1, "unused", config.clone())));
        let mut wrong_id = config.clone();
        wrong_id.target_connection_id = "another target".into();
        assert!(!schema.begin_job(request(1, "unused", wrong_id)));
        let output = dir.path().join("setup.json");
        for (epoch, name, should_write) in [
            (1, "setup", true),
            (2, "setup.json", false),
            (3, "stale", false),
        ] {
            if epoch == 3 {
                fixture
                    .driver
                    .execute(&source, "DROP VIEW entry_ids")
                    .await
                    .unwrap();
            }
            assert!(schema.begin_job(request(epoch, name, config.clone())));
            let HostJob::DetachedSync(job) = queue.try_recv().unwrap() else {
                panic!("wrong job lane")
            };
            job.run(
                &fixture.service,
                &fixture.registry,
                &history,
                dir.path(),
                None,
            )
            .await;
            let answers = schema.poll_jobs();
            let [AdapterDelivery::NativeSchemaConfigSaved {
                epoch: delivered,
                result,
            }] = answers.as_slice()
            else {
                panic!("missing config delivery {answers:?}")
            };
            assert_eq!(*delivered, epoch);
            assert_eq!(result.is_ok(), should_write, "{result:?}");
            let bytes = std::fs::read_to_string(&output).unwrap();
            assert_eq!(Config::parse(&bytes), Ok(config.clone()));
            assert!(!bytes.contains("identity"));
            assert!(!dir.path().join("stale.json").exists());
        }
        fixture.driver.disconnect(source).await.unwrap();
    });
}

#[test]
fn schema_deploy_uses_reviewed_sql_and_keeps_existing_rows() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let fixture = Fixture::new(dir.path()).await;
        let history = HistoryService::new(
            Arc::new(FileQueryHistory::open(&dir.path().join("query-history.json")).unwrap()),
            Arc::new(FileMigrationRuns::new(
                &dir.path().join("migration-runs.json"),
            )),
        );
        let profiles = [&fixture.source, &fixture.target]
            .into_iter()
            .map(|config| ConnectionProfile {
                id: config.id.clone(),
                name: config.name.clone(),
                engine: "sqlite".into(),
                host: None,
            })
            .collect::<Vec<_>>();
        let (worker, mut queue) = tokio::sync::mpsc::unbounded_channel();
        let mut schema = Port::new(
            worker.clone(),
            profiles.clone(),
            Vec::new(),
            dir.path().to_path_buf(),
            Tool::Schema,
        );
        let mut other = Port::new(
            worker,
            profiles,
            Vec::new(),
            dir.path().to_path_buf(),
            Tool::Schema,
        );
        assert!(schema.begin_job(AdapterJob::PrepareNativeSchemaPlan {
            epoch: 4,
            request: fixture.request.clone()
        }));
        let HostJob::DetachedSync(review) = queue.try_recv().unwrap() else {
            panic!("wrong job lane")
        };
        review
            .run(
                &fixture.service,
                &fixture.registry,
                &history,
                dir.path(),
                None,
            )
            .await;
        let deliveries = schema.poll_jobs();
        let [AdapterDelivery::NativeSchemaPlanPrepared {
            epoch: 4,
            result: Ok(prepared),
        }] = deliveries.as_slice()
        else {
            panic!("missing reviewed schema plan")
        };
        assert_eq!(prepared.statements.len(), 1);
        assert!(prepared.statements[0].sql.contains("ADD COLUMN"));
        assert_eq!(prepared.statements[0].risk, Risk::Additive);
        assert!(prepared.requirements.is_empty());
        let request = |token: String, plan| AdapterJob::DeployNativeSchemaPlan {
            epoch: 5,
            request: DeployRequest {
                plan,
                token,
                confirmation: String::new(),
                use_transaction: true,
                require_rollback: false,
            },
        };
        let exact = || request(prepared.token.clone(), fixture.request.clone());
        let mut tampered = fixture.request.clone();
        tampered.include_indexes = false;
        assert!(!schema.begin_job(request("another review".into(), fixture.request.clone())));
        assert!(!schema.begin_job(request(prepared.token.clone(), tampered)));
        assert!(!other.begin_job(exact()));
        assert!(schema.begin_job(exact()));
        assert!(!schema.begin_job(exact()));
        let HostJob::DetachedSync(deploy) = queue.try_recv().unwrap() else {
            panic!("wrong job lane")
        };
        deploy
            .run(
                &fixture.service,
                &fixture.registry,
                &history,
                dir.path(),
                None,
            )
            .await;
        let deliveries = schema.poll_jobs();
        let [AdapterDelivery::NativeSchemaPlanDeployed {
            epoch: 5,
            result: Ok(result),
        }] = deliveries.as_slice()
        else {
            panic!("missing deployment result")
        };
        assert_eq!(result.status, DeployStatus::Committed);
        assert_eq!(result.executed_count, 1);
        let runs = read_native_migration_history(&history, MigrationOperation::SchemaDiff)
            .await
            .unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].committed_count, 1);
        let mut target = fixture.target.clone();
        target.read_only = true;
        let target_handle = fixture.driver.connect(&target).await.unwrap();
        let rows = fixture
            .driver
            .query(&target_handle, "SELECT id, payload FROM entries")
            .await
            .unwrap()
            .rows;
        assert_eq!(rows, vec![vec![Some(Value::Integer(13)), None]]);
        fixture.driver.disconnect(target_handle).await.unwrap();
    });
}

#[test]
fn schema_deploy_rejects_stale_or_read_only_profiles_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut fixture = Fixture::new(dir.path()).await;
        let prepared = fixture.review().await;
        fixture.target.read_only = true;
        fixture
            .service
            .save(&crate::host_connection_scope(), fixture.target.clone())
            .await
            .unwrap();
        assert_eq!(
            execute(&fixture.service, &fixture.registry, &prepared, true)
                .await
                .unwrap_err(),
            READ_ONLY
        );
        fixture.target.read_only = false;
        fixture
            .service
            .save(&crate::host_connection_scope(), fixture.target.clone())
            .await
            .unwrap();
        let source_handle = fixture.driver.connect(&fixture.source).await.unwrap();
        fixture
            .driver
            .execute(&source_handle, "ALTER TABLE entries ADD COLUMN newer TEXT")
            .await
            .unwrap();
        fixture.driver.disconnect(source_handle).await.unwrap();
        let target_path = fixture.target.database.as_deref().unwrap();
        let before = std::fs::read(target_path).unwrap();
        assert_eq!(
            execute(&fixture.service, &fixture.registry, &prepared, true)
                .await
                .unwrap_err(),
            STALE
        );
        assert_eq!(std::fs::read(target_path).unwrap(), before);
    });
}

#[test]
fn sqlite_schema_objects_discover_views_and_triggers_and_block_opaque_deployment() {
    use datazen_ui_api::native_schema_deploy::{
        SchemaEndpoint, SchemaEndpoints, UnifiedDeployRequest, UnifiedPlanRequest,
    };

    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let fixture = Fixture::new(dir.path()).await;
        let history = HistoryService::new(
            Arc::new(FileQueryHistory::open(&dir.path().join("query-history.json")).unwrap()),
            Arc::new(FileMigrationRuns::new(
                &dir.path().join("migration-runs.json"),
            )),
        );
        let profiles = [&fixture.source, &fixture.target]
            .into_iter()
            .map(|config| ConnectionProfile {
                id: config.id.clone(),
                name: config.name.clone(),
                engine: "sqlite".into(),
                host: None,
            })
            .collect::<Vec<_>>();
        let source = fixture.driver.connect(&fixture.source).await.unwrap();
        fixture
            .driver
            .execute(&source, "CREATE VIEW entry_ids AS SELECT id FROM entries")
            .await
            .unwrap();
        fixture
            .driver
            .execute(
                &source,
                "CREATE TRIGGER count_entry AFTER INSERT ON entries BEGIN SELECT NEW.id; END",
            )
            .await
            .unwrap();
        let endpoint = |table: &TransferEndpoint| SchemaEndpoint {
            explicit_scope: false,
            connection_id: table.connection_id.clone(),
            identity: table.identity.clone(),
            sql_scope: None,
        };
        let endpoints = SchemaEndpoints {
            source: endpoint(&fixture.request.comparison.source),
            target: endpoint(&fixture.request.comparison.target),
        };
        let (worker, mut queue) = tokio::sync::mpsc::unbounded_channel();
        let mut port = Port::new(
            worker.clone(),
            profiles.clone(),
            Vec::new(),
            dir.path().to_path_buf(),
            Tool::Schema,
        );
        let mut other = Port::new(
            worker,
            profiles,
            Vec::new(),
            dir.path().to_path_buf(),
            Tool::Schema,
        );
        assert!(port.begin_job(AdapterJob::ReadNativeSchemaObjects {
            epoch: 1,
            endpoints: endpoints.clone()
        }));
        let HostJob::DetachedSync(job) = queue.try_recv().unwrap() else {
            panic!("wrong job lane")
        };
        job.run(
            &fixture.service,
            &fixture.registry,
            &history,
            dir.path(),
            None,
        )
        .await;
        let answers = port.poll_jobs();
        let [AdapterDelivery::NativeSchemaObjectsRead {
            epoch: 1,
            result: Ok((source_catalog, target_catalog)),
        }] = answers.as_slice()
        else {
            panic!("missing catalog {answers:?}")
        };
        assert_eq!(
            source_catalog
                .objects
                .iter()
                .map(|object| (object.kind.as_str(), object.name.as_str()))
                .collect::<Vec<_>>(),
            [("view", "entry_ids"), ("trigger", "count_entry")]
        );
        assert!(source_catalog.errors.is_empty());
        assert!(target_catalog.errors.is_empty());
        let view = source_catalog
            .objects
            .iter()
            .find(|object| object.name == "entry_ids")
            .unwrap()
            .clone();
        assert_eq!(view.kind, "view");
        let trigger = source_catalog
            .objects
            .iter()
            .find(|object| object.kind == "trigger")
            .unwrap();
        assert_eq!(trigger.name, "count_entry");
        assert_eq!(trigger.target_name.as_deref(), Some("entries"));
        assert!(target_catalog.objects.is_empty());
        let plan = UnifiedPlanRequest {
            endpoints,
            table_pairs: Vec::new(),
            missing_target_tables: Vec::new(),
            target_only_tables: Vec::new(),
            source_objects: vec![view],
            target_objects: Vec::new(),
            allow_destructive: false,
            include_indexes: true,
        };
        assert!(port.begin_job(AdapterJob::PrepareNativeUnifiedSchemaPlan {
            epoch: 2,
            request: plan.clone(),
        }));
        let HostJob::DetachedSync(job) = queue.try_recv().unwrap() else {
            panic!("wrong job lane")
        };
        job.run(
            &fixture.service,
            &fixture.registry,
            &history,
            dir.path(),
            None,
        )
        .await;
        let answers = port.poll_jobs();
        let [AdapterDelivery::NativeSchemaPlanPrepared {
            epoch: 2,
            result: Ok(review),
        }] = answers.as_slice()
        else {
            panic!("missing review {answers:?}")
        };
        assert!(review.statements.is_empty(), "{review:?}");
        assert!(
            review
                .requirements
                .iter()
                .any(|issue| issue.contains("opaque")),
            "{review:?}"
        );
        let deploy = || AdapterJob::DeployNativeUnifiedSchemaPlan {
            epoch: 3,
            request: UnifiedDeployRequest {
                plan: plan.clone(),
                token: review.token.clone(),
                use_transaction: true,
                require_rollback: false,
                confirmation: String::new(),
            },
        };
        assert!(!port.begin_job(deploy()));
        assert!(!other.begin_job(deploy()));
        assert!(queue.try_recv().is_err());
        let target = fixture.driver.connect(&fixture.target).await.unwrap();
        assert!(fixture
            .driver
            .query(&target, "SELECT id FROM entry_ids")
            .await
            .is_err());
        assert!(fixture
            .driver
            .query(
                &target,
                "SELECT name FROM sqlite_master WHERE type='trigger'"
            )
            .await
            .unwrap()
            .rows
            .is_empty());
        fixture.driver.disconnect(target).await.unwrap();
        fixture.driver.disconnect(source).await.unwrap();
    });
}

#[test]
fn unified_table_review_preserves_unproven_sqlite_drops_and_verifies_source_absence() {
    use datazen_ui_api::native_schema_deploy::{
        SchemaEndpoint, SchemaEndpoints, UnifiedDeployRequest, UnifiedPlanRequest,
    };

    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let fixture = Fixture::new(dir.path()).await;
        let history = HistoryService::new(
            Arc::new(FileQueryHistory::open(&dir.path().join("query-history.json")).unwrap()),
            Arc::new(FileMigrationRuns::new(
                &dir.path().join("migration-runs.json"),
            )),
        );
        let source = fixture.driver.connect(&fixture.source).await.unwrap();
        let target = fixture.driver.connect(&fixture.target).await.unwrap();
        for (handle, sql) in [
            (
                &source,
                "CREATE TABLE items(id INTEGER PRIMARY KEY, title TEXT)",
            ),
            (&source, "CREATE TABLE fresh(id INTEGER PRIMARY KEY)"),
            (&target, "CREATE TABLE items(id INTEGER PRIMARY KEY)"),
            (&target, "CREATE TABLE archive(id INTEGER PRIMARY KEY)"),
            (&target, "CREATE TABLE preserved(id INTEGER PRIMARY KEY)"),
        ] {
            fixture.driver.execute(handle, sql).await.unwrap();
        }
        let endpoint = |table: &TransferEndpoint| SchemaEndpoint {
            explicit_scope: false,
            connection_id: table.connection_id.clone(),
            identity: table.identity.clone(),
            sql_scope: None,
        };
        let endpoints = SchemaEndpoints {
            source: endpoint(&fixture.request.comparison.source),
            target: endpoint(&fixture.request.comparison.target),
        };
        let diff = super::super::schema_objects::compare_table(
            &fixture.service,
            &fixture.registry,
            endpoints.clone(),
            "fresh".into(),
            "fresh".into(),
            false,
        )
        .await
        .unwrap();
        assert_eq!(diff.missing_on_target, ["id"]);

        let plan = |allow_destructive| UnifiedPlanRequest {
            endpoints: endpoints.clone(),
            table_pairs: ["entries", "items"]
                .into_iter()
                .map(|name| (name.into(), name.into()))
                .collect(),
            missing_target_tables: Vec::new(),
            target_only_tables: vec!["archive".into()],
            source_objects: Vec::new(),
            target_objects: Vec::new(),
            allow_destructive,
            include_indexes: true,
        };
        let prepare = async |allow_destructive| {
            let slot = super::super::schema_objects::ReviewSlot::default();
            let visible = super::super::schema_objects::prepare(
                &fixture.service,
                &fixture.registry,
                plan(allow_destructive),
                Arc::clone(&slot),
            )
            .await
            .unwrap();
            let reviewed = slot.lock().unwrap().take().unwrap();
            (visible, reviewed)
        };

        let (default, prepared) = prepare(false).await;
        assert_eq!(default.statements.len(), 2, "{default:?}");
        assert!(default
            .statements
            .iter()
            .all(|statement| !statement.sql.contains("DROP TABLE")));
        assert!(default
            .warnings
            .iter()
            .any(|warning| warning.contains("archive")));
        let deploy = |allow_destructive, token, confirmation: &str| UnifiedDeployRequest {
            plan: plan(allow_destructive),
            token,
            use_transaction: true,
            require_rollback: false,
            confirmation: confirmation.into(),
        };
        assert!(prepared.admits(&deploy(false, default.token.clone(), "")));
        let (destructive, blocked) = prepare(true).await;
        assert!(destructive.statements.is_empty(), "{destructive:?}");
        assert!(
            destructive
                .requirements
                .iter()
                .any(|issue| issue.contains("opaque")),
            "{destructive:?}"
        );
        assert!(!blocked.admits(&deploy(true, destructive.token, "DEPLOY")));

        fixture
            .driver
            .execute(&source, "CREATE TABLE archive(id INTEGER PRIMARY KEY)")
            .await
            .unwrap();
        let rejected = super::super::schema_objects::deploy(
            &fixture.service,
            &fixture.registry,
            &history,
            deploy(false, default.token, ""),
            prepared,
        )
        .await
        .unwrap_err();
        assert!(rejected.contains("reviewed schema changed"));
        assert!(fixture
            .driver
            .query(&target, "SELECT payload FROM entries")
            .await
            .is_err());
        for sql in ["SELECT id FROM archive", "SELECT id FROM preserved"] {
            fixture.driver.query(&target, sql).await.unwrap();
        }
        fixture.driver.disconnect(source).await.unwrap();
        fixture.driver.disconnect(target).await.unwrap();
    });
}

#[test]
#[ignore = "requires the isolated PostgreSQL schema-compare fixture"]
fn postgres_compare_and_deploy_use_explicit_source_and_target_namespaces() {
    use super::super::schema_objects;
    use datazen_ui_api::native_schema_deploy::{
        DeployStatus, SchemaEndpoint, SchemaEndpoints, UnifiedDeployRequest, UnifiedPlanRequest,
    };
    use datazen_ui_api::native_transfer::{NativeSqlScope, TransferChoice, TransferSide};

    let port = std::env::var("DATAZEN_SCHEMA_COMPARE_TEST_PG_PORT")
        .expect("isolated fixture port")
        .parse::<u16>()
        .expect("TCP port");
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let service = ConnectionService::new(Arc::new(
            FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap(),
        ));
        let registry = host_registry();
        let driver = registry.get(&"postgresql".into()).await.unwrap();
        let profile = |id, schema: &str| {
            let mut profile = sqlite_config(id, Some("datazen_schema_scope_test".into()));
            profile.database_type = "postgresql".into();
            profile.host = Some("127.0.0.1".into());
            profile.port = Some(port);
            profile.username = Some("datazen_e2e".into());
            profile.schema = Some(schema.into());
            profile
        };
        let mut source = profile("source", "public");
        let target = profile("target", "qa_target");
        let checker = driver.connect(&target).await.unwrap();
        let marker = driver
            .query(&checker, "SELECT marker FROM public.rune_e2e_fixture")
            .await
            .unwrap();
        assert_eq!(marker.rows, [vec![Some(Value::String("datazen-schema-scope-fixture".into()))]]);
        source.read_only = true;
        for config in [source, target] {
            service.save(&crate::host_connection_scope(), config).await.unwrap();
        }
        let choose = async |id: &str, side, requested_scope: Option<NativeSqlScope>| {
            let explicit_scope = requested_scope.is_some();
            let catalog = live_transfer::catalog(
                &service,
                &registry,
                TransferChoice { requested_scope, connection_id: id.into(), table: None },
                true,
                side,
                crate::live::live_sql_transfer::TargetScope::Namespace,
            )
            .await
            .unwrap();
            assert_eq!(catalog.tables, ["entries"]);
            SchemaEndpoint {
                explicit_scope,
                connection_id: id.into(),
                identity: catalog.identity,
                sql_scope: catalog.sql_scope,
            }
        };
        let endpoints = SchemaEndpoints {
            source: choose("source", TransferSide::Source, Some(NativeSqlScope {
                engine: "postgresql".into(),
                database: "datazen_schema_scope_test".into(),
                schema: Some("qa_source".into()),
            })).await,
            target: choose("target", TransferSide::Target, Some(NativeSqlScope {
                engine: "postgresql".into(),
                database: "datazen_schema_selected".into(),
                schema: Some("qa_selected".into()),
            })).await,
        };
        let compare = schema_objects::compare_table(
            &service, &registry, endpoints.clone(), "entries".into(), "entries".into(), true,
        ).await.unwrap();
        assert_eq!(compare.missing_on_target, ["wanted"]);
        let exported = dir.path().join("scope.json");
        let portable = datazen_ui_api::native_schema_config::Config::parse(
            r#"{"version":2,"sourceConnectionId":"source","targetConnectionId":"target",
                "sourceDatabase":"datazen_schema_scope_test","sourceSchema":"qa_source",
                "targetDatabase":"datazen_schema_selected","targetSchema":"qa_selected",
                "tables":["qa_source.entries"]}"#,
        ).unwrap();
        schema_objects::save_config(
            &service, &registry, endpoints.clone(), portable.clone(), exported.clone(),
        ).await.unwrap();
        assert_eq!(
            datazen_ui_api::native_schema_config::Config::parse(
                &std::fs::read_to_string(exported).unwrap(),
            ),
            Ok(portable),
        );
        let request = UnifiedPlanRequest {
            endpoints,
            table_pairs: vec![("entries".into(), "entries".into())],
            missing_target_tables: Vec::new(),
            target_only_tables: Vec::new(),
            source_objects: Vec::new(),
            target_objects: Vec::new(),
            allow_destructive: false,
            include_indexes: true,
        };
        let columns = "SELECT table_schema || ':' || column_name FROM information_schema.columns
            WHERE table_schema IN ('public', 'qa_source', 'qa_target')
              AND table_name = 'entries' ORDER BY table_schema, ordinal_position";
        let before = driver.query(&checker, columns).await.unwrap().rows;
        let mut selected = profile("target", "qa_selected");
        selected.database = Some("datazen_schema_selected".into());
        let selected_handle = driver.connect(&selected).await.unwrap();
        let selected_columns = "SELECT column_name FROM information_schema.columns
            WHERE table_schema = 'qa_selected' AND table_name = 'entries' ORDER BY ordinal_position";
        assert_eq!(driver.query(&selected_handle, selected_columns).await.unwrap().rows,
            [vec![Some(Value::String("id".into()))]]);
        let mut ambiguous = request.clone();
        ambiguous.table_pairs[0].0 = "qa_source.entries".into();
        assert!(schema_objects::prepare(
            &service, &registry, ambiguous, Default::default(),
        ).await.unwrap_err().contains("exact table name"));
        let mut invalid = request.clone();
        invalid.endpoints.target.sql_scope.as_mut().unwrap().engine = "mysql".into();
        assert!(schema_objects::prepare(
            &service, &registry, invalid, Default::default(),
        ).await.is_err());
        let slot = schema_objects::ReviewSlot::default();
        let review = schema_objects::prepare(
            &service, &registry, request.clone(), slot.clone(),
        ).await.unwrap();
        assert!(review.requirements.is_empty(), "{:?}", review.requirements);
        assert_eq!(review.statements.len(), 1);
        assert!(review.statements[0].sql.starts_with(
            "ALTER TABLE \"qa_selected\".\"entries\" ADD COLUMN \"wanted\""
        ), "{:?}", review.statements);
        assert!(!review.statements[0].sql.contains("decoy"));
        assert_eq!(driver.query(&checker, columns).await.unwrap().rows, before);
        assert_eq!(driver.query(&selected_handle, selected_columns).await.unwrap().rows,
            [vec![Some(Value::String("id".into()))]]);

        let history = HistoryService::new(
            Arc::new(FileQueryHistory::open(&dir.path().join("query-history.json")).unwrap()),
            Arc::new(FileMigrationRuns::new(&dir.path().join("migration-runs.json"))),
        );
        let prepared = slot.lock().unwrap().take().unwrap();
        let result = schema_objects::deploy(
            &service, &registry, &history,
            UnifiedDeployRequest {
                plan: request, token: review.token, use_transaction: true,
                require_rollback: false, confirmation: String::new(),
            },
            prepared,
        ).await.unwrap();
        assert_eq!(result.status, DeployStatus::Committed, "{result:?}");
        assert_eq!(driver.query(&checker, columns).await.unwrap().rows, before);
        assert_eq!(driver.query(&selected_handle, selected_columns).await.unwrap().rows,
            [vec![Some(Value::String("id".into()))], vec![Some(Value::String("wanted".into()))]]);
        driver.disconnect(selected_handle).await.unwrap();
        driver.disconnect(checker).await.unwrap();
    });
}
