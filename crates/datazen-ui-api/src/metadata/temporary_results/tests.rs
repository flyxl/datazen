use super::*;
use crate::metadata::NamespaceTarget;

fn handle() -> SessionHandle {
    handle_at("s1", "e1")
}

fn handle_at(db_session: &str, epoch: &str) -> SessionHandle {
    SessionHandle {
        db_session_id: db_session.to_string(),
        runtime_epoch: epoch.to_string(),
    }
}

fn target() -> ExecutionTarget {
    target_at(Some("db"), Some("public"))
}

fn target_at(database: Option<&str>, schema: Option<&str>) -> ExecutionTarget {
    ExecutionTarget {
        connection_id: "c1".to_string(),
        namespace: NamespaceTarget::new(
            database.map(|layer| layer.to_string()),
            None,
            schema.map(|layer| layer.to_string()),
            Vec::new(),
        ),
        object: None,
    }
}

fn target_with(
    connection: &str,
    database: Option<&str>,
    schema: Option<&str>,
    catalog: Option<&str>,
) -> ExecutionTarget {
    ExecutionTarget {
        connection_id: connection.to_string(),
        namespace: NamespaceTarget::new(
            database.map(|layer| layer.to_string()),
            catalog.map(|layer| layer.to_string()),
            schema.map(|layer| layer.to_string()),
            Vec::new(),
        ),
        object: None,
    }
}

fn provenance() -> ResultProvenance {
    ResultProvenance::for_invalidation("c1".to_string(), crate::types::Counter(3), target())
}

fn verified_provenance() -> SessionHandle {
    handle()
}

fn current() -> CurrentCallContext {
    CurrentCallContext {
        handle: handle(),
        connection_id: "c1".to_string(),
        config_revision: 3,
        target: target(),
    }
}

fn entry() -> TemporaryResult<i32> {
    TemporaryResult {
        original_handle: handle(),
        provenance: Some(provenance()),
        value: 42,
    }
}

fn provenance_context() -> CurrentProvenanceContext {
    CurrentProvenanceContext {
        connection_id: "c1".to_string(),
        config_revision: 3,
        target: target(),
    }
}

#[test]
fn drops_temp_results_when_the_runtime_epoch_changes() {
    let entry = entry();
    let mut current = current();
    current.handle = handle_at("s1", "e2");
    assert!(!check_temporary_result(&entry, &current).valid);
    assert_eq!(read_temporary_result(Some(&entry), &current), None);
}

#[test]
fn drops_temp_results_when_the_db_session_changes() {
    let entry = entry();
    let mut current = current();
    current.handle = handle_at("s2", "e1");
    assert_eq!(read_temporary_result(Some(&entry), &current), None);
}

#[test]
fn drops_temp_results_when_connection_or_config_revision_changes() {
    let entry = entry();
    let mut other_connection = current();
    other_connection.connection_id = "c2".to_string();
    assert_eq!(read_temporary_result(Some(&entry), &other_connection), None);
    let mut other_revision = current();
    other_revision.config_revision = 4;
    assert_eq!(read_temporary_result(Some(&entry), &other_revision), None);
}

#[test]
fn drops_temp_results_when_the_target_namespace_changes() {
    let entry = TemporaryResult {
        original_handle: verified_provenance(),
        provenance: Some(provenance()),
        value: 42,
    };
    let mut current = current();
    current.target = target_at(Some("db2"), Some("public"));
    assert_eq!(read_temporary_result(Some(&entry), &current), None);
}

#[test]
fn accepts_entries_that_match_the_current_handle_config_and_target() {
    let entry = entry();
    assert_eq!(read_temporary_result(Some(&entry), &current()), Some(&42));
}

#[test]
fn is_provenance_current_classifies_old_provenance_as_stale() {
    assert!(is_provenance_current(&provenance(), &provenance_context()));

    let mut revision = provenance_context();
    revision.config_revision = 4;
    assert!(!is_provenance_current(&provenance(), &revision));

    let mut connection = provenance_context();
    connection.connection_id = "c2".to_string();
    assert!(!is_provenance_current(&provenance(), &connection));

    let mut target = provenance_context();
    target.target = target_at(Some("db2"), Some("public"));
    assert!(!is_provenance_current(&provenance(), &target));
}

#[test]
fn a_null_provenance_skips_the_provenance_rules() {
    let entry = TemporaryResult::<i32> {
        original_handle: handle(),
        provenance: None,
        value: 42,
    };
    let mut moved = current();
    moved.connection_id = "c2".to_string();
    moved.config_revision = 4;
    moved.target = target_at(Some("db2"), Some("public"));
    assert_eq!(read_temporary_result(Some(&entry), &moved), Some(&42));
    let mut new_epoch = current();
    new_epoch.handle = handle_at("s1", "e2");
    assert_eq!(read_temporary_result(Some(&entry), &new_epoch), None);
}

#[test]
fn reports_each_reason_under_its_own_label_in_rule_order() {
    let entry = entry();
    let base = check_temporary_result(&entry, &current());
    assert!(base.valid);
    assert!(base.reasons.is_empty());

    let mut epoch = current();
    epoch.handle = handle_at("s1", "e2");
    let decision = check_temporary_result(&entry, &epoch);
    assert!(!decision.valid);
    assert_eq!(
        decision.reasons,
        vec![InvalidationReason::RuntimeEpochChanged]
    );

    let mut connection = current();
    connection.connection_id = "c2".to_string();
    assert_eq!(
        check_temporary_result(&entry, &connection).reasons,
        vec![InvalidationReason::ConnectionChanged]
    );

    let mut revision = current();
    revision.config_revision = 4;
    assert_eq!(
        check_temporary_result(&entry, &revision).reasons,
        vec![InvalidationReason::ConfigRevisionChanged]
    );

    let mut target = current();
    target.target = target_at(Some("db2"), Some("public"));
    assert_eq!(
        check_temporary_result(&entry, &target).reasons,
        vec![InvalidationReason::TargetChanged]
    );

    let mut everything = current();
    everything.handle = handle_at("s2", "e2");
    everything.connection_id = "c2".to_string();
    everything.config_revision = 4;
    everything.target = target_at(Some("db2"), Some("public"));
    assert_eq!(
        check_temporary_result(&entry, &everything).reasons,
        vec![
            InvalidationReason::RuntimeEpochChanged,
            InvalidationReason::ConnectionChanged,
            InvalidationReason::ConfigRevisionChanged,
            InvalidationReason::TargetChanged,
        ]
    );
}

#[test]
fn the_target_rule_is_four_way_on_the_targets_own_connection_and_namespace() {
    let entry = entry();

    let mut schema = current();
    schema.target = target_at(Some("db"), Some("other"));
    assert_eq!(read_temporary_result(Some(&entry), &schema), None);

    let mut catalog = current();
    catalog.target = target_with("c1", Some("db"), Some("public"), Some("cat"));
    assert_eq!(read_temporary_result(Some(&entry), &catalog), None);

    let mut target_connection = current();
    target_connection.target = target_with("c9", Some("db"), Some("public"), None);
    let decision = check_temporary_result(&entry, &target_connection);
    assert!(!decision.valid);
    assert_eq!(decision.reasons, vec![InvalidationReason::TargetChanged]);
}

#[test]
fn a_missing_entry_reads_back_none() {
    assert_eq!(read_temporary_result::<i32>(None, &current()), None);
    let mut moved = current();
    moved.handle = handle_at("s2", "e2");
    moved.connection_id = "c2".to_string();
    assert_eq!(read_temporary_result::<i32>(None, &moved), None);
}

#[test]
fn is_provenance_current_compares_all_three_namespace_layers() {
    let mut schema = provenance_context();
    schema.target = target_at(Some("db"), Some("other"));
    assert!(!is_provenance_current(&provenance(), &schema));

    let mut catalog = provenance_context();
    catalog.target = target_with("c1", Some("db"), Some("public"), Some("cat"));
    assert!(!is_provenance_current(&provenance(), &catalog));
}

#[test]
fn is_provenance_current_ignores_the_targets_own_connection_id() {
    let mut target_connection = provenance_context();
    target_connection.target = target_with("c9", Some("db"), Some("public"), None);
    assert!(is_provenance_current(&provenance(), &target_connection));
}
