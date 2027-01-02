use std::collections::{BTreeMap, BTreeSet};

use datazen_ui_api::{
    Catalog, ColumnFilter, ColumnSort, DatabaseNode, FilterCondition,
    FilterOperator, NativeCellCopyKind, NativeQueryDatabase, NativeStructureTarget,
    NativeTablePage, NativeTableRowCount, PagingMode, RelationRef, SchemaNode, SortCondition,
    TableDataResult, TablePage, TableType,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(super) const INVALID_CATALOG: &str = "The server returned an invalid database catalog.";
const INVALID_PAGE: &str = "The server returned an invalid table page.";
const STALE: &str = "The selected table connection changed. Reopen the table.";

#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(test, serde(rename_all = "camelCase"))]
struct ConnectionReply {
    db_session_id: String,
    driver_id: String,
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
struct CatalogArtifactChunk {
    output: Option<CatalogArtifactOutput>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum CatalogArtifactOutput {
    CommandResult {
        data: DatabaseReply,
    },
    #[serde(other)]
    Other,
}

fn decode_catalog_artifact(
    chunks: impl IntoIterator<Item = Result<Vec<u8>, String>>,
) -> Result<DatabaseReply, String> {
    let mut result = None;
    for chunk in chunks {
        let CatalogArtifactChunk { output } =
            serde_json::from_slice(&chunk?).map_err(|_| INVALID_CATALOG)?;
        if let Some(CatalogArtifactOutput::CommandResult { data }) = output {
            if result.replace(data).is_some() {
                return Err(INVALID_CATALOG.into());
            }
        }
    }
    result.ok_or_else(|| INVALID_CATALOG.into())
}

#[derive(Deserialize)]
struct RelationReply {
    #[serde(rename = "ref")]
    relation: RelationRef,
    kind: TableType,
}

pub(super) fn accept_opening<T>(
    is_current: impl Fn() -> bool,
    receipt: &mut Option<Result<T, String>>,
    decode: impl FnOnce() -> Result<T, String>,
) -> bool {
    if !is_current() || receipt.is_some() {
        return false;
    }
    let result = decode();
    if !is_current() {
        return false;
    }
    let accepted = result.is_ok();
    *receipt = Some(result);
    accepted
}

pub(super) struct TableSession {
    connection: String,
    generation: u32,
    db_session_id: String,
    default_database: Option<String>,
    driver_type: String,
    relations: Vec<RelationRef>,
}

fn schema_label(relation: &RelationRef) -> &str {
    relation.schema.as_deref().unwrap_or(&relation.database)
}

impl TableSession {
    #[cfg(test)]
    pub(super) fn parse(
        source: &str,
        connection: String,
        generation: u32,
    ) -> Result<(Self, Catalog, Vec<String>), String> {
        let reply: ConnectionReply = serde_json::from_str(source).map_err(|_| INVALID_CATALOG)?;
        Self::from_reply(reply, connection, generation)
    }

    pub(super) fn from_raw_open(
        connection: String,
        generation: u32,
        db_session_id: String,
        driver_id: String,
        default_database: Option<String>,
        databases: Vec<String>,
        chunks: Option<impl IntoIterator<Item = Result<Vec<u8>, String>>>,
    ) -> Result<(Self, Catalog, Vec<String>), String> {
        let expects_catalog = databases.len() == 1 && default_database.as_ref() == databases.first();
        if expects_catalog != chunks.is_some() {
            return Err(INVALID_CATALOG.into());
        }
        let catalog = chunks.map(decode_catalog_artifact).transpose()?;
        if catalog.as_ref().is_some_and(|catalog| Some(&catalog.database) != default_database.as_ref()) {
            return Err(INVALID_CATALOG.into());
        }
        Self::from_reply(ConnectionReply {
            db_session_id,
            driver_id,
            default_database,
            databases,
            catalogs: catalog.into_iter().collect(),
        }, connection, generation)
    }

    fn from_reply(
        reply: ConnectionReply,
        connection: String,
        generation: u32,
    ) -> Result<(Self, Catalog, Vec<String>), String> {
        if reply.db_session_id.is_empty() || reply.driver_id.is_empty() {
            return Err(INVALID_CATALOG.into());
        }
        let mut tables = Self {
            connection,
            generation,
            db_session_id: reply.db_session_id,
            default_database: reply.default_database,
            driver_type: reply.driver_id,
            relations: Vec::new(),
        };
        let mut catalog = Catalog {
            databases: Vec::new(),
        };
        let mut unloaded = BTreeSet::new();
        for name in reply.databases {
            if name.is_empty() || !unloaded.insert(name.clone()) {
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
            if !unloaded.remove(&db.name) {
                return Err(INVALID_CATALOG.into());
            }
            let (node, relations) = decode_catalog(source)?;
            *db = node;
            tables.relations.extend(relations);
        }
        Ok((tables, catalog, unloaded.into_iter().collect()))
    }

    pub(super) fn catalog_lease(&self, connection: &str, generation: u32) -> Option<&str> {
        (self.connection == connection && self.generation == generation)
            .then_some(self.db_session_id.as_str())
    }

    pub(super) fn finish_catalog(
        &mut self,
        connection: &str,
        generation: u32,
        database: &str,
        response: Result<impl IntoIterator<Item = Result<Vec<u8>, String>>, String>,
    ) -> Option<Result<DatabaseNode, String>> {
        self.catalog_lease(connection, generation)?;
        Some(response.and_then(|chunks| {
            let reply = decode_catalog_artifact(chunks)?;
            if reply.database != database {
                return Err(INVALID_CATALOG.into());
            }
            let (node, relations) = decode_catalog(reply)?;
            self.relations.extend(relations);
            Ok(node)
        }))
    }

    pub(super) fn query_target(&self) -> Option<NativeQueryDatabase> {
        self.default_database
            .as_ref()
            .map(|database| NativeQueryDatabase {
                connection_id: self.connection.clone(),
                database: database.clone(),
            })
    }

    pub(super) fn routing_scope(&self) -> &str {
        &self.db_session_id
    }

    pub(super) fn query_binding(&self, target: &NativeQueryDatabase) -> Option<&str> {
        (target.connection_id == self.connection).then_some(self.routing_scope())
    }

    pub(super) fn has_target(&self, target: &NativeStructureTarget) -> bool {
        self.relation(&target.table, Some(target)).is_ok()
    }

    fn relation(
        &self,
        table: &str,
        target: Option<&NativeStructureTarget>,
    ) -> Result<&RelationRef, String> {
        if let Some(target) = target {
            if target.connection != self.connection
                || target.session != self.generation
                || target.table != table
            {
                return Err(STALE.into());
            }
        }
        let mut matches = self.relations.iter().filter(|relation| {
            relation.name == table
                && target.is_none_or(|target| {
                    target.database == relation.database && target.schema == schema_label(relation)
                })
        });
        matches
            .next()
            .filter(|_| matches.next().is_none())
            .ok_or_else(|| "Choose the exact table in the database navigator.".into())
    }

    pub(super) fn encode_read(
        &self,
        read: &Read,
        target: Option<&NativeStructureTarget>,
        mut filters: Vec<FilterCondition>,
    ) -> Result<String, String> {
        let relation = self.relation(&read.table, target)?;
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
    let mut labels: BTreeMap<&str, (Option<&str>, usize)> = BTreeMap::new();
    let mut nodes = Vec::new();
    for schema in &schemas {
        if schema.is_empty() || labels.contains_key(schema.as_str()) {
            return Err(INVALID_CATALOG.into());
        }
        labels.insert(schema.as_str(), (Some(schema.as_str()), nodes.len()));
        nodes.push(empty_schema(schema.clone()));
    }
    let mut names = BTreeSet::new();
    for RelationReply { relation, kind } in &relations {
        if relation.database != database
            || relation.name.is_empty()
            || relation.schema.as_deref() == Some("")
            || !names.insert((relation.schema.as_deref(), relation.name.as_str()))
        {
            return Err(INVALID_CATALOG.into());
        }
        let label = schema_label(relation);
        let (schema, index) = labels.entry(label).or_insert_with(|| {
            let index = nodes.len();
            nodes.push(empty_schema(label.into()));
            (relation.schema.as_deref(), index)
        });
        let node = &mut nodes[*index];
        if *schema != relation.schema.as_deref() {
            if !node.tables.is_empty() || !node.views.is_empty() {
                return Err(INVALID_CATALOG.into());
            }
            *schema = relation.schema.as_deref();
        }
        match kind {
            TableType::Table | TableType::SystemTable => node.tables.push(relation.name.clone()),
            TableType::View | TableType::MaterializedView => node.views.push(relation.name.clone()),
        }
    }
    drop((labels, names));
    Ok((
        DatabaseNode {
            name: database,
            schemas: nodes,
        },
        relations.into_iter().map(|reply| reply.relation).collect(),
    ))
}

fn empty_schema(name: String) -> SchemaNode {
    SchemaNode {
        name,
        tables: Vec::new(),
        views: Vec::new(),
    }
}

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
    pub(super) fn decode(self, source: &[u8]) -> Result<NativeTablePage, String> {
        let result: TableDataResult = serde_json::from_slice(source).map_err(|_| INVALID_PAGE)?;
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
        let row_count = NativeTableRowCount::from_reported(result.total_rows, result.total_rows_kind);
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
            primitive_identity_proven: false,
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
        let (lease, catalog, unloaded) = TableSession::parse(
            &json!({
                "dbSessionId": "session-42",
                "driverId": "linked-sql-fixture",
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
        )
        .expect("valid catalog");
        assert_eq!(catalog.databases[0].schemas[1].views, ["t.with.dot"]);
        assert!(unloaded.is_empty());
        let mut query = lease.query_target().expect("session database");
        assert_eq!(lease.query_binding(&query), Some("session-42"));
        query.database = "other".into();
        assert_eq!(lease.query_binding(&query), Some("session-42"));
        query.connection_id = "different-connection".into();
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
        assert_eq!(request["context"]["driverType"], "linked-sql-fixture");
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
    fn catalog_grouping_preserves_raw_identity_order_and_refuses_ambiguous_labels() {
        let relation = |schema: Option<&str>, name: &str, kind: &str| {
            json!({"ref":{"database":"db","schema":schema,"name":name},"kind":kind})
        };
        let rows = vec![
            relation(None, "same.name", "systemTable"),
            relation(Some("a.b"), "same.name", "view"),
            relation(Some("a.b"), "another", "materializedView"),
            relation(Some(" extra "), "literal.dot", "table"),
            relation(Some("a.b"), "first-table", "table"),
            relation(None, "last", "view"),
        ];
        let raw = json!({"database":"db","schemas":["declared empty","db","a.b"],"relations":rows});
        let decode = |raw| decode_catalog(serde_json::from_value(raw).unwrap());
        let (catalog, identities) = decode(raw.clone()).unwrap();
        assert_eq!(catalog, DatabaseNode {
            name: "db".into(),
            schemas: vec![
                empty_schema("declared empty".into()),
                SchemaNode {name:"db".into(), tables:vec!["same.name".into()], views:vec!["last".into()]},
                SchemaNode {name:"a.b".into(), tables:vec!["first-table".into()], views:vec!["same.name".into(),"another".into()]},
                SchemaNode {name:" extra ".into(), tables:vec!["literal.dot".into()], views:vec![]},
            ],
        });
        assert_eq!(identities, raw["relations"].as_array().unwrap().iter()
            .map(|row| serde_json::from_value::<RelationRef>(row["ref"].clone()).unwrap())
            .collect::<Vec<_>>());
        let mut wrong = raw.clone();
        wrong["relations"][0]["ref"]["database"] = json!("another-db");
        let mut bad_name = raw.clone();
        bad_name["relations"][0]["ref"]["name"] = json!("");
        let mut bad_schema = raw.clone();
        bad_schema["relations"][0]["ref"]["schema"] = json!("");
        for invalid in [
            wrong, bad_name, bad_schema,
            json!({"database":"db","schemas":["a","a"],"relations":[]}),
            json!({"database":"db","schemas":[""],"relations":[]}),
            json!({"database":"db","schemas":[],"relations":[relation(None,"a","view"),relation(None,"a","table")]}),
            json!({"database":"db","schemas":["db"],"relations":[relation(None,"a","table"),relation(Some("db"),"b","view")]}),
            json!({"database":"db","schemas":["db"],"relations":[relation(Some("db"),"b","view"),relation(None,"a","table")]}),
        ] {
            assert_eq!(decode(invalid).unwrap_err(), INVALID_CATALOG);
        }
    }

    #[test]
    fn catalog_wire_rejects_missing_or_empty_linked_driver_identity() {
        for reply in [
            r#"{"dbSessionId":"lease","defaultDatabase":"a","databases":["a"],"catalogs":[]}"#,
            r#"{"dbSessionId":"lease","driverId":"","defaultDatabase":"a","databases":["a"],"catalogs":[]}"#,
        ] {
            assert!(TableSession::parse(reply, "connection".into(), 7).is_err());
        }
    }

    #[test]
    fn catalog_wire_reply_preserves_coverage_session_and_exact_relation() {
        let (mut lease, opened, unloaded) = TableSession::parse(
            r#"{"dbSessionId":"lease","driverId":"actual-sql","defaultDatabase":"a","databases":["a","b"],"catalogs":[]}"#,
            "connection".into(),
            7,
        )
        .unwrap();
        assert_eq!(opened.databases[1].name, "b");
        assert_eq!(unloaded, ["a", "b"]);
        assert_eq!(lease.catalog_lease("connection", 6), None);
        assert_eq!(lease.catalog_lease("other", 7), None);
        assert_eq!(lease.catalog_lease("connection", 7), Some("lease"));
        let reply = r#"{"database":"b","schemas":["s"],"relations":[{"ref":{"database":"b","schema":"s","name":"t.with.dot"},"kind":"table"}]}"#;
        let artifact = |catalog: &str| {
            let bytes = format!(r#"{{"output":{{"kind":"commandResult","data":{catalog}}}}}"#);
            [Ok(bytes.into_bytes())]
        };
        assert!(lease
            .finish_catalog(
                "connection",
                6,
                "b",
                Ok(std::iter::once_with(|| -> Result<Vec<u8>, String> {
                    panic!("stale catalog must not decode or copy its bytes")
                }))
            )
            .is_none());
        assert!(lease
            .finish_catalog(
                "connection",
                7,
                "b",
                Ok(artifact(
                    &reply.replace(r#""database":"b""#, r#""database":"other""#)
                ))
            )
            .is_some_and(|result| result.is_err()));
        assert!(lease.relations.is_empty());
        for blocks in [
            Vec::new(),
            vec![Ok(b"not JSON".to_vec())],
            vec![Ok(br#"{"output":{"kind":"diagnostic"}}"#.to_vec())],
            artifact(reply).into_iter().chain(artifact(reply)).collect(),
        ] {
            assert!(lease
                .finish_catalog("connection", 7, "b", Ok(blocks))
                .is_some_and(|result| result.is_err()));
            assert!(
                lease.relations.is_empty(),
                "invalid bytes never publish a partial catalog"
            );
        }
        let b = lease
            .finish_catalog("connection", 7, "b", Ok(artifact(reply)))
            .expect("current load")
            .expect("valid database b");
        assert_eq!(b.schemas[0].tables, ["t.with.dot"]);
        assert!(lease
            .relations
            .iter()
            .any(|r| r.database == "b" && r.name == "t.with.dot"));
    }

    #[test]
    fn initial_raw_candidate_validates_single_database_before_handoff() {
        let open = |catalog: Option<[Result<Vec<u8>, String>; 1]>| {
            TableSession::from_raw_open(
                "target".into(), 17, "new-lease".into(), "sql".into(),
                Some("main".into()), vec!["main".into()], catalog,
            )
        };
        let raw = |database: &str| [Ok(json!({"output":{"kind":"commandResult","data":{
            "database":database,"schemas":[database],"relations":[{"ref":{
                "database":database,"schema":null,"name":"table.with.dot"},"kind":"table"
            }]
        }}}).to_string().into_bytes())];
        assert!(open(None).is_err());
        assert!(open(Some([Ok(b"bad JSON".to_vec())])).is_err());
        assert!(open(Some(raw("other"))).is_err());
        let (lease, catalog, unloaded) = open(Some(raw("main"))).unwrap();
        assert_eq!(lease.routing_scope(), "new-lease");
        assert_eq!(catalog.databases[0].schemas[0].tables, ["table.with.dot"]);
        assert!(unloaded.is_empty());
        let (lease, catalog, unloaded) =
            TableSession::from_raw_open("target".into(), 17, "new-lease".into(), "sql".into(),
                Some("main".into()), vec!["main".into(), "other".into()], None::<[Result<Vec<u8>,String>; 1]>)
                .unwrap();
        assert_eq!(lease.routing_scope(), "new-lease");
        assert!(catalog.databases.iter().all(|database| database.schemas.is_empty()));
        assert_eq!(unloaded, ["main", "other"]);
    }

    #[test]
    fn opening_receipt_is_one_shot_and_never_installs_retired_or_reentrant_decode() {
        use std::cell::Cell;
        let current = Cell::new(false);
        let mut slot = None;
        assert!(!accept_opening(|| current.get(), &mut slot, || -> Result<u32,String> {
            panic!("retired opening must not copy or decode")
        }));
        assert!(slot.is_none());
        current.set(true);
        assert!(!accept_opening(|| current.get(), &mut slot, || {
            current.set(false);
            Ok(17)
        }));
        assert!(slot.is_none(), "generation retired during decode");
        current.set(true);
        assert!(accept_opening(|| current.get(), &mut slot, || Ok(18)));
        assert!(!accept_opening(|| current.get(), &mut slot, || panic!("one shot")));
        assert_eq!(slot.take(), Some(Ok(18)));
        assert!(!accept_opening(|| current.get(), &mut slot, || Err("invalid catalog".into())));
        assert!(!accept_opening(|| current.get(), &mut slot, || panic!("failed receipt is terminal")));
        assert_eq!(slot.take(), Some(Err("invalid catalog".into())));
    }

    #[test]
    fn page_distinguishes_fresh_counts_from_the_legacy_total() {
        use NativeTableRowCount::{Estimated, Exact, Unknown};
        for (total, kind, reported, legacy) in [
            (Some(0_i64), Some("exact"), Exact(0), 0),
            (Some(i64::MAX), Some("estimated"), Estimated(i64::MAX as u64), u32::MAX),
            (Some(i64::MIN), Some("exact"), Unknown, 0),
            (Some(8), Some("unsupported"), Unknown, 8),
            (Some(8), None, Unknown, 8),
            (None, Some("exact"), Unknown, 0),
        ] {
            let mut payload = json!({
                "columns": [], "rows": [], "page": 1, "pageSize": 2,
                "totalRows": total, "totalRowsKind": kind,
            });
            if kind.is_none() {
                payload.as_object_mut().expect("page object").remove("totalRowsKind");
            }
            let page = read(1).decode(payload.to_string().as_bytes()).expect("valid page");
            assert_eq!(page.row_count, reported);
            assert_eq!(page.page.total_rows, legacy);
        }
    }

    #[test]
    fn raw_table_bytes_preserve_unicode_and_reject_invalid_utf8() {
        let payload = r#"{"columns":[{"name":"c","dataType":"TEXT","nullable":true}],"rows":[["试验🔢"]],"page":1,"pageSize":2}"#;
        let page = read(1).decode(payload.as_bytes()).expect("valid UTF-8 page");
        assert_eq!(page.page.rows, [["试验🔢"]]);
        let mut invalid = payload.as_bytes().to_vec();
        let start = payload.find('试').unwrap();
        invalid[start] = 0xff;
        assert!(read(1).decode(&invalid).is_err(), "do not display a replacement glyph for invalid wire bytes");
    }

    #[test]
    fn page_keeps_wire_int64_and_does_not_invent_cell_or_count_provenance() {
        let payload = r#"{"columns":[{"name":"c","dataType":"BIGINT","nullable":true}],"rows":[[9223372036854775807],[null]],"page":1,"pageSize":2,"totalRows":null,"totalRowsKind":"unsupported"}"#;
        assert!(read(0).decode(payload.as_bytes()).is_err());
        let page = read(1).decode(payload.as_bytes()).expect("valid second page");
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
        assert!(!page.primitive_identity_proven);
        let claimed = payload.replace("\"columns\":", "\"primitiveIdentityProven\":true,\"columns\":");
        let unproven = read(1).decode(claimed.as_bytes()).expect("otherwise valid wire page");
        assert!(unproven.page.read_only.is_some() && !unproven.primitive_identity_proven);
        assert!(read(1)
            .decode(payload.replace("[null]", "[null, true]").as_bytes())
            .is_err());
    }
}
