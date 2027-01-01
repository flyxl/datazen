//! A single, driver-planned index operation on a catalog-owned table.
use super::*;
use datazen::execution::application::requests::{CommandCall, ExecuteAtTargetRequest};
use datazen::execution::IdempotentOperation;
use datazen_driver_api::{
    BackupDialect, LegacyBackupDialect, StatementRisk, StructureCapabilities,
    StructureChangeMode, StructureChangePlan, StructureChangeRequest, StructureIndexDraft,
};
use datazen_ui_api::{
    NativeIndexChange, NativeIndexReview, NativeReviewedIndexPlan, NativeStructureTarget,
};

const CHANGED: &str = "The index plan or connection changed. Review the action again.";
const REVIEW_OWNER: &[u8] = b"datazen-native-index-review-owner-v1";

/// Bind the exact draft and executable plan to the current host attachment.
/// Length-prefixed fields preserve ordering and avoid a JSON transport roundtrip.
fn review_proof(
    admission: &QueuedSqlAdmission,
    target: &NativeStructureTarget,
    revision: u64,
    change: &NativeIndexChange,
    plan: &StructureChangePlan,
) -> Option<String> {
    use sha2::{Digest, Sha256};
    fn field(digest: &mut Sha256, value: &str) {
        digest.update((value.len() as u64).to_be_bytes());
        digest.update(value.as_bytes());
    }
    let NativeIndexChange::Create { name, columns, unique, method } = change else { return None; };
    let mut digest = Sha256::new();
    digest.update(REVIEW_OWNER);
    digest.update(target.session.to_be_bytes());
    digest.update(revision.to_be_bytes());
    for value in [&target.connection, &target.database, &target.schema, &target.table, name, method] {
        field(&mut digest, value);
    }
    digest.update([u8::from(*unique)]);
    digest.update((columns.len() as u64).to_be_bytes());
    for column in columns {
        field(&mut digest, column);
    }
    digest.update((plan.statements.len() as u64).to_be_bytes());
    for statement in &plan.statements {
        field(&mut digest, &statement.sql);
        field(&mut digest, statement.risk.wire_str());
    }
    digest.update((plan.warnings.len() as u64).to_be_bytes());
    for warning in &plan.warnings {
        field(&mut digest, warning);
    }
    admission.attachment_digest(&digest.finalize())
}

pub(super) async fn review(
    live: &Arc<Mutex<LiveSession>>,
    admission: &QueuedSqlAdmission,
    target: NativeStructureTarget,
    revision: u64,
    change: Option<NativeIndexChange>,
) -> Result<NativeIndexReview, String> {
    if matches!(&change, Some(NativeIndexChange::Drop { .. })) {
        return Err("Only an index create draft can be previewed.".into());
    }
    let (_, capabilities, plan) =
        prepare(live, admission, &target, change.clone(), false, false).await?;
    let reviewed = match (change, plan) {
        (None, None) => None,
        (Some(change), Some(plan)) => {
            let proof = review_proof(admission, &target, revision, &change, &plan).ok_or(CHANGED)?;
            Some(NativeReviewedIndexPlan { target, revision, change, proof, plan })
        }
        _ => return Err(CHANGED.into()),
    };
    Ok(NativeIndexReview { capabilities, reviewed })
}

pub(super) async fn apply(
    live: &Arc<Mutex<LiveSession>>,
    admission: &QueuedSqlAdmission,
    runtime: &RuntimeConnectionUseCases,
    target: &NativeStructureTarget,
    revision: u64,
    change: NativeIndexChange,
    reviewed: Option<NativeReviewedIndexPlan>,
    safe: bool,
) -> Result<(), String> {
    let dropping = matches!(&change, NativeIndexChange::Drop { .. });
    if !dropping {
        let proof = reviewed.as_ref().ok_or(CHANGED)?;
        if &proof.target != target
            || proof.revision != revision
            || proof.change != change
        {
            return Err(CHANGED.into());
        }
    }
    let (database, _, plan) = prepare(live, admission, target, Some(change), safe, true).await?;
    let plan = plan.ok_or(CHANGED)?;
    if !dropping && !reviewed.as_ref().is_some_and(|proof| {
        plan.same_execution_as(&proof.plan)
            && review_proof(admission, target, revision, &proof.change, &plan)
                .as_ref() == Some(&proof.proof)
    }) {
        return Err(CHANGED.into());
    }
    let [statement] = plan.statements.as_slice() else {
        return Err(CHANGED.into());
    };
    execute_plan(runtime, target, revision, database, &statement.sql).await
}

async fn prepare(
    live: &Arc<Mutex<LiveSession>>,
    admission: &QueuedSqlAdmission,
    target: &NativeStructureTarget,
    change: Option<NativeIndexChange>,
    safe: bool,
    submitting: bool,
) -> Result<(String, StructureCapabilities, Option<StructureChangePlan>), String> {
    if !admission.allows(live) {
        return Err(bound_structure::STALE.into());
    }
    let (relation, driver, handle) = {
        let current = live.lock().map_err(|_| bound_structure::STALE)?;
        if !admission.matches_session(&current) {
            return Err(CHANGED.into());
        }
        let relation = bound_structure::resolve(target, &current).ok_or(bound_structure::STALE)?;
        if current.read_only || bound_structure::is_view(target, &current) {
            return Err("Index changes require a writable table.".into());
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
    if schema.columns.is_empty() {
        return Err(bound_structure::STALE.into());
    }
    let caps = driver
        .structure_capabilities(&handle)
        .await
        .map_err(|_| "Index capabilities could not be read.")?;
    let Some(change) = change else {
        if !admission.allows(live) {
            return Err(CHANGED.into());
        }
        return Ok((relation.database, caps, None));
    };
    let dropping = matches!(&change, NativeIndexChange::Drop { .. });
    let (original_indexes, current_indexes) = match change {
        NativeIndexChange::Create {
            name,
            columns,
            unique,
            method,
        } => {
            let valid_columns = !columns.is_empty()
                && columns
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    == columns.len()
                && columns
                    .iter()
                    .all(|name| schema.columns.iter().any(|column| column.name == *name));
            let valid_method = if caps.index_type {
                caps.index_methods
                    .iter()
                    .any(|item| item.eq_ignore_ascii_case(&method))
            } else {
                method.eq_ignore_ascii_case("btree")
            };
            if !caps.create_index
                || !valid_columns
                || !valid_method
                || name.trim().is_empty()
                || name.chars().any(char::is_control)
                || (submitting && schema.indexes.iter().any(|index| index.name == name))
            {
                return Err(
                    "The index name, columns, or method cannot be used on this table.".into(),
                );
            }
            (Vec::new(), vec![draft(name, columns, unique, method)])
        }
        NativeIndexChange::Drop { name } => {
            if safe || !caps.drop_index {
                return Err(
                    "Deleting an index is unavailable with the current settings or driver.".into(),
                );
            }
            let index = schema
                .indexes
                .iter()
                .find(|index| index.name == name && !index.is_primary)
                .ok_or("The selected index is unavailable or is the primary index.")?;
            (
                vec![draft(
                    index.name.clone(),
                    index.columns.clone(),
                    index.is_unique,
                    index.index_type.clone(),
                )],
                Vec::new(),
            )
        }
    };
    let plan = driver
        .plan_structure_changes(
            &handle,
            &StructureChangeRequest {
                mode: StructureChangeMode::Alter,
                schema: relation.schema.clone(),
                table: target.table.clone(),
                original_columns: Vec::new(),
                current_columns: Vec::new(),
                original_indexes,
                current_indexes,
            },
        )
        .await
        .map_err(|_| "The driver could not plan this index change.")?;
    let [statement] = plan.statements.as_slice() else {
        return Err("The driver did not produce one index statement.".into());
    };
    let expected_risk = if dropping {
        StatementRisk::Destructive
    } else {
        StatementRisk::Additive
    };
    if statement.risk != expected_risk
        || LegacyBackupDialect::new(driver.as_ref()).split_restore_sql(&statement.sql).len() != 1
        || !admission.allows(live)
    {
        return Err(CHANGED.into());
    }

    Ok((relation.database, caps, Some(plan)))
}

pub(super) async fn execute_plan(
    runtime: &RuntimeConnectionUseCases,
    target: &NativeStructureTarget,
    revision: u64,
    database: String,
    sql: &str,
) -> Result<(), String> {
    let context = crate::host_request_context();
    let token = runtime
        .issue_submission_token(context, IdempotentOperation::ExecuteAtTarget, None)
        .await
        .map_err(|_| "The structure operation could not be submitted.")?;
    let receipt = runtime
        .execute_at_target(
            context,
            ExecuteAtTargetRequest {
                target: ExecutionTarget::new(
                    ConnectionId::new(target.connection.clone()),
                    // The driver plan qualifies the relation in SQL. The runtime
                    // lease only needs the database, as for other native SQL calls.
                    datazen::connection::domain::NamespaceTarget::new(
                        Some(database),
                        None,
                        None,
                        Vec::new(),
                    ),
                ),
                expected_config_revision: Counter::new(revision),
                call: CommandCall {
                    command: "execute".into(),
                    input: serde_json::json!({ "sql": sql }),
                },
                idempotency_key: token.idempotency_key,
            },
        )
        .await
        .map_err(|error| error.message)?;
    live_query_command::capture(
        runtime,
        &receipt.execution_id,
        &std::sync::atomic::AtomicBool::new(false),
        |_| {},
        |_| Ok(()),
    )
    .await
    .map(|_| ())
}

fn draft(
    name: String,
    columns: Vec<String>,
    is_unique: bool,
    index_type: String,
) -> StructureIndexDraft {
    StructureIndexDraft {
        id: name.clone(),
        name,
        columns,
        is_unique,
        is_primary: false,
        index_type,
        include_columns: Vec::new(),
        filter: None,
        comment: None,
    }
}
