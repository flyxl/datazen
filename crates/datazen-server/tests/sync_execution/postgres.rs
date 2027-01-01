//! Real service-layer acceptance, not the default MockDriver fixture.
//! Explicitly run only inside the disposable PostgreSQL marker launcher.
use super::*;
use datazen::migration::data_sync::{
    plan_store::SyncRunRequest, ChangeOperation, ExecutionOutcome, SyncOptions,
};
use datazen::shared::{id::OrganizationId, scope::OrganizationScope};

struct PgFixture {
    client: PathBuf,
    port: u16,
    user: String,
    password: String,
}

impl PgFixture {
    const SOURCE: &'static str = "datazen_e2e";
    const TARGET: &'static str = "datazen_e2e_alt";

    fn guarded() -> Self {
        let path = std::env::var_os("DATAZEN_PG_FIXTURE_CONFIG")
            .expect("explicit ignored test requires disposable PostgreSQL fixture config");
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).expect("read fixture config"))
                .expect("parse fixture config");
        let string = |name: &str| {
            value[name]
                .as_str()
                .expect("fixture string field")
                .to_owned()
        };
        assert_eq!(string("host"), "127.0.0.1");
        assert_eq!(string("database"), Self::SOURCE);
        assert_eq!(string("alternateDatabase"), Self::TARGET);
        assert_eq!(string("user"), "datazenqa");
        let port = value["port"]
            .as_u64()
            .and_then(|port| u16::try_from(port).ok())
            .filter(|port| *port > 1024)
            .expect("non-default fixture TCP port");
        let client = PathBuf::from(string("client"));
        assert!(client.is_absolute() && client.is_file());
        assert_eq!(
            client.file_name().and_then(|name| name.to_str()),
            Some("psql")
        );
        let fixture = Self {
            client,
            port,
            user: string("user"),
            password: string("password"),
        };
        assert!(!fixture.password.is_empty());
        for database in [Self::SOURCE, Self::TARGET] {
            assert_eq!(
                fixture.sql(database, "SELECT host(inet_server_addr()) || '|' || current_database() || '|' || marker FROM public.rune_e2e_fixture"),
                format!("127.0.0.1|{database}|datazen-rune-disposable")
            );
            assert_eq!(
                fixture.sql(database, "SELECT to_regclass('public.users') IS NULL"),
                "t"
            );
        }
        fixture
    }

    fn sql(&self, database: &str, sql: &str) -> String {
        assert!([Self::SOURCE, Self::TARGET].contains(&database));
        let result = std::process::Command::new(&self.client)
            .args([
                "-X",
                "-qAt",
                "-w",
                "-v",
                "ON_ERROR_STOP=1",
                "-h",
                "127.0.0.1",
                "-p",
            ])
            .arg(self.port.to_string())
            .args(["-U", &self.user, "-d", database, "-c", sql])
            .env("PGPASSWORD", &self.password)
            .output()
            .expect("disposable fixture SQL client");
        // Neither the fixture credential nor its environment is emitted.
        assert!(
            result.status.success(),
            "disposable SQL failed in {database}: {}",
            result.status
        );
        String::from_utf8(result.stdout)
            .expect("SQL stdout")
            .trim()
            .to_owned()
    }

    fn config(
        &self,
        name: &str,
        database: &str,
        read_only: bool,
    ) -> datazen_driver_api::ConnectionConfig {
        let mut config = fixture_config(name, "postgresql", "127.0.0.1");
        config.port = Some(self.port);
        config.database = Some(database.into());
        config.schema = Some("public".into());
        config.username = Some(self.user.clone());
        config.password = Some(self.password.clone());
        config.connection_timeout = 8;
        config.max_pool_size = 4;
        config.read_only = read_only;
        config
    }
}

struct FixtureDir(PathBuf);
impl Drop for FixtureDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
#[ignore = "requires a fresh disposable loopback PostgreSQL marker fixture"]
async fn real_postgres_service_prepares_reviews_applies_and_replays_only_exact_scope() {
    let pg = PgFixture::guarded();
    for database in [PgFixture::SOURCE, PgFixture::TARGET] {
        pg.sql(
            database,
            "CREATE TABLE public.users(id BIGINT PRIMARY KEY, name TEXT NOT NULL)",
        );
    }
    pg.sql(PgFixture::SOURCE, "INSERT INTO public.users VALUES (9007199254740993,'same'),(9007199254740994,'inserted'),(9007199254740995,'after')");
    pg.sql(PgFixture::TARGET, "INSERT INTO public.users VALUES (9007199254740993,'same'),(9007199254740995,'before'),(9007199254740996,'target-only')");
    let query = "SELECT id || '|' || name FROM public.users ORDER BY id";
    let source_before = pg.sql(PgFixture::SOURCE, query);
    let target_before = pg.sql(PgFixture::TARGET, query);
    let target_expected = "9007199254740993|same\n9007199254740994|inserted\n9007199254740995|after\n9007199254740996|target-only";

    let directory =
        FixtureDir(std::env::temp_dir().join(format!("dz-real-sync-{}", uuid::Uuid::new_v4())));
    // Exact production PostgreSQL factories, without any MockDriver or
    // fake resource provider installed into this registry.
    let registry = Arc::new(
        datazen::execution::runtime::driver_registry::DriverRegistry::with_factories(
            datazen_driver_postgres::factories(),
        )
        .expect("admit actual PostgreSQL factory"),
    );
    let fixture = execution_fixture_with(
        directory.0.clone(),
        registry,
        vec![
            pg.config("real source", PgFixture::SOURCE, true),
            pg.config("real target", PgFixture::TARGET, false),
        ],
    )
    .await;
    let source = fixture
        .open_session_at(
            &fixture.source_connection_id,
            PgFixture::SOURCE,
            Some("public"),
        )
        .await;
    let target = fixture
        .open_session_at(
            &fixture.target_connection_id,
            PgFixture::TARGET,
            Some("public"),
        )
        .await;
    let mut prepare = prepare_request(&source, &target);
    prepare.source_database = Some(PgFixture::SOURCE.into());
    prepare.target_database = Some(PgFixture::TARGET.into());
    prepare.source_schema = Some("public".into());
    prepare.target_schema = Some("public".into());
    let preview = fixture
        .execution
        .compare(&fixture.ctx, &prepare)
        .await
        .expect("real prepare");
    assert_eq!(preview.selection_revision, 1);
    let users = preview
        .tables
        .iter()
        .find(|table| table.source_table == "users")
        .expect("real users review");
    assert_eq!(
        (
            users.insert_count,
            users.update_count,
            users.delete_count,
            users.unchanged_count
        ),
        (1, 1, 1, 1)
    );

    let scope = OrganizationScope::new(fixture.ctx.organization_id.clone());
    let foreign = OrganizationScope::new(OrganizationId::new("unrelated-organization"));
    let first = fixture
        .plans
        .load_artifact(&scope, &preview.plan_id)
        .expect("owned artifact");
    let again = fixture
        .plans
        .load_artifact(&scope, &preview.plan_id)
        .expect("same owned artifact");
    assert!(Arc::ptr_eq(&first, &again));
    assert!(fixture
        .plans
        .load_artifact(&foreign, &preview.plan_id)
        .is_none());
    let plan = fixture
        .plans
        .peek(&scope, &preview.plan_id)
        .expect("review plan");
    let page = plan
        .comparison
        .load_table_page("users", "users", 0, 10)
        .expect("real reviewed page");
    assert_eq!(page.len(), 3);
    assert_eq!(pg.sql(PgFixture::SOURCE, query), source_before);
    assert_eq!(pg.sql(PgFixture::TARGET, query), target_before);

    let options = SyncOptions::default();
    let mut selection = users_insert_selection(preview.selection_revision);
    selection.scopes[0].operations.push(ChangeOperation::Update);
    let mut stale = selection.clone();
    stale.revision += 1;
    assert_validation(
        fixture
            .execution
            .generate_sql(&fixture.ctx, &preview.plan_id, stale, options.clone())
            .await
            .expect_err("stale review"),
        "selection revision is stale",
    );
    let statements = fixture
        .execution
        .generate_sql(
            &fixture.ctx,
            &preview.plan_id,
            selection.clone(),
            options.clone(),
        )
        .await
        .expect("real SQL preview");
    assert_eq!(statements.len(), 2);
    assert_eq!(pg.sql(PgFixture::TARGET, query), target_before);

    let request = SyncRunRequest {
        plan_id: preview.plan_id.clone(),
        selection,
        options,
        job_id: None,
    };
    let applied = fixture
        .execution
        .execute(&fixture.ctx, request.clone(), None)
        .await
        .expect("real apply");
    assert_eq!(applied.outcome, ExecutionOutcome::Committed);
    assert_eq!(applied.result.applied, 2);
    assert!(!applied.result.rolled_back);
    assert_eq!(pg.sql(PgFixture::SOURCE, query), source_before);
    assert_eq!(pg.sql(PgFixture::TARGET, query), target_expected);
    let replay = fixture
        .execution
        .execute(&fixture.ctx, request, None)
        .await
        .expect("existing receipt");
    assert_eq!(replay.outcome, ExecutionOutcome::Committed);
    assert_eq!(pg.sql(PgFixture::TARGET, query), target_expected);
    let page = fixture
        .runs
        .list(
            "org-1",
            datazen::history::MigrationRunFilter {
                operation: Some("dataSync".into()),
                status: None,
                profile_id: None,
                connection_id: None,
            },
            0,
            10,
        )
        .await
        .expect("history");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].committed_count, 2);
    assert_eq!(page.items[0].outcome, "committed");
    assert_eq!(pg.sql(PgFixture::SOURCE, query), source_before);
    assert_eq!(pg.sql(PgFixture::TARGET, query), target_expected);
}

#[tokio::test]
#[ignore = "requires a fresh disposable loopback PostgreSQL marker fixture"]
async fn real_postgres_inspection_keeps_automatic_unmapped_and_explicit_mapping_contracts() {
    use datazen::migration::data_sync::{
        filter::{SyncFilterLogic, SyncSourceFilter},
        model::ColumnMapping,
        TableMapping, TableMappingStatus,
    };
    use datazen_driver_api::filters::{FilterCondition, FilterOperator};
    use datazen_driver_api::Value;

    let pg = PgFixture::guarded();
    for database in [PgFixture::SOURCE, PgFixture::TARGET] {
        pg.sql(
            database,
            "CREATE TABLE public.users(id BIGINT PRIMARY KEY, name TEXT NOT NULL);
             INSERT INTO public.users VALUES (9007199254740993,'unchanged');
             CREATE SCHEMA decoy;
             CREATE TABLE decoy.hidden(id BIGINT PRIMARY KEY, name TEXT NOT NULL);
             INSERT INTO decoy.hidden VALUES (9007199254740994,'other namespace')",
        );
    }
    pg.sql(
        PgFixture::SOURCE,
        "CREATE TABLE public.legacy(id BIGINT PRIMARY KEY, name TEXT NOT NULL);
         INSERT INTO public.legacy VALUES (9007199254740995,'source');
         CREATE TABLE public.drift(id BIGINT PRIMARY KEY, payload TEXT NOT NULL);
         INSERT INTO public.drift VALUES (1,'source drift')",
    );
    pg.sql(
        PgFixture::TARGET,
        "CREATE TABLE public.modern(id BIGINT PRIMARY KEY, name TEXT NOT NULL);
         INSERT INTO public.modern VALUES (9007199254740996,'target');
         CREATE TABLE public.drift(id BIGINT PRIMARY KEY, payload BIGINT NOT NULL);
         INSERT INTO public.drift VALUES (1,42)",
    );

    let directory =
        FixtureDir(std::env::temp_dir().join(format!("dz-real-inspect-{}", uuid::Uuid::new_v4())));
    let registry = Arc::new(
        datazen::execution::runtime::driver_registry::DriverRegistry::with_factories(
            datazen_driver_postgres::factories(),
        )
        .expect("admit actual PostgreSQL factory"),
    );
    let fixture = execution_fixture_with(
        directory.0.clone(),
        registry,
        vec![
            pg.config("real source", PgFixture::SOURCE, true),
            pg.config("real target", PgFixture::TARGET, false),
        ],
    )
    .await;
    let source = fixture
        .open_session_at(
            &fixture.source_connection_id,
            PgFixture::SOURCE,
            Some("public"),
        )
        .await;
    let target = fixture
        .open_session_at(
            &fixture.target_connection_id,
            PgFixture::TARGET,
            Some("public"),
        )
        .await;
    let mut request = inspect_request(&source, &target);
    request.source_database = Some(PgFixture::SOURCE.into());
    request.target_database = Some(PgFixture::TARGET.into());
    request.source_schema = Some("public".into());
    request.target_schema = Some("public".into());

    let automatic = fixture
        .execution
        .inspect(&fixture.ctx, &request)
        .await
        .unwrap();
    for (left, right, status) in [
        ("users", "users", TableMappingStatus::Matched),
        ("legacy", "", TableMappingStatus::UnmappedSource),
        ("", "modern", TableMappingStatus::UnmappedTarget),
        ("drift", "drift", TableMappingStatus::Incompatible),
    ] {
        assert!(automatic.iter().any(|row| {
            row.source_table == left && row.target_table == right && row.status == status
        }));
    }
    assert!(!automatic
        .iter()
        .any(|row| { row.source_table == "hidden" || row.target_table == "hidden" }));

    let mut rename = TableMapping::mapped("legacy", "modern");
    rename.matching_columns.push(ColumnMapping {
        source_column: "id".into(),
        target_column: "id".into(),
    });
    let filter = SyncSourceFilter::new(
        vec![FilterCondition {
            column: "id".into(),
            operator: FilterOperator::Gte,
            value: Value::Integer(9007199254740995),
            connector: None,
        }],
        SyncFilterLogic::And,
    )
    .unwrap();
    rename.source_filter = Some(filter.clone());
    let mut disabled = TableMapping::mapped("users", "users");
    disabled.enabled = false;
    request.tables = Some(vec![
        disabled,
        rename,
        TableMapping::mapped("drift", "drift"),
        TableMapping::mapped("missing", "users"),
    ]);
    let explicit = fixture
        .execution
        .inspect(&fixture.ctx, &request)
        .await
        .unwrap();
    assert_eq!(
        explicit
            .iter()
            .map(|row| (
                row.source_table.as_str(),
                row.target_table.as_str(),
                row.status
            ))
            .collect::<Vec<_>>(),
        [
            ("users", "users", TableMappingStatus::Disabled),
            ("legacy", "modern", TableMappingStatus::Matched),
            ("drift", "drift", TableMappingStatus::Incompatible),
            ("missing", "users", TableMappingStatus::Incompatible),
        ]
    );
    assert_eq!(explicit[1].source_filter.as_ref(), Some(&filter));
    assert_eq!(explicit[1].columns, ["id", "name"]);
    assert_eq!(explicit[1].primary_keys, ["id"]);
    assert_eq!(
        explicit[3].incompatible_reason.as_deref(),
        Some("source table 'missing' not found")
    );

    for database in [PgFixture::SOURCE, PgFixture::TARGET] {
        assert_eq!(
            pg.sql(database, "SELECT id || '|' || name FROM public.users"),
            "9007199254740993|unchanged"
        );
        assert_eq!(
            pg.sql(database, "SELECT id || '|' || name FROM decoy.hidden"),
            "9007199254740994|other namespace"
        );
    }
    assert_eq!(
        pg.sql(
            PgFixture::SOURCE,
            "SELECT id || '|' || name FROM public.legacy"
        ),
        "9007199254740995|source"
    );
    assert_eq!(
        pg.sql(
            PgFixture::TARGET,
            "SELECT id || '|' || name FROM public.modern"
        ),
        "9007199254740996|target"
    );
    assert_eq!(
        pg.sql(
            PgFixture::SOURCE,
            "SELECT id || '|' || payload FROM public.drift"
        ),
        "1|source drift"
    );
    assert_eq!(
        pg.sql(
            PgFixture::TARGET,
            "SELECT id || '|' || payload FROM public.drift"
        ),
        "1|42"
    );
}
