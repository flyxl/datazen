//! Plan one catalog-scoped column change and execute through the session runtime.
use super::*;
use datazen_driver_api::{
    StatementRisk, StructureChangeMode, StructureChangeRequest, StructureColumnDraft,
};
use datazen_ui_api::{ColumnDraft, NativeIndexChange, NativeStructureTarget};
use sqlparser::{dialect::GenericDialect, parser::Parser, tokenizer::Token};

pub(super) enum Change {
    Index(NativeIndexChange),
    Column(Vec<ColumnDraft>),
}

pub(super) async fn apply(
    live: &Arc<Mutex<LiveSession>>,
    admission: &QueuedSqlAdmission,
    runtime: &RuntimeConnectionUseCases,
    target: &NativeStructureTarget,
    revision: u64,
    changes: Vec<ColumnDraft>,
    safe: bool,
) -> Result<(), String> {
    if !admission.allows(live) {
        return Err(bound_structure::STALE.into());
    }
    let (relation, driver, handle) = {
        let current = live.lock().map_err(|_| bound_structure::STALE)?;
        let relation = bound_structure::resolve(target, &current).ok_or(bound_structure::STALE)?;
        if current.read_only || bound_structure::is_view(target, &current) {
            return Err("Column changes require a writable table.".into());
        }
        (
            relation,
            current.driver.clone().ok_or(bound_structure::STALE)?,
            current.handle.clone().ok_or(bound_structure::STALE)?,
        )
    };
    let schema = driver
        .get_table_schema(
            &handle,
            &target.table,
            &relation.database,
            relation.schema.as_deref(),
        )
        .await
        .map_err(|_| "The current table metadata could not be read.")?;
    let caps = driver
        .structure_capabilities(&handle)
        .await
        .map_err(|_| "The column capabilities could not be read.")?;
    let primary = schema.effective_primary_keys();
    let original: Vec<_> = schema
        .columns
        .iter()
        .enumerate()
        .map(|(index, column)| StructureColumnDraft {
            id: index.to_string(),
            name: column.name.clone(),
            data_type: column.data_type.clone(),
            nullable: column.nullable,
            default_value: column.default_value.clone(),
            comment: column.comment.clone(),
            is_primary_key: primary.contains(&column.name),
            is_auto_increment: column.is_auto_increment,
            is_unique: false,
        })
        .collect();
    let mut current = original.clone();
    let mut rewrites = false;
    for change in changes {
        match change {
            ColumnDraft::AddColumn { name, sql_type } => {
                if !caps.add_column
                    || name.trim().is_empty()
                    || name.chars().any(char::is_control)
                    || current.iter().any(|column| column.name == name)
                    || !valid_type(&sql_type)
                {
                    return Err("Enter a new column name and a valid column type.".into());
                }
                current.push(StructureColumnDraft {
                    id: current.len().to_string(),
                    name,
                    data_type: sql_type,
                    nullable: true,
                    default_value: None,
                    comment: None,
                    is_primary_key: false,
                    is_auto_increment: false,
                    is_unique: false,
                });
            }
            ColumnDraft::ChangeType { column, sql_type } => {
                if safe || !caps.alter_type || !valid_type(&sql_type) {
                    return Err(
                    "Changing the column type is unavailable with the current settings or driver."
                        .into(),
                );
                }
                let target = current
                    .iter_mut()
                    .find(|entry| entry.name == column)
                    .ok_or("The selected column no longer exists.")?;
                target.data_type = sql_type;
                rewrites = true;
            }
        }
    }
    let plan = driver
        .plan_structure_changes(
            &handle,
            &StructureChangeRequest {
                mode: StructureChangeMode::Alter,
                schema: relation.schema,
                table: target.table.clone(),
                original_columns: original,
                current_columns: current,
                original_indexes: Vec::new(),
                current_indexes: Vec::new(),
            },
        )
        .await
        .map_err(|_| "The driver could not plan this column change.")?;
    let dialect = datazen_driver_api::LegacyBackupDialect::new(driver.as_ref());
    use datazen_driver_api::BackupDialect;
    if plan.statements.is_empty()
        || plan.statements.iter().any(|statement| {
            !matches!(statement.risk, StatementRisk::Additive)
                && !(rewrites && statement.risk == StatementRisk::Rewrite)
                || dialect.split_restore_sql(&statement.sql).len() != 1
        })
        || !admission.allows(live)
    {
        return Err("The column plan or connection changed. Review the action again.".into());
    }
    let statements = plan
        .statements
        .into_iter()
        .map(|statement| statement.sql)
        .collect::<Vec<_>>();
    if let [sql] = statements.as_slice() {
        return index_change::execute_plan(runtime, target, revision, relation.database, sql).await;
    }
    if driver.ddl_atomicity() != datazen_driver_api::DdlAtomicity::Transactional {
        return Err("This driver requires applying column changes individually.".into());
    }
    create_table::submit_transaction(
        runtime,
        live,
        admission,
        ExecutionTarget::new(
            ConnectionId::new(target.connection.clone()),
            datazen::connection::domain::NamespaceTarget::new(
                Some(relation.database),
                None,
                None,
                Vec::new(),
            ),
        ),
        "changeColumns",
        revision,
        &statements,
    )
    .await
}

fn valid_type(data_type: &str) -> bool {
    Parser::new(&GenericDialect {})
        .try_with_sql(data_type)
        .is_ok_and(|mut parser| {
            parser.parse_data_type().is_ok() && parser.peek_token().token == Token::EOF
        })
}
