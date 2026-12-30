//! Workspace operations against the in-memory state.
use super::*;

impl WorkspaceApi for MemoryWorkspace {
    fn connections(&self) -> &[ConnectionProfile] {
        &self.connections
    }

    fn catalog(&self) -> Catalog {
        let Some(session) = &self.session else {
            return Catalog {
                databases: Vec::new(),
            };
        };
        let mut schemas: Vec<(String, Vec<String>)> = Vec::new();
        for (name, stored) in &self.tables {
            if !session.tables.contains(name) {
                continue;
            }
            match schemas
                .iter_mut()
                .find(|(schema, _)| *schema == stored.schema)
            {
                Some(existing) => existing.1.push(name.clone()),
                None => schemas.push((stored.schema.clone(), vec![name.clone()])),
            }
        }
        let databases = vec![DatabaseNode {
            name: session.connection_id.clone(),
            schemas: schemas
                .into_iter()
                .map(|(name, tables)| SchemaNode {
                    name,
                    tables,
                    views: Vec::new(),
                })
                .collect(),
        }];
        Catalog { databases }
    }

    fn session(&self) -> Option<&Session> {
        self.session.as_ref()
    }

    fn table_ddl(&self, table: &str) -> Result<String, String> {
        let stored = self
            .tables
            .iter()
            .find(|(name, _)| name == table)
            .ok_or_else(|| format!("unknown table {table}"))?;
        if stored.1.schema == "analytics" {
            // The memory port cannot introspect the external analytics schema.
            return Ok(String::new());
        }
        // (table_ddl continues below; the analytics branch is shared with columns)
        let lines: Vec<String> = stored
            .1
            .columns
            .iter()
            .map(|column| format!("  {column} text"))
            .collect();
        Ok(format!("CREATE TABLE {table} (\n{}\n);", lines.join(",\n")))
    }

    fn table_indexes(&self, table: &str) -> Result<Vec<IndexSpec>, String> {
        let stored = self
            .tables
            .iter()
            .find(|(name, _)| name == table)
            .ok_or_else(|| format!("unknown table {table}"))?;
        Ok(match table {
            "customers" => vec![
                IndexSpec {
                    name: "customers_pkey".into(),
                    columns: vec!["id".into()],
                    unique: true,
                    index_type: None,
                    primary: Some(true),
                },
                IndexSpec {
                    name: "customers_name_city_idx".into(),
                    columns: vec!["name".into(), "city".into()],
                    unique: false,
                    index_type: None,
                    primary: Some(false),
                },
            ],
            "orders" => vec![IndexSpec {
                name: "orders_name_idx".into(),
                columns: vec!["name".into()],
                unique: false,
                index_type: None,
                primary: Some(false),
            }],
            "catalog" => vec![IndexSpec {
                name: "catalog_c0_c1_idx".into(),
                columns: vec!["c0".into(), "c1".into()],
                unique: false,
                index_type: None,
                primary: Some(false),
            }],
            _ => Vec::new(),
        })
    }

    fn table_foreign_keys(&self, table: &str) -> Result<Vec<ForeignKeySpec>, String> {
        let stored = self
            .tables
            .iter()
            .find(|(name, _)| name == table)
            .ok_or_else(|| format!("unknown table {table}"))?;
        let _ = stored;
        Ok(match table {
            "orders" => vec![ForeignKeySpec {
                name: "orders_customer_fk".into(),
                columns: vec!["id".into(), "name".into()],
                target_table: "customers".into(),
                target_columns: vec!["id".into(), "name".into()],
            }],
            "customers" => vec![ForeignKeySpec {
                name: "customers_orders_fk".into(),
                columns: vec!["orders".into()],
                target_table: "orders".into(),
                target_columns: vec!["id".into()],
            }],
            _ => Vec::new(),
        })
    }

    fn snippets(&self) -> Vec<Snippet> {
        self.snippets.clone()
    }

    fn save_snippet(&mut self, name: &str, sql: &str) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("snippet name is required".into());
        }
        if self.snippets.iter().any(|snippet| snippet.name == name) {
            return Err(format!("a snippet named {name} already exists"));
        }
        self.snippets.push(Snippet {
            name: name.to_owned(),
            sql: sql.to_owned(),
            metadata: None,
        });
        Ok(())
    }

    fn update_snippet(&mut self, name: &str, sql: &str) -> Result<(), String> {
        match self
            .snippets
            .iter_mut()
            .find(|snippet| snippet.name == name)
        {
            Some(snippet) => {
                snippet.sql = sql.to_owned();
                Ok(())
            }
            None => Err(format!("no snippet named {name}")),
        }
    }

    fn delete_snippet(&mut self, name: &str) -> Result<(), String> {
        let before = self.snippets.len();
        self.snippets.retain(|snippet| snippet.name != name);
        if self.snippets.len() == before {
            return Err(format!("no snippet named {name}"));
        }
        Ok(())
    }

    fn start_export(&mut self, format: &str, range: &str) -> Result<u64, String> {
        if range.trim().is_empty() {
            return Err("a range is required before an export can start".into());
        }
        if !matches!(format, "csv" | "json" | "sql" | "broken") {
            return Err(format!("unknown export format {format}"));
        }
        Ok(self.queue_job(
            format.to_owned(),
            range.to_owned(),
            format!("exporting {format} of {range}"),
            None,
        ))
    }

    fn job_progress(&mut self, job: u64) -> Option<ProgressSnapshot> {
        let entry = self.jobs.iter_mut().find(|running| running.job == job)?;
        let snapshot = |status: &str, percent: u32, entry: &MemoryJob| ProgressSnapshot {
            job,
            status: status.to_owned(),
            percent,
            log: entry.log.clone(),
            backup_progress: None,
        };
        if entry.stopped {
            return Some(snapshot("stopped", 100, entry));
        }
        entry.reads += 1;
        match entry.reads {
            1 => Some(snapshot("running", 0, entry)),
            2 => {
                entry.log.push("halfway".into());
                Some(snapshot("running", 50, entry))
            }
            _ => {
                let failed = entry.format == "broken"
                    || entry.range == "no-such-table"
                    || entry.fail_line.is_some();
                if entry.reads == 3 {
                    // The terminal line lands once, on the transition.
                    if entry.format == "broken" {
                        entry.log.push("the port cannot write broken files".into());
                    } else if entry.range == "no-such-table" {
                        entry.log.push("no such table no-such-table".into());
                    } else if let Some(line) = &entry.fail_line {
                        entry.log.push(line.clone());
                    } else {
                        entry.log.push("done".into());
                    }
                }
                Some(snapshot(
                    if failed { "failed" } else { "completed" },
                    100,
                    entry,
                ))
            }
        }
    }

    fn sync_endpoints(&mut self, source: &str, target: &str) -> Result<(), String> {
        for endpoint in [source, target] {
            if !self
                .connections
                .iter()
                .any(|profile| profile.id == endpoint)
            {
                return Err(format!("unknown connection {endpoint}"));
            }
        }
        if source == target {
            return Err("both ends are the same connection".into());
        }
        Ok(())
    }

    fn sync_preview(&mut self, source: &str, table: &str) -> Result<TablePage, String> {
        if !self.connections.iter().any(|profile| profile.id == source) {
            return Err(format!("unknown connection {source}"));
        }
        if !self
            .connection_tables(source)
            .iter()
            .any(|name| name == table)
        {
            return Err(format!("{source} cannot see {table}"));
        }
        let stored = self
            .tables
            .iter()
            .find(|(name, _)| name == table)
            .ok_or_else(|| format!("unknown table {table}"))?;
        let mut page = Self::result_page(stored.1.columns.clone(), stored.1.rows.clone());
        page.table = format!("sync preview: {table}");
        page.read_only = Some("sync preview".into());
        Ok(page)
    }

    fn run_sync(&mut self, source: &str, target: &str, tables: &[String]) -> Result<u64, String> {
        self.sync_endpoints(source, target)?;
        if tables.is_empty() {
            return Err("no tables selected".into());
        }
        Ok(self.queue_job(
            "sync".into(),
            format!("{} tables", tables.len()),
            format!("syncing {source} into {target}"),
            None,
        ))
    }

    fn compare_objects(&self, source: &str, target: &str) -> Result<Vec<CompareObject>, String> {
        for endpoint in [source, target] {
            if !self
                .connections
                .iter()
                .any(|profile| profile.id == endpoint)
            {
                return Err(format!("unknown connection {endpoint}"));
            }
        }
        let target_tables = self.connection_tables(target);
        Ok(self
            .connection_tables(source)
            .into_iter()
            .map(|name| CompareObject {
                present_on_target: target_tables.contains(&name),
                name,
            })
            .collect())
    }

    fn run_compare_plan(&mut self, plan: &str) -> Result<u64, String> {
        if plan.trim().is_empty() {
            return Err("nothing to apply".into());
        }
        let fails = plan.contains("CREATE TABLE catalog");
        Ok(self.queue_job(
            "compare".into(),
            "the compare plan".into(),
            "applying the plan".into(),
            fails.then(|| "the replica cannot create analytics tables".to_owned()),
        ))
    }

    fn dashboard_widgets(&self) -> Vec<DashboardWidget> {
        self.widgets.clone()
    }

    fn save_dashboard_widget(&mut self, title: &str, query: &str) -> Result<u64, String> {
        if title.trim().is_empty() {
            return Err("a widget needs a title".into());
        }
        let id = self.widgets.last().map(|widget| widget.id + 1).unwrap_or(1);
        self.widgets.push(DashboardWidget {
            id,
            title: title.trim().to_owned(),
            kind: "bar".into(),
        });
        let _ = query;
        Ok(id)
    }

    fn workflows(&self) -> Vec<Workflow> {
        let mut workflows = self.workflows.clone();
        workflows.sort_by(|a, b| a.name.cmp(&b.name));
        workflows
    }

    fn run_workflow(&mut self, name: &str) -> Result<Vec<WorkflowStepResult>, String> {
        let flow = self
            .workflows
            .iter()
            .find(|flow| flow.name == name)
            .ok_or_else(|| format!("no workflow {name}"))?;
        Ok(flow
            .steps
            .iter()
            .map(|step| {
                if step.contains("apply") {
                    WorkflowStepResult {
                        step: step.clone(),
                        ok: false,
                        summary: "the replica refused the plan".into(),
                    }
                } else {
                    WorkflowStepResult {
                        step: step.clone(),
                        ok: true,
                        summary: "ok: 12 rows".into(),
                    }
                }
            })
            .collect())
    }

    fn save_workflow(&mut self, name: &str, steps: &[String]) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("a workflow needs a name".into());
        }
        let name = name.trim();
        match self.workflows.iter_mut().find(|flow| flow.name == name) {
            Some(existing) => existing.steps = steps.to_vec(),
            None => self.workflows.push(Workflow {
                name: name.to_owned(),
                steps: steps.to_vec(),
            }),
        }
        Ok(())
    }

    fn widget_bars(&self, id: u64) -> Result<Vec<(String, u32)>, String> {
        if !self.widgets.iter().any(|widget| widget.id == id) {
            return Err(format!("no widget {id}"));
        }
        // The memory port's demo series: a zero and a maximum, both visible.
        Ok(vec![
            ("mon".into(), 0),
            ("tue".into(), 3),
            ("wed".into(), 7),
            ("thu".into(), 12),
        ])
    }

    fn run_transfer(&mut self, pairs: &[(String, String)]) -> Result<u64, String> {
        if pairs.is_empty() {
            return Err("no column pairs to transfer".into());
        }
        Ok(self.queue_job(
            "transfer".into(),
            format!("{} pairs", pairs.len()),
            format!("transferring {} column pairs", pairs.len()),
            None,
        ))
    }

    fn compare_plan(&self, source: &str, target: &str) -> Result<String, String> {
        let objects = self.compare_objects(source, target)?;
        let lines: Vec<String> = objects
            .iter()
            .filter(|object| !object.present_on_target)
            .map(|object| {
                format!(
                    "CREATE TABLE {} (...); -- missing on {}",
                    object.name, target
                )
            })
            .collect();
        Ok(lines.join("\n"))
    }

    fn connection_tables(&self, connection: &str) -> Vec<String> {
        self.tables
            .iter()
            .filter(|(_, stored)| !(connection == "replica" && stored.schema == "analytics"))
            .map(|(name, _)| name.clone())
            .collect()
    }

    fn start_backup(&mut self) -> Result<u64, String> {
        if self.session.is_none() {
            return Err("not connected".into());
        }
        Ok(self.queue_job(
            "backup".into(),
            "the database".into(),
            "backing up the database".into(),
            None,
        ))
    }

    fn stop_job(&mut self, job: u64) -> Result<(), String> {
        let entry = self
            .jobs
            .iter_mut()
            .find(|running| running.job == job)
            .ok_or_else(|| format!("no job {job}"))?;
        if entry.stopped {
            return Err("the job is already stopped".into());
        }
        if entry.reads >= 3 {
            return Err("the job already finished".into());
        }
        entry.stopped = true;
        entry.log.push("stopped by the user".into());
        Ok(())
    }

    fn save_connection(&mut self, draft: &ConnectionDraft) -> Result<(), String> {
        if draft.address.trim().is_empty() {
            return Err("address is required".into());
        }
        let engine = match draft.engine.trim() {
            "" => "postgres",
            engine => engine,
        };
        let id = draft.available_id(
            self.connections.iter().map(|profile| profile.id.as_str()),
            || format!("connection-{}", self.connections.len() + 1),
        );
        self.connections.push(ConnectionProfile {
            id,
            name: draft.display_name().to_owned(),
            engine: engine.to_owned(),
            host: None,
        });
        Ok(())
    }

    fn apply_ddl(&mut self, table: &str, sql: &str) -> Result<(), String> {
        if self.session.is_none() {
            return Err("not connected".into());
        }
        let stored = self
            .tables
            .iter_mut()
            .find(|(name, _)| name == table)
            .ok_or_else(|| format!("unknown table {table}"))?;
        if let Some(reason) = &stored.1.read_only {
            return Err(format!("{table} is read-only: {reason}"));
        }
        enum Change {
            Add(String, String),
            Type(usize, String),
        }
        let add_prefix = format!("ALTER TABLE {table} ADD COLUMN ");
        let type_prefix = format!("ALTER TABLE {table} ALTER COLUMN ");
        let mut changes = Vec::new();
        for line in sql.lines() {
            let line = line.trim().trim_end_matches(';');
            if let Some(rest) = line.strip_prefix(&add_prefix) {
                let Some((name, sql_type)) = rest.split_once(' ') else {
                    return Err(format!("cannot apply: {line}"));
                };
                changes.push(Change::Add(name.to_owned(), sql_type.to_owned()));
            } else if let Some(rest) = line.strip_prefix(&type_prefix) {
                let Some((column, tail)) = rest.split_once(' ') else {
                    return Err(format!("cannot apply: {line}"));
                };
                let Some(sql_type) = tail.strip_prefix("TYPE ") else {
                    return Err(format!("cannot apply: {line}"));
                };
                let index = stored
                    .1
                    .columns
                    .iter()
                    .position(|name| name == column)
                    .ok_or_else(|| format!("unknown column {column}"))?;
                changes.push(Change::Type(index, sql_type.to_owned()));
            } else {
                return Err(format!("cannot apply: {line}"));
            }
        }
        for change in changes {
            match change {
                Change::Add(name, sql_type) => {
                    while stored.1.column_types.len() < stored.1.columns.len() {
                        stored.1.column_types.push("text".into());
                    }
                    stored.1.columns.push(name);
                    stored.1.column_types.push(sql_type);
                    for row in &mut stored.1.rows {
                        row.push("NULL".into());
                    }
                }
                Change::Type(index, sql_type) => {
                    while stored.1.column_types.len() < stored.1.columns.len() {
                        stored.1.column_types.push("text".into());
                    }
                    stored.1.column_types[index] = sql_type;
                }
            }
        }
        self.applied_ddl.push(sql.to_owned());
        Ok(())
    }

    fn applied_ddl(&self) -> Vec<String> {
        self.applied_ddl.clone()
    }

    fn table_columns(&self, table: &str) -> Result<Vec<ColumnSpec>, String> {
        let stored = self
            .tables
            .iter()
            .find(|(name, _)| name == table)
            .ok_or_else(|| format!("unknown table {table}"))?;
        Ok(stored
            .1
            .columns
            .iter()
            .enumerate()
            .map(|(index, name)| ColumnSpec {
                name: name.clone(),
                sql_type: stored
                    .1
                    .column_types
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| "text".into()),
                // The demo port keeps the first column a key, the rest nullable.
                nullable: index != 0,
            })
            .collect())
    }

    fn connect(&mut self, id: &str) -> Result<(), String> {
        if !self.connections.iter().any(|profile| profile.id == id) {
            return Err(format!("unknown connection {id}"));
        }
        let tables = self
            .tables
            .iter()
            .filter(|(_, stored)| !(id == "replica" && stored.schema == "analytics"))
            .map(|(name, _)| name.clone())
            .collect();
        self.session = Some(Session {
            connection_id: id.to_owned(),
            tables,
        });
        Ok(())
    }

    fn disconnect(&mut self) {
        self.session = None;
        self.open = None;
        self.result_open = false;
        for (_, stored) in self.tables.iter_mut() {
            stored.staged.clear();
        }
    }

    fn open_table(
        &mut self,
        table: &str,
        page: u32,
        page_size: u32,
        sort: Option<&ColumnSort>,
        filter: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        if self.session.is_none() {
            return Err("not connected".into());
        }
        let stored = self
            .tables
            .iter()
            .find(|(name, _)| name == table)
            .ok_or_else(|| format!("unknown table {table}"))?;
        let total = stored.1.rows.len() as u32;
        let mut order: Vec<u32> = (0..total).collect();
        if let Some(filter) = filter {
            let index = stored
                .1
                .columns
                .iter()
                .position(|name| name == &filter.column)
                .ok_or_else(|| format!("unknown column {}", filter.column))?;
            let needle = filter.contains.as_str();
            order.retain(|row| stored.1.rows[*row as usize][index].contains(needle));
        }
        if let Some(sort) = sort {
            let index = stored
                .1
                .columns
                .iter()
                .position(|name| name == &sort.column)
                .ok_or_else(|| format!("unknown column {}", sort.column))?;
            let descending = sort.descending;
            order.sort_by(|a, b| {
                stored.1.rows[*a as usize][index].cmp(&stored.1.rows[*b as usize][index])
            });
            if descending {
                order.reverse();
            }
        }
        let total = order.len() as u32;
        let page_size = page_size.max(1);
        let page = page.min(total / page_size);
        self.result_open = false;
        let window =
            (page * page_size) as usize..(((page + 1) * page_size) as usize).min(total as usize);
        let mut rows: Vec<Vec<String>> = order[window.clone()]
            .iter()
            .map(|index| stored.1.rows[*index as usize].clone())
            .collect();
        for ((row, col), value) in &stored.1.staged {
            if let Some(page_index) = order[window.clone()].iter().position(|index| index == row) {
                if let Some(record) = rows.get_mut(page_index) {
                    if let Some(cell) = record.get_mut(*col) {
                        *cell = value.clone();
                    }
                }
            }
        }
        self.open = Some(OpenTable {
            name: table.to_owned(),
            stored_rows: order[window].to_vec(),
        });
        Ok(TablePage {
            table: table.to_owned(),
            columns: stored.1.columns.clone(),
            rows,
            page,
            page_size,
            total_rows: total,
            sort: sort.cloned(),
            filter: filter.cloned(),
            primary_key: Vec::new(),
            read_only: stored.1.read_only.clone(),
        })
    }

    fn open_result(&mut self, columns: Vec<String>, rows: Vec<Vec<String>>) -> TablePage {
        self.result_open = true;
        Self::result_page(columns, rows)
    }

    fn stage_cell(&mut self, row: u32, column: &str, value: String) -> Result<(), String> {
        if self.result_open {
            return Err("a query result is open: results are read-only".into());
        }
        let open = self.open.as_ref().ok_or("no open table")?;
        let stored_row = *open
            .stored_rows
            .get(row as usize)
            .ok_or_else(|| format!("row {row} is outside the page"))?;
        let stored = self
            .tables
            .iter_mut()
            .find(|(name, _)| name == &open.name)
            .ok_or_else(|| format!("unknown table {}", open.name))?;
        let index = stored
            .1
            .columns
            .iter()
            .position(|name| name == column)
            .ok_or_else(|| format!("unknown column {column}"))?;
        if let Some(reason) = &stored.1.read_only {
            return Err(format!("{} is read-only: {reason}", open.name));
        }
        if stored_row as usize >= stored.1.rows.len() {
            return Err(format!("row {row} is outside the page"));
        }
        stored.1.staged.insert((stored_row, index), value);
        Ok(())
    }

    fn commit_staged(&mut self) -> Result<u32, String> {
        if let Some(open) = &self.open {
            if let Some((_, stored)) = self.tables.iter().find(|(name, _)| name == &open.name) {
                if let Some(reason) = &stored.read_only {
                    return Err(format!("{} is read-only: {reason}", open.name));
                }
            }
        }
        let mut applied = 0u32;
        for (_, stored) in self.tables.iter_mut() {
            for ((row, col), value) in stored.staged.drain() {
                if let Some(record) = stored.rows.get_mut(row as usize) {
                    if let Some(cell) = record.get_mut(col) {
                        *cell = value;
                        applied += 1;
                    }
                }
            }
        }
        Ok(applied)
    }

    fn rollback_staged(&mut self) {
        for (_, stored) in self.tables.iter_mut() {
            stored.staged.clear();
        }
    }
}
