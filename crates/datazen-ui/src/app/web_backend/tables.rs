//! Project the existing HTTP catalog and table-data contracts into the shared grid.
use std::collections::{BTreeMap, BTreeSet};

use datazen_ui_api::ports::DatabaseCatalogStatus;
use datazen_ui_api::{
    types::CountStrategy, Catalog, ColumnFilter, ColumnSort, DatabaseNode, FilterCondition,
    FilterOperator, NativeCellCopyKind, NativeQueryDatabase, NativeStructureTarget,
    NativeTablePage, NativeTableRowCount, PagingMode, RelationRef, SchemaNode, SortCondition,
    TableDataResult, TablePage, TableType,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const INVALID_CATALOG: &str = "The server returned an invalid database catalog.";
const INVALID_PAGE: &str = "The server returned an invalid table page.";
const STALE: &str = "The selected table connection changed. Reopen the table.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectionReply {
    db_session_id: String,
    default_database: Option<String>,
    databases: Vec<String>,
    catalogs: Vec<DatabaseReply>,
}

#[derive(Deserialize)]
struct DatabaseReply {
    database: String,
    schemas: Vec<String>,
    relations: Vec<RelationReply>,
}

#[derive(Deserialize)]
struct RelationReply {
    #[serde(rename = "ref")]
    relation: RelationRef,
    kind: TableType,
}

/// Only retain exact routing identities, not a second catalog/view-model copy.
pub(super) struct TableSession {
    connection: String,
    generation: u32,
    db_session_id: String,
    default_database: Option<String>,
    driver_type: String,
    databases: BTreeMap<String, DatabaseCatalogStatus>,
    relations: Vec<RelationRef>,
}

fn schema_label(relation: &RelationRef) -> &str {
    relation.schema.as_deref().unwrap_or(&relation.database)
}

impl TableSession {
    pub(super) fn parse(
        source: &str,
        connection: String,
        generation: u32,
        driver_type: String,
    ) -> Result<(Self, Catalog), String> {
        let reply: ConnectionReply = serde_json::from_str(source).map_err(|_| INVALID_CATALOG)?;
        if reply.db_session_id.is_empty() {
            return Err(INVALID_CATALOG.into());
        }
        let mut tables = Self {
            connection,
            generation,
            db_session_id: reply.db_session_id,
            default_database: reply.default_database,
            driver_type,
            databases: BTreeMap::new(),
            relations: Vec::new(),
        };
        let mut catalog = Catalog {
            databases: Vec::new(),
        };
        for name in reply.databases {
            if name.is_empty()
                || tables
                    .databases
                    .insert(name.clone(), DatabaseCatalogStatus::Unloaded)
                    .is_some()
            {
                return Err(INVALID_CATALOG.into());
            }
            catalog.databases.push(DatabaseNode {
                name,
                schemas: Vec::new(),
            });
        }
        for source in reply.catalogs {
            let db = catalog
                .databases
                .iter_mut()
                .find(|db| db.name == source.database)
                .ok_or(INVALID_CATALOG)?;
            let status = tables.databases.get_mut(&db.name).ok_or(INVALID_CATALOG)?;
            if *status != DatabaseCatalogStatus::Unloaded {
                return Err(INVALID_CATALOG.into());
            }
            let (node, relations) = decode_catalog(source)?;
            *db = node;
            tables.relations.extend(relations);
            *status = DatabaseCatalogStatus::Ready;
        }
        Ok((tables, catalog))
    }

    pub(super) fn status(
        &self,
        connection: &str,
        generation: u32,
        database: &str,
    ) -> Option<DatabaseCatalogStatus> {
        if self.connection != connection || self.generation != generation {
            return None;
        }
        self.databases.get(database).cloned()
    }

    pub(super) fn begin_catalog(
        &mut self,
        connection: &str,
        generation: u32,
        database: &str,
    ) -> Option<&str> {
        if !matches!(
            self.status(connection, generation, database),
            Some(DatabaseCatalogStatus::Unloaded | DatabaseCatalogStatus::Failed(_))
        ) {
            return None;
        }
        *self.databases.get_mut(database)? = DatabaseCatalogStatus::Loading;
        Some(&self.db_session_id)
    }

    pub(super) fn finish_catalog(
        &mut self,
        connection: &str,
        generation: u32,
        database: &str,
        response: Result<String, String>,
    ) -> Option<Result<DatabaseNode, String>> {
        if self.status(connection, generation, database) != Some(DatabaseCatalogStatus::Loading) {
            return None;
        }
        let result = response.and_then(|source| {
            let reply: DatabaseReply =
                serde_json::from_str(&source).map_err(|_| INVALID_CATALOG)?;
            if reply.database != database {
                return Err(INVALID_CATALOG.into());
            }
            decode_catalog(reply)
        });
        let status = self.databases.get_mut(database)?;
        match result {
            Ok((node, relations)) => {
                self.relations.extend(relations);
                *status = DatabaseCatalogStatus::Ready;
                Some(Ok(node))
            }
            Err(message) => {
                *status = DatabaseCatalogStatus::Failed(message.clone());
                Some(Err(message))
            }
        }
    }

    pub(super) fn query_target(&self) -> Option<NativeQueryDatabase> {
        self.default_database
            .as_ref()
            .map(|database| NativeQueryDatabase {
                connection_id: self.connection.clone(),
                database: database.clone(),
            })
    }

    pub(super) fn query_binding(&self, target: &NativeQueryDatabase) -> Option<&str> {
        (target.connection_id == self.connection
            && self.default_database.as_ref() == Some(&target.database))
        .then_some(self.db_session_id.as_str())
    }

    pub(super) fn encode_read(
        &self,
        read: &Read,
        target: Option<&NativeStructureTarget>,
        mut filters: Vec<FilterCondition>,
    ) -> Result<String, String> {
        if let Some(target) = target {
            if target.connection != self.connection
                || target.session != self.generation
                || target.table != read.table
            {
                return Err(STALE.into());
            }
        }
        let mut matches = self.relations.iter().filter(|relation| {
            relation.name == read.table
                && target.is_none_or(|target| {
                    target.database == relation.database && target.schema == schema_label(relation)
                })
        });
        let relation = matches
            .next()
            .filter(|_| matches.next().is_none())
            .ok_or("Choose the exact table in the database navigator.")?;
        if filters.is_empty() {
            if let Some(filter) = &read.filter {
                filters.push(FilterCondition {
                    column: filter.column.clone(),
                    operator: FilterOperator::Contains,
                    connector: None,
                    value: Some(Value::String(filter.contains.clone())),
                });
            }
        }
        let sorts = read.sort.as_ref().map(|sort| SortCondition {
            column: sort.column.clone(),
            descending: sort.descending,
        });
        serde_json::to_string(&ReadBody {
            context: Context {
                connection_id: &self.connection,
                db_session_id: &self.db_session_id,
                driver_type: &self.driver_type,
                database: &relation.database,
                schema: relation.schema.as_deref(),
                table: &relation.name,
            },
            page: read.page,
            page_size: read.page_size,
            filters,
            sorts: sorts.as_slice(),
        })
        .map_err(|_| "The table request could not be encoded.".into())
    }
}

fn decode_catalog(source: DatabaseReply) -> Result<(DatabaseNode, Vec<RelationRef>), String> {
    let DatabaseReply {
        database,
        schemas,
        relations,
    } = source;
    let mut identities = Vec::new();
    let mut labels: BTreeMap<String, (Option<String>, usize)> = BTreeMap::new();
    let mut nodes = Vec::new();
    for schema in schemas {
        if schema.is_empty() || labels.contains_key(&schema) {
            return Err(INVALID_CATALOG.into());
        }
        labels.insert(schema.clone(), (Some(schema.clone()), nodes.len()));
        nodes.push(empty_schema(schema));
    }
    let mut names = BTreeSet::new();
    for RelationReply { relation, kind } in relations {
        if relation.database != database
            || relation.name.is_empty()
            || relation.schema.as_deref() == Some("")
            || !names.insert((relation.schema.clone(), relation.name.clone()))
        {
            return Err(INVALID_CATALOG.into());
        }
        let label = schema_label(&relation);
        let (schema, index) = labels.entry(label.into()).or_insert_with(|| {
            let index = nodes.len();
            nodes.push(empty_schema(label.into()));
            (relation.schema.clone(), index)
        });
        // An engine can label its schema-less namespace with the DB's
        // name. If a concrete schema of that name has relations too,
        // do not silently merge or route against the wrong namespace.
        let node = &mut nodes[*index];
        if *schema != relation.schema {
            if !node.tables.is_empty() || !node.views.is_empty() {
                return Err(INVALID_CATALOG.into());
            }
            *schema = relation.schema.clone();
        }
        match kind {
            TableType::Table | TableType::SystemTable => node.tables.push(relation.name.clone()),
            TableType::View | TableType::MaterializedView => node.views.push(relation.name.clone()),
        }
        identities.push(relation);
    }
    Ok((
        DatabaseNode {
            name: database,
            schemas: nodes,
        },
        identities,
    ))
}

fn empty_schema(name: String) -> SchemaNode {
    SchemaNode {
        name,
        tables: Vec::new(),
        views: Vec::new(),
    }
}

// The stable HTTP body, composed once at the endpoint boundary. No private
// Desktop/Core crate dependency and no JS number roundtrip for filter values.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReadBody<'a> {
    context: Context<'a>,
    page: u32,
    page_size: u32,
    filters: Vec<FilterCondition>,
    sorts: &'a [SortCondition],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Context<'a> {
    connection_id: &'a str,
    db_session_id: &'a str,
    driver_type: &'a str,
    database: &'a str,
    schema: Option<&'a str>,
    table: &'a str,
}

pub(super) struct Read {
    pub(super) table: String,
    pub(super) page: u32,
    pub(super) page_size: u32,
    pub(super) sort: Option<ColumnSort>,
    pub(super) filter: Option<ColumnFilter>,
}

impl Read {
    pub(super) fn decode(self, source: &str) -> Result<NativeTablePage, String> {
        let result: TableDataResult = serde_json::from_str(source).map_err(|_| INVALID_PAGE)?;
        if result.page != self.page
            || result.page_size != self.page_size
            || result.rows.len() > self.page_size as usize
            || result
                .rows
                .iter()
                .any(|row| row.len() != result.columns.len())
        {
            return Err(INVALID_PAGE.into());
        }
        let total = result.total_rows.and_then(|n| u64::try_from(n).ok());
        let row_count = match (result.total_rows_kind, total) {
            (Some(CountStrategy::Exact), Some(n)) => NativeTableRowCount::Exact(n),
            (Some(CountStrategy::Estimated), Some(n)) => NativeTableRowCount::Estimated(n),
            _ => NativeTableRowCount::Unknown,
        };
        let mut columns = Vec::new();
        let mut column_types = Vec::new();
        let mut primary_key = Vec::new();
        for column in result.columns {
            if column.is_primary_key == Some(true) {
                primary_key.push(column.name.clone());
            }
            columns.push(column.name);
            column_types.push(column.data_type);
        }
        let (rows, cell_copy_kinds) = result
            .rows
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|cell| {
                        let kind = match cell.as_ref() {
                            Some(Value::String(_)) => NativeCellCopyKind::Text,
                            Some(Value::Number(_) | Value::Bool(_)) => NativeCellCopyKind::Scalar,
                            // The old HTTP wire cannot prove SQL NULL versus JSON null
                            // or distinguish a byte array from JSON.
                            _ => NativeCellCopyKind::Unsupported,
                        };
                        (display_cell(cell.unwrap_or(Value::Null)), kind)
                    })
                    .unzip()
            })
            .unzip();
        Ok(NativeTablePage {
            page: TablePage {
                table: self.table,
                columns,
                rows,
                page: self.page,
                page_size: self.page_size,
                total_rows: total.map_or(0, |n| u32::try_from(n).unwrap_or(u32::MAX)),
                sort: self.sort,
                filter: self.filter,
                primary_key,
                read_only: Some("Rune Web table editing is not yet available.".into()),
            },
            applied_plan: None,
            cell_copy_kinds,
            column_types,
            row_count,
            bounded_offset: result
                .paging
                .is_none_or(|paging| paging.mode == PagingMode::Offset),
        })
    }
}

pub(super) fn display_cell(cell: Value) -> String {
    match cell {
        Value::String(text) => text,
        Value::Null => "NULL".into(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(page: u32) -> Read {
        Read {
            table: "t.with.dot".into(),
            page,
            page_size: 2,
            sort: Some(ColumnSort {
                column: "id".into(),
                descending: true,
            }),
            filter: None,
        }
    }

    #[test]
    fn exact_relation_and_i64_filter_survive_the_browser_request() {
        let (lease, catalog) = TableSession::parse(
            &json!({
                "dbSessionId": "session-42",
                "defaultDatabase": "d",
                "databases": ["d"],
                "catalogs": [{"database":"d", "schemas":["a.b", "public"], "relations":[
                    {"ref":{"database":"d","schema":"a.b","name":"t.with.dot"},"kind":"table"},
                    {"ref":{"database":"d","schema":"public","name":"t.with.dot"},"kind":"view"},
                    {"ref":{"database":"d","schema":null,"name":"no.schema"},"kind":"table"}
                ]}]
            })
            .to_string(),
            "connection-17".into(),
            51,
            "sql".into(),
        )
        .expect("valid catalog");
        assert_eq!(catalog.databases[0].schemas[1].views, ["t.with.dot"]);
        let mut query = lease.query_target().expect("session database");
        assert_eq!(lease.query_binding(&query), Some("session-42"));
        query.database = "other".into();
        assert_eq!(lease.query_binding(&query), None);
        assert!(lease.encode_read(&read(1), None, Vec::new()).is_err());
        let mut target = NativeStructureTarget {
            connection: "connection-17".into(),
            session: 51,
            database: "d".into(),
            schema: "a.b".into(),
            table: "t.with.dot".into(),
        };
        let request: Value = serde_json::from_str(
            &lease
                .encode_read(
                    &read(1),
                    Some(&target),
                    vec![FilterCondition {
                        column: "id".into(),
                        operator: FilterOperator::Eq,
                        connector: None,
                        value: Some(json!(i64::MAX)),
                    }],
                )
                .expect("live scoped relation"),
        )
        .expect("valid request");
        assert_eq!(request["context"]["schema"], "a.b");
        assert_eq!(request["context"]["dbSessionId"], "session-42");
        assert_eq!(request["context"]["table"], "t.with.dot");
        assert_eq!(request["filters"][0]["value"], i64::MAX);
        assert_eq!(request["sorts"][0]["descending"], true);
        assert_eq!(request["page"], 1);
        target.session = 50;
        assert!(lease
            .encode_read(&read(1), Some(&target), Vec::new())
            .is_err());
        let mut unqualified = read(0);
        unqualified.table = "no.schema".into();
        let request: Value = serde_json::from_str(
            &lease
                .encode_read(&unqualified, None, Vec::new())
                .expect("schema-less locator"),
        )
        .expect("valid request");
        assert_eq!(request["context"]["schema"], Value::Null);
    }

    #[test]
    fn deferred_catalog_retries_only_on_its_current_session_and_keeps_exact_relation() {
        let (mut lease, opened) = TableSession::parse(
            r#"{"dbSessionId":"lease","defaultDatabase":"a","databases":["a","b"],"catalogs":[]}"#,
            "connection".into(),
            7,
            "sql".into(),
        )
        .unwrap();
        assert_eq!(opened.databases[1].name, "b");
        assert_eq!(
            lease.status("connection", 7, "b"),
            Some(DatabaseCatalogStatus::Unloaded)
        );
        assert_eq!(lease.begin_catalog("connection", 6, "b"), None);
        assert_eq!(lease.begin_catalog("connection", 7, "b"), Some("lease"));
        assert_eq!(lease.begin_catalog("connection", 7, "b"), None);
        let reply = r#"{"database":"b","schemas":["s"],"relations":[{"ref":{"database":"b","schema":"s","name":"t.with.dot"},"kind":"table"}]}"#;
        assert!(lease
            .finish_catalog("connection", 6, "b", Ok(reply.into()))
            .is_none());
        assert!(lease
            .finish_catalog(
                "connection",
                7,
                "b",
                Ok(reply.replace(r#""database":"b""#, r#""database":"other""#))
            )
            .is_some_and(|result| result.is_err()));
        assert!(matches!(
            lease.status("connection", 7, "b"),
            Some(DatabaseCatalogStatus::Failed(_))
        ));
        assert_eq!(lease.begin_catalog("connection", 7, "b"), Some("lease"));
        let b = lease
            .finish_catalog("connection", 7, "b", Ok(reply.into()))
            .expect("current load")
            .expect("valid database b");
        assert_eq!(b.schemas[0].tables, ["t.with.dot"]);
        assert_eq!(
            lease.status("connection", 7, "b"),
            Some(DatabaseCatalogStatus::Ready)
        );
        assert!(lease
            .relations
            .iter()
            .any(|r| r.database == "b" && r.name == "t.with.dot"));
    }

    #[test]
    fn page_keeps_wire_int64_and_does_not_invent_cell_or_count_provenance() {
        let payload = r#"{"columns":[{"name":"c","dataType":"BIGINT","nullable":true}],"rows":[[9223372036854775807],[null]],"page":1,"pageSize":2,"totalRows":null,"totalRowsKind":"unsupported"}"#;
        assert!(read(0).decode(payload).is_err());
        let page = read(1).decode(payload).expect("valid second page");
        assert_eq!(page.page.rows, [["9223372036854775807"], ["NULL"]]);
        assert_eq!(page.row_count, NativeTableRowCount::Unknown);
        assert_eq!(
            page.cell_copy_kinds,
            [
                [NativeCellCopyKind::Scalar],
                [NativeCellCopyKind::Unsupported]
            ]
        );
        assert!(page.page.read_only.is_some() && page.bounded_offset);
        assert!(read(1)
            .decode(&payload.replace("[null]", "[null, true]"))
            .is_err());
    }
}
