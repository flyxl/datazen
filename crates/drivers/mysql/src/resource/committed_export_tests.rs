use super::test_support::{budget_as_port, test_config, RecordingBudget};
use super::*;
use crate::resource_capabilities::mysql_capability_set;
use datazen_driver_api::{
    resource::IdentityScope, verified_table_read::VerifiedTableRead, QueryStreamEvent,
};
use sqlx::{Executor, Row};
use std::sync::atomic::AtomicBool;

#[tokio::test]
#[ignore = "requires fresh loopback marker DATAZEN_MYSQL_FIXTURE_CONFIG"]
async fn committed_export_job_proves_select_only_and_preserves_live_temp_and_transaction() {
    let fixture: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            std::env::var_os("DATAZEN_MYSQL_FIXTURE_CONFIG").expect("explicit disposable fixture"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(fixture["host"], "127.0.0.1");
    assert_eq!(fixture["database"], "datazen_e2e");
    let port = u16::try_from(fixture["port"].as_u64().unwrap()).unwrap();
    assert_ne!(port, 0);
    let user = fixture["user"].as_str().unwrap();
    let password = fixture["password"].as_str().unwrap();
    let client = std::path::Path::new(fixture["client"].as_str().unwrap());
    assert!(client.is_absolute() && client.is_file());
    let sql = |statement: &str| {
        let result = std::process::Command::new(client)
            .args([
                "--no-defaults",
                "--protocol=TCP",
                "--host=127.0.0.1",
                "--batch",
                "--skip-column-names",
            ])
            .arg(format!("--port={port}"))
            .arg(format!("--user={user}"))
            .args([
                "--database=datazen_e2e",
                "--connect-timeout=8",
                "-e",
                statement,
            ])
            .env("MYSQL_PWD", password)
            .output()
            .expect("isolated mysql client");
        assert!(result.status.success(), "disposable fixture SQL failed");
        String::from_utf8(result.stdout).unwrap().trim().to_owned()
    };
    assert_eq!(
        sql("SELECT marker FROM rune_e2e_fixture"),
        "datazen-rune-disposable"
    );
    assert!(!sql("SELECT VERSION()").to_lowercase().contains("mariadb"));
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let table = format!("m0_{suffix}");
    let side = format!("side_{suffix}");
    let reader = format!("r_{}", &suffix[..20]);
    let reader_password = uuid::Uuid::new_v4().simple().to_string();
    sql(&format!("CREATE TABLE `{table}`(payload TEXT, tenant VARCHAR(40) NOT NULL, item INTEGER NOT NULL, PRIMARY KEY(tenant,item)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4; INSERT INTO `{table}` VALUES ('base-a','shared',7),('base-b','shared',8); CREATE TABLE `{side}`(id INTEGER PRIMARY KEY) ENGINE=InnoDB; CREATE USER '{reader}'@'127.0.0.1' IDENTIFIED BY '{reader_password}'; GRANT SELECT ON datazen_e2e.`{table}` TO '{reader}'@'127.0.0.1';"));
    let snapshot = || {
        sql(&format!(
            "SELECT payload,tenant,item FROM `{table}` ORDER BY item"
        ))
    };
    let before = snapshot();
    let mut admin = test_config();
    admin.id = "actual-mysql-committed-fixture".into();
    admin.port = Some(port);
    admin.database = Some("datazen_e2e".into());
    admin.username = Some(user.into());
    admin.password = Some(password.into());
    let mut select_only = admin.clone();
    select_only.id = "actual-mysql-select-only".into();
    select_only.username = Some(reader.clone());
    select_only.password = Some(reader_password);
    select_only.read_only = true;

    let driver = Arc::new(MysqlDriver::new(false));
    let provider = MysqlResourceProvider::new(driver.clone(), "mysql", mysql_capability_set(true))
        .with_committed_reader(driver.clone());
    let committed = provider
        .committed_snapshot_export_port()
        .expect("actual dedicated capability explicitly advertised");
    let budget = RecordingBudget::new();
    let charged = budget_as_port(&budget);
    let namespace = NamespaceTarget::empty().with_database("datazen_e2e".to_owned());

    for (config, has_live_temp) in [(&select_only, false), (&admin, true)] {
        let live = driver
            .connect_fixed_session(config)
            .await
            .expect("live fixture handle");
        if has_live_temp {
            driver.execute(&live, &format!("CREATE TEMPORARY TABLE `{table}`(payload TEXT, tenant VARCHAR(40) NOT NULL, item INTEGER NOT NULL, PRIMARY KEY(tenant,item)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4")).await.unwrap();
            driver
                .execute(
                    &live,
                    &format!(
                        "INSERT INTO `{table}` VALUES ('temp-a','shared',7),('temp-b','shared',8)"
                    ),
                )
                .await
                .unwrap();
            driver.execute(&live, "START TRANSACTION").await.unwrap();
            driver
                .execute(&live, &format!("INSERT INTO `{side}` VALUES (99)"))
                .await
                .unwrap();
            assert_eq!(sql(&format!("SELECT COUNT(*) FROM `{side}`")), "0");
        }
        if !has_live_temp {
            driver
                .execute(
                    &live,
                    "SET TRANSACTION ISOLATION LEVEL READ COMMITTED, READ ONLY",
                )
                .await
                .unwrap();
        }
        let identity = driver
            .observe_committed_export_identity(&live)
            .await
            .expect("actual live server/principal");
        let request = AcquireResourceRequest {
            connection_config: (*config).clone(),
            target: namespace.clone(),
            scope: datazen_driver_api::resource::ResourceScope {
                purpose: ResourcePurpose::ExportJob,
                max_physical_connections: 1,
                holds_open_transaction: false,
                pin_for_streaming: true,
            },
            identity_scope: IdentityScope::default(),
            baseline: Baseline::new(vec![]),
        };
        let descriptor = provider
            .describe_resource(&DescribeResourceRequest {
                connection_config: (*config).clone(),
                target: namespace.clone(),
                purpose: ResourcePurpose::ExportJob,
                identity_scope: IdentityScope::default(),
            })
            .await
            .unwrap();
        assert!(matches!(
            descriptor.session_continuity,
            SessionContinuity::Leased
        ));
        let ordinary = provider.acquire_resource(&request, &charged).await.unwrap();
        assert!(provider.connection_handle(&ordinary).is_ok());
        assert!(committed
            .committed_export_schema(
                &ordinary,
                &identity,
                &table,
                SqlTarget::new(Some("datazen_e2e"), None)
            )
            .await
            .is_err());
        assert!(matches!(
            provider.close_resource(&ordinary).await,
            Ok(CloseDisposition::Closed)
        ));
        let mut invalid = request.clone();
        invalid.scope.max_physical_connections = 2;
        assert!(committed
            .acquire_committed_export_resource(&invalid, &charged)
            .await
            .is_err());
        let owned = committed
            .acquire_committed_export_resource(&request, &charged)
            .await
            .expect("one charged fresh dedicated export resource");
        assert!(
            provider.connection_handle(&owned).is_err(),
            "job-only connection is never borrowed for user SQL"
        );
        assert!(
            provider.observe_session(&owned).await.is_err(),
            "ordinary session interface unavailable"
        );
        let target = SqlTarget::new(Some("datazen_e2e"), None);
        let schema = committed
            .committed_export_schema(&owned, &identity, &table, target)
            .await
            .unwrap();
        assert_eq!(schema.schema.primary_keys, ["tenant", "item"]);
        let columns = ["payload".into(), "tenant".into(), "item".into()];
        let statement = format!(
            "SELECT `payload`, `tenant`, `item` FROM {}",
            schema.relation_sql
        );
        let events = Arc::new(Mutex::new(Vec::<QueryStreamEvent>::new()));
        let output = events.clone();
        let cancelled = AtomicBool::new(false);
        for suffix in [" WHERE 1 = 0", " LIMIT 1", " ORDER BY `item`"] {
            let altered = format!("{statement}{suffix}");
            let no_events: datazen_driver_api::QueryStreamCallback = Arc::new(|_| {
                panic!(
                    "a committed full-table export cannot emit a filtered/limited/sorted stream"
                );
            });
            assert!(committed
                .stream_committed_export(
                    &owned,
                    &identity,
                    VerifiedTableRead {
                        target,
                        sql: &altered,
                        projected_columns: &columns,
                        expected_schema: &schema.schema,
                        cancelled: &cancelled,
                        require_complete_key_domain: false,
                    },
                    no_events,
                )
                .await
                .is_err());
        }
        let partial_columns = ["payload".into(), "item".into()];
        let partial_sql = format!("SELECT `payload`, `item` FROM {}", schema.relation_sql);
        assert!(committed
            .stream_committed_export(
                &owned,
                &identity,
                VerifiedTableRead {
                    target,
                    sql: &partial_sql,
                    projected_columns: &partial_columns,
                    expected_schema: &schema.schema,
                    cancelled: &cancelled,
                    require_complete_key_domain: false,
                },
                Arc::new(|_| panic!("partial primary key must refuse before every event")),
            )
            .await
            .is_err());
        committed
            .stream_committed_export(
                &owned,
                &identity,
                VerifiedTableRead {
                    target,
                    sql: &statement,
                    projected_columns: &columns,
                    expected_schema: &schema.schema,
                    cancelled: &cancelled,
                    require_complete_key_domain: false,
                },
                Arc::new(move |event| lock(&output).push(event)),
            )
            .await
            .expect("verified fresh persistent committed physical rows");
        let events = lock(&events);
        let mut rows = events
            .iter()
            .filter_map(|event| match event {
                QueryStreamEvent::Rows { rows, .. } => Some(rows),
                _ => None,
            })
            .flatten()
            .cloned()
            .collect::<Vec<_>>();
        rows.sort_by_key(|row| match row.get(2) {
            Some(Some(Value::Integer(item))) => *item,
            _ => panic!("the exact item key is required"),
        });
        assert_eq!(
            rows,
            vec![
                vec![
                    Some(Value::String("base-a".into())),
                    Some(Value::String("shared".into())),
                    Some(Value::Integer(7))
                ],
                vec![
                    Some(Value::String("base-b".into())),
                    Some(Value::String("shared".into())),
                    Some(Value::Integer(8))
                ],
            ]
        );
        assert!(matches!(events.last(), Some(QueryStreamEvent::Done { .. })));
        drop(events);
        if has_live_temp {
            driver
                .execute(&live, &format!("DELETE FROM `{table}`"))
                .await
                .unwrap();
            driver
                .execute(
                    &live,
                    &format!(
                        "INSERT INTO `{table}` VALUES ('base-a','shared',7),('base-b','shared',8)"
                    ),
                )
                .await
                .unwrap();
            let same_shape_same_values = driver
                .query(
                    &live,
                    &format!("SELECT payload FROM `{table}` ORDER BY item"),
                )
                .await
                .unwrap()
                .rows;
            assert_eq!(
                same_shape_same_values,
                vec![
                    vec![Some(Value::String("base-a".into()))],
                    vec![Some(Value::String("base-b".into()))]
                ]
            );
            let callback: datazen_driver_api::QueryStreamCallback =
                Arc::new(|_| panic!("loaded committed source must refuse before events"));
            assert!(
                committed
                    .stream_committed_export(
                        &owned,
                        &identity,
                        VerifiedTableRead {
                            target,
                            sql: &statement,
                            projected_columns: &columns,
                            expected_schema: &schema.schema,
                            cancelled: &cancelled,
                            require_complete_key_domain: true,
                        },
                        callback
                    )
                    .await
                    .is_err(),
                "identical TEMP values do not prove original loaded physical provenance"
            );
            assert_eq!(sql(&format!("SELECT COUNT(*) FROM `{side}`")), "0");
            driver
                .execute(&live, &format!("DELETE FROM `{table}`"))
                .await
                .unwrap();
            driver
                .execute(
                    &live,
                    &format!(
                        "INSERT INTO `{table}` VALUES ('temp-a','shared',7),('temp-b','shared',8)"
                    ),
                )
                .await
                .unwrap();
        }
        assert!(matches!(
            provider.close_resource(&owned).await,
            Ok(CloseDisposition::Closed)
        ));
        assert!(matches!(
            provider.close_resource(&owned).await,
            Ok(CloseDisposition::Closed)
        ));
        assert_eq!(budget.granted().len(), budget.released());
        assert_eq!(snapshot(), before);
        if has_live_temp {
            let live_rows = driver
                .query(
                    &live,
                    &format!("SELECT payload FROM `{table}` ORDER BY item"),
                )
                .await
                .unwrap()
                .rows;
            assert!(live_rows.iter().all(|row| matches!(row.first(), Some(Some(Value::String(text))) if text.starts_with("temp-"))));
            assert_eq!(
                sql(&format!("SELECT COUNT(*) FROM `{side}`")),
                "0",
                "export must never commit live work"
            );
            driver.execute(&live, "ROLLBACK").await.unwrap();
            assert_eq!(sql(&format!("SELECT COUNT(*) FROM `{side}`")), "0");
            driver
                .execute(&live, &format!("DROP TEMPORARY TABLE `{table}`"))
                .await
                .unwrap();
        }
        if !has_live_temp {
            driver
                .execute(
                    &live,
                    "START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY",
                )
                .await
                .unwrap();
            {
                let mut connection = crate::session_connection::for_session(driver.as_ref(), &live)
                    .await
                    .unwrap();
                assert!(connection.is_pinned());
                let warnings = (&mut *connection).fetch_all("SHOW WARNINGS").await.unwrap();
                assert!(warnings.iter().any(|row| row.try_get::<u64, _>(1).ok() == Some(138)),
                    "pending live READ COMMITTED must survive; the server still warns that consistent snapshot was ignored");
            }
            driver.execute(&live, "ROLLBACK").await.unwrap();
        }
        driver.disconnect(live).await.unwrap();
    }
    assert_eq!(budget.granted(), vec![1, 1, 1, 1]);
    assert_eq!(budget.released(), 4);
    assert_eq!(snapshot(), before);
    sql(&format!(
        "DROP TABLE `{table}`, `{side}`; DROP USER '{reader}'@'127.0.0.1';"
    ));
}
