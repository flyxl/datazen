use super::*;
use datazen_ui_api::native_sql_format::options_from_settings;
use serde_json::json;
use std::{
    fs, thread,
    time::{Duration, Instant},
};

fn deliver(
    formatter: &mut WorkflowFormatter,
    repository: &FileConnectionRepository,
    registry: &DriverRegistry,
    options: &SqlFormatOptions,
    generation: WorkflowFormatGeneration,
) -> WorkflowFormatDelivery {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(answer) = futures_executor::block_on(
            formatter.poll(repository, registry, options, generation),
        ) {
            return answer;
        }
        assert!(
            Instant::now() < until,
            "local Rust formatter did not deliver"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn saved_workflow_profile_resolves_distinct_rust_dialects_without_a_query_session() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("connections.json");
    let saved = |id, engine: &str| {
        let mut config = crate::store::test_support::sqlite_config(id, None);
        config.database_type = engine.into();
        // A synthetic legacy-credential fixture that must remain untouched.
        config.password = Some("synthetic pre-migration fixture".into());
        config
    };
    let before = serde_json::to_vec(&json!({"connections": [
        saved("profile-pg", "postgresql"), saved("profile-my", "mysql"),
        saved("profile-missing-driver", "unknown-workflow-test-driver"),
    ]}))
    .unwrap();
    fs::write(&path, &before).unwrap();
    let repository = FileConnectionRepository::open(&path).unwrap();
    let registry = DriverRegistry::with_factories(datazen_driver_bundle::factories()).unwrap();
    // There is no adapter, runtime connection or active Query in this test.
    let mut formatter = WorkflowFormatter::launch().unwrap();
    let pg = WorkflowFormatGeneration(1);
    let mysql = WorkflowFormatGeneration(2);
    let defaults = options_from_settings(&json!({})).unwrap();
    let pg_sql = "select $$a;b$$, $tag$a; b$tag$, '2'::integer from \"A;B\" where id=$1;";
    futures_executor::block_on(formatter.begin(
        &repository,
        &registry,
        &defaults,
        WorkflowFormatRequest {
            generation: pg,
            saved_profile_id: "profile-pg".into(),
            sql: pg_sql.into(),
        },
    ))
    .unwrap();
    assert!(futures_executor::block_on(formatter.poll(
        &repository,
        &registry,
        &defaults,
        mysql
    ))
    .is_none());
    formatter.cancel(mysql); // mismatched generation cannot dismiss Pg
    let reply = deliver(&mut formatter, &repository, &registry, &defaults, pg);
    assert_eq!(reply.generation, pg);
    assert_eq!(
        reply.result.unwrap(),
        "SELECT\n  $$a;b$$,\n  $tag$a; b$tag$,\n  '2'::integer\nFROM\n  \"A;B\"\nWHERE\n  id = $1;"
    );

    let tabbed = options_from_settings(&json!({"sqlFormatOptions": {
        "keywordCase": "lower", "indentStyle": "tab", "breakBeforeBooleanOperators": false,
        "linesBetweenQueries": 0,
    }}))
    .unwrap();
    let mysql_sql =
        "select `foo;bar`,`escaped``name` from `t` where a=1 and b=2; # keep;\nselect 7;";
    futures_executor::block_on(formatter.begin(
        &repository,
        &registry,
        &tabbed,
        WorkflowFormatRequest {
            generation: mysql,
            saved_profile_id: "profile-my".into(),
            sql: mysql_sql.into(),
        },
    ))
    .unwrap();
    let reply = deliver(&mut formatter, &repository, &registry, &tabbed, mysql);
    assert_eq!(reply.generation, mysql);
    assert_eq!(
        reply.result.unwrap(),
        "select\n\t`foo;bar`,\n\t`escaped``name`\nfrom\n\t`t`\nwhere\n\ta = 1 and\n\tb = 2;\n# keep;\nselect\n\t7;"
    );

    let superseded_options = WorkflowFormatGeneration(3);
    futures_executor::block_on(formatter.begin(
        &repository,
        &registry,
        &tabbed,
        WorkflowFormatRequest {
            generation: superseded_options,
            saved_profile_id: "profile-my".into(),
            sql: mysql_sql.into(),
        },
    ))
    .unwrap();
    assert_eq!(
        deliver(
            &mut formatter,
            &repository,
            &registry,
            &defaults,
            superseded_options
        )
        .result,
        Err(Error::Cancelled)
    );
    for (id, expected) in [
        ("missing", Error::Rejected),
        ("profile-missing-driver", Error::Unavailable),
    ] {
        assert_eq!(
            futures_executor::block_on(formatter.begin(
                &repository,
                &registry,
                &defaults,
                WorkflowFormatRequest {
                    generation: WorkflowFormatGeneration(4),
                    saved_profile_id: id.into(),
                    sql: "select 1;".into(),
                }
            )),
            Err(expected)
        );
    }
    assert_eq!(
        fs::read(&path).unwrap(),
        before,
        "metadata only: no legacy migration"
    );
    assert_eq!(
        fs::read_dir(folder.path()).unwrap().count(),
        1,
        "no key/write sidecar"
    );
}
