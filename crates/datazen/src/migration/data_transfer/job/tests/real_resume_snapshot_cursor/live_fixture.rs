use super::*;

pub(in crate::migration::data_transfer::job::tests) struct LiveFixture {
    pub driver: Arc<dyn DatabaseDriver>,
    pub source: ConnectionHandle,
    pub target: ConnectionHandle,
    pub observer: ConnectionHandle,
    pub database: String,
    pub schema: Option<String>,
    pub source_connection_id: String,
    pub target_connection_id: String,
    pub kind: String,
    pub service_key: String,
}

impl LiveFixture {
    pub(in crate::migration::data_transfer::job::tests) async fn open(
        driver: Arc<dyn DatabaseDriver>,
        prefix: &str,
        schema: Option<&str>,
        marker: &str,
    ) -> Self {
        let kind = driver.driver_type();
        let source_config = config(prefix, &kind, "recovery-source");
        let target_config = config(prefix, &kind, "recovery-target");
        let observer_config = config(prefix, &kind, "recovery-observer");
        let database = source_config.database.clone().unwrap();
        let service_key = format!(
            "{}:{}:{}",
            source_config.host.as_deref().unwrap(),
            source_config.port.unwrap(),
            database
        );

        let source = driver.connect(&source_config).await.unwrap();
        let target = driver.connect(&target_config).await.unwrap();
        let observer = driver.connect(&observer_config).await.unwrap();
        let identity_sql = if kind == "mysql" {
            "SELECT CONNECTION_ID()"
        } else {
            "SELECT pg_backend_pid()"
        };
        let mut physical = Vec::new();
        for handle in [&source, &target, &observer] {
            assert_eq!(
                driver
                    .query(handle, "SELECT marker FROM rune_e2e_fixture")
                    .await
                    .unwrap()
                    .rows,
                vec![vec![Some(Value::String(marker.into()))]],
                "only the disposable marked fixture may be used"
            );
            let identity = driver.query(handle, identity_sql).await.unwrap().rows;
            assert!(
                !identity.is_empty() && !physical.contains(&identity),
                "independent actual database sessions"
            );
            physical.push(identity);
        }
        Self {
            driver,
            source,
            target,
            observer,
            database,
            schema: schema.map(str::to_owned),
            source_connection_id: source_config.id,
            target_connection_id: target_config.id,
            kind,
            service_key,
        }
    }

    pub(in crate::migration::data_transfer::job::tests) fn table_ref(&self, name: &str) -> String {
        assert!(
            name.starts_with("dz_transfer_")
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        );
        quote_ident_sql(name, self.driver.quote_char())
    }

    pub(in crate::migration::data_transfer::job::tests) async fn create(
        &self,
        name: &str,
        seed: bool,
    ) {
        let table = self.table_ref(name);
        let engine = if self.kind == "mysql" {
            " ENGINE=InnoDB"
        } else {
            ""
        };
        self.driver
            .execute(
                &self.observer,
                &format!(
                    "CREATE TABLE {table}(id INT PRIMARY KEY, name VARCHAR(32) NOT NULL){engine}"
                ),
            )
            .await
            .unwrap();
        if seed {
            self.driver.execute(&self.observer,&format!("INSERT INTO {table} VALUES (1,'v1'),(2,'v2'),(3,'v3'),(4,'v4'),(5,'v5'),(6,'v6')")).await.unwrap();
        }
    }

    pub(in crate::migration::data_transfer::job::tests) async fn metadata(
        &self,
        handle: &ConnectionHandle,
        name: &str,
    ) -> TableSchema {
        let schema = self
            .driver
            .get_table_schema(handle, name, &self.database, self.schema.as_deref())
            .await
            .unwrap();
        assert_eq!(
            schema.table_options.supports_consistent_snapshot,
            Some(true)
        );
        assert_eq!(
            resumable_primary_key(&schema, None, &self.kind).unwrap(),
            vec!["id".to_owned()]
        );
        schema
    }

    pub(in crate::migration::data_transfer::job::tests) fn job(
        &self,
        pairs: &[(&str, &str)],
    ) -> (TransferJob, Vec<TableInspectResult>) {
        let mut job = job_for_pipeline(2);
        job.source = Endpoint {
            db_session_id: self.source.id.clone(),
            database: self.database.clone(),
            schema: self.schema.clone(),
        };
        job.target = Some(Endpoint {
            db_session_id: self.target.id.clone(),
            database: self.database.clone(),
            schema: self.schema.clone(),
        });
        job.options.stop_on_error = false;
        let original = job.tables[0].clone();
        let mut inspected = Vec::new();
        job.tables = pairs
            .iter()
            .map(|(source, target)| {
                let mut mapping = original.clone();
                mapping.source_table = (*source).into();
                mapping.target_table = (*target).into();
                let mut table = inspected_for(&["id", "name"]);
                table.source_table = (*source).into();
                table.target_table = (*target).into();
                inspected.push(table);
                mapping
            })
            .collect();
        (job, inspected)
    }

    pub(in crate::migration::data_transfer::job::tests) async fn read(
        &self,
        name: &str,
    ) -> Vec<Vec<Option<Value>>> {
        self.driver
            .query(
                &self.observer,
                &format!("SELECT id, name FROM {} ORDER BY id", self.table_ref(name)),
            )
            .await
            .unwrap()
            .rows
    }

    pub(in crate::migration::data_transfer::job::tests) async fn drop_table(&self, name: &str) {
        self.driver
            .execute(
                &self.observer,
                &format!("DROP TABLE {}", self.table_ref(name)),
            )
            .await
            .unwrap();
    }

    pub(in crate::migration::data_transfer::job::tests) async fn close(self) {
        self.driver.disconnect(self.source).await.unwrap();
        self.driver.disconnect(self.target).await.unwrap();
        self.driver.disconnect(self.observer).await.unwrap();
    }
}

pub(in crate::migration::data_transfer::job::tests) fn rows(count: i64) -> Vec<Vec<Option<Value>>> {
    (1..=count)
        .map(|id| {
            vec![
                Some(Value::Integer(id)),
                Some(Value::String(format!("v{id}"))),
            ]
        })
        .collect()
}
