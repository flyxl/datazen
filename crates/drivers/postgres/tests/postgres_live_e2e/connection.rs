use super::Fixture;
use datazen_driver_api::{DatabaseDriver, DriverError, SslMode, Value};
use datazen_driver_postgres::PostgresDriver;

#[tokio::test]
async fn verified_tls_authentication_and_connection_failures_are_real_postgres_outcomes() {
    let mut fixture = Fixture::open().await;
    assert!(
        std::env::var_os("PGSSLROOTCERT").is_some(),
        "live gate TLS CA required"
    );
    let version: String = sqlx::query_scalar("SELECT version()")
        .fetch_one(&mut fixture.oracle)
        .await
        .expect("independent PostgreSQL version");
    let driver = PostgresDriver::new();
    for (mode, tls) in [
        (SslMode::Disable, false),
        (SslMode::Prefer, true),
        (SslMode::Require, true),
        (SslMode::VerifyCa, true),
        (SslMode::VerifyFull, true),
    ] {
        let mut config = fixture.config.clone();
        config.ssl_mode = mode;
        let info = driver
            .test_connection(&config)
            .await
            .expect("actual server probe");
        assert_eq!(info.server_version, version);
        assert_eq!(info.server_type, "PostgreSQL");
        let handle = driver
            .connect(&config)
            .await
            .expect("actual driver session");
        let remote = driver.query(&handle,
            "SELECT ssl, current_database()::text FROM pg_stat_ssl WHERE pid = pg_backend_pid()")
            .await.expect("server-side transport observation");
        assert_eq!(
            remote.rows,
            vec![vec![
                Some(Value::Bool(tls)),
                config.database.clone().map(Value::String)
            ]]
        );
        driver
            .disconnect(handle)
            .await
            .expect("disconnect real session");
    }

    // The same TCP endpoint can open an encrypted Require session but not
    // by DNS name with VerifyFull: the local certificate has only an IP SAN.
    let mut comparator = fixture.config.clone();
    comparator.host = Some("localhost".into());
    comparator.ssl_mode = SslMode::Require;
    driver
        .test_connection(&comparator)
        .await
        .expect("the alternate hostname reaches the same TLS server");
    comparator.ssl_mode = SslMode::VerifyFull;
    assert!(
        matches!(
            driver.test_connection(&comparator).await,
            Err(DriverError::ConnectionFailed(_))
        ),
        "host mismatch must fail closed"
    );

    let mut wrong_password = fixture.config.clone();
    wrong_password.password = Some(uuid::Uuid::new_v4().to_string());
    wrong_password.ssl_mode = SslMode::VerifyFull;
    assert!(
        matches!(
            driver.connect(&wrong_password).await,
            Err(DriverError::ConnectionFailed(_))
        ),
        "real SCRAM rejects incorrect credentials"
    );
    let mut absent_database = fixture.config.clone();
    absent_database.database = Some(format!("absent_{}", uuid::Uuid::new_v4().simple()));
    assert!(
        matches!(
            driver.test_connection(&absent_database).await,
            Err(DriverError::ConnectionFailed(_))
        ),
        "the real server has no selected database"
    );
    // A failed probe must not strand or change the independently connected server.
    assert_eq!(
        sqlx::query_scalar::<_, i32>("SELECT 7")
            .fetch_one(&mut fixture.oracle)
            .await
            .unwrap(),
        7
    );
}

#[tokio::test]
async fn database_catalog_only_lists_databases_the_current_role_can_open() {
    let mut fixture = Fixture::open().await;
    let role = format!("dz_catalog_{}", uuid::Uuid::new_v4().simple());
    let denied_database = format!("dz_fixture_denied_{}", uuid::Uuid::new_v4().simple());
    let disabled_database = format!("dz_fixture_disabled_{}", uuid::Uuid::new_v4().simple());
    let password = uuid::Uuid::new_v4().simple().to_string();
    let current_database = fixture.config.database.clone().expect("fixture database");

    let result: Result<(), String> = async {
        sqlx::query(&format!("CREATE ROLE {role} LOGIN PASSWORD '{password}'"))
            .execute(&mut fixture.oracle)
            .await
            .map_err(|_| "could not create the temporary catalog role")?;
        sqlx::query(&format!("CREATE DATABASE {denied_database}"))
            .execute(&mut fixture.oracle)
            .await
            .map_err(|_| "could not create the temporary restricted database")?;
        sqlx::query(&format!(
            "CREATE DATABASE {disabled_database} WITH ALLOW_CONNECTIONS = false"
        ))
        .execute(&mut fixture.oracle)
        .await
        .map_err(|_| "could not create the temporary disabled database")?;
        sqlx::query(&format!(
            "REVOKE CONNECT ON DATABASE {denied_database} FROM PUBLIC"
        ))
        .execute(&mut fixture.oracle)
        .await
        .map_err(|_| "could not restrict the temporary database")?;
        sqlx::query(&format!(
            "GRANT CONNECT ON DATABASE {current_database} TO {role}"
        ))
        .execute(&mut fixture.oracle)
        .await
        .map_err(|_| "could not grant access to the fixture database")?;

        let driver = PostgresDriver::new();
        let owner = driver
            .connect(&fixture.config)
            .await
            .map_err(|_| "could not open the fixture administrator session")?;
        let owner_databases = driver.get_databases(&owner).await;
        let owner_closed = driver.disconnect(owner).await;
        let owner_databases =
            owner_databases.map_err(|_| "administrator database catalog query failed")?;
        owner_closed.map_err(|_| "could not close the administrator session")?;
        if !owner_databases.contains(&denied_database)
            || owner_databases.contains(&disabled_database)
        {
            return Err("administrator database catalog did not reflect fixture targets".into());
        }

        let mut account = fixture.config.clone();
        account.id = uuid::Uuid::new_v4().to_string();
        account.username = Some(role.clone());
        account.password = Some(password);
        let limited = driver
            .connect(&account)
            .await
            .map_err(|_| "could not open the temporary limited role session")?;
        let visible_databases = driver.get_databases(&limited).await;
        let limited_closed = driver.disconnect(limited).await;
        let visible_databases =
            visible_databases.map_err(|_| "limited role database catalog query failed")?;
        limited_closed.map_err(|_| "could not close the limited role session")?;
        if !visible_databases.contains(&current_database) {
            return Err("limited role catalog omitted its connected database".into());
        }
        if visible_databases.contains(&denied_database)
            || visible_databases.contains(&disabled_database)
        {
            return Err("limited role catalog included an unopenable database".into());
        }
        Ok(())
    }
    .await;

    let cleanup: Result<(), String> = async {
        sqlx::query(&format!("DROP DATABASE IF EXISTS {disabled_database}"))
            .execute(&mut fixture.oracle)
            .await
            .map_err(|_| "could not drop the temporary disabled database")?;
        sqlx::query(&format!("DROP DATABASE IF EXISTS {denied_database}"))
            .execute(&mut fixture.oracle)
            .await
            .map_err(|_| "could not drop the temporary restricted database")?;
        sqlx::query(&format!(
            "REVOKE CONNECT ON DATABASE {current_database} FROM {role}"
        ))
        .execute(&mut fixture.oracle)
        .await
        .map_err(|_| "could not revoke temporary database access")?;
        sqlx::query(&format!("DROP ROLE IF EXISTS {role}"))
            .execute(&mut fixture.oracle)
            .await
            .map_err(|_| "could not drop the temporary catalog role")?;
        Ok(())
    }
    .await;

    cleanup.unwrap_or_else(|error| panic!("catalog fixture cleanup failed: {error}"));
    result.unwrap_or_else(|error| panic!("database catalog permission check failed: {error}"));
}
