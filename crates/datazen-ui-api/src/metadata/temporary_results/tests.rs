use super::*;
use crate::metadata::NamespaceTarget;

/// React fixture `handle(dbSession = 's1', epoch = 'e1')`, default arity.
fn handle() -> SessionHandle {
    handle_at("s1", "e1")
}

/// React fixture `handle(dbSession, epoch)`.
fn handle_at(db_session: &str, epoch: &str) -> SessionHandle {
    SessionHandle {
        db_session_id: db_session.to_string(),
        runtime_epoch: epoch.to_string(),
    }
}

/// React fixture `target(database = 'db', schema = 'public')`, default
/// arity: connection `c1`, namespace `db`/`public`, no object.
fn target() -> ExecutionTarget {
    target_at(Some("db"), Some("public"))
}

/// React fixture `target(database, schema)`: connection `c1`, the given
/// (nullable) database/schema layers, null catalog, empty path, no
/// object.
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

/// Supplementary fixture: an execution target with a caller-chosen
/// connection id and all three namespace layers settable. The React
/// fixtures never vary the target's own connectionId nor the catalog
/// layer, so the pins below build their moves through this instead of
/// `target_at` (which fixes connection `c1` and catalog `None`).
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

/// React fixture `provenance(overrides = {})`: the defaults only — the
/// invalidation describe block never passes overrides, and the defaults
/// are exactly the three fields the lean mirror keeps (`connectionId:
/// 'c1'`, `configRevision: 3`, `requestedTarget: target()`); React also
/// fills the audit-only fields with cast placeholders this mirror omits.
fn provenance() -> ResultProvenance {
    ResultProvenance::for_invalidation("c1".to_string(), crate::types::Counter(3), target())
}

/// React's bottom-of-file `verifiedProvenance()` helper: it just forwards
/// to `handle()`.
fn verified_provenance() -> SessionHandle {
    handle()
}

/// The describe block's shared `current` fixture: default handle,
/// connection `c1`, revision 3, default target.
fn current() -> CurrentCallContext {
    CurrentCallContext {
        handle: handle(),
        connection_id: "c1".to_string(),
        config_revision: 3,
        target: target(),
    }
}

/// The describe block's `{ originalHandle: handle(), provenance:
/// provenance(), value: 42 }` entry.
fn entry() -> TemporaryResult<i32> {
    TemporaryResult {
        original_handle: handle(),
        provenance: Some(provenance()),
        value: 42,
    }
}

/// React's `{ connectionId, configRevision, target }` slice, at the
/// fixture defaults.
fn provenance_context() -> CurrentProvenanceContext {
    CurrentProvenanceContext {
        connection_id: "c1".to_string(),
        config_revision: 3,
        target: target(),
    }
}

#[test]
fn drops_temp_results_when_the_runtime_epoch_changes() {
    // Port of 'drops temp results when the runtime epoch changes': the
    // check is invalid and the read is null once the epoch moves off
    // e1 — same db session s1.
    let entry = entry();
    let mut current = current();
    current.handle = handle_at("s1", "e2");
    assert!(!check_temporary_result(&entry, &current).valid);
    assert_eq!(read_temporary_result(Some(&entry), &current), None);
}

#[test]
fn drops_temp_results_when_the_db_session_changes() {
    // Port of 'drops temp results when the db session changes': same
    // epoch e1, db session moved off s1 — the handle rule fires on
    // either of its two fields.
    let entry = entry();
    let mut current = current();
    current.handle = handle_at("s2", "e1");
    assert_eq!(read_temporary_result(Some(&entry), &current), None);
}

#[test]
fn drops_temp_results_when_connection_or_config_revision_changes() {
    // Port of 'drops temp results when connection or config revision
    // changes': two independent provenance mismatches, each alone drops
    // the entry — connection c1→c2, then revision 3→4.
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
    // Port of 'drops temp results when the target namespace changes':
    // React's `verifiedProvenance()` helper rides in as the original
    // handle; the namespace database db→db2 is what drops the entry.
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
    // Port of 'accepts entries that match the current handle + config +
    // target': readTemporaryResult(entry, current) === 42.
    let entry = entry();
    assert_eq!(read_temporary_result(Some(&entry), &current()), Some(&42));
}

#[test]
fn is_provenance_current_classifies_old_provenance_as_stale() {
    // Port of 'isProvenanceCurrent classifies old provenance as stale':
    // the matching context reads true; revision 4, connection c2 and
    // target db2 each flip it stale (each from a fresh matching base).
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
    // Supplementary (no React case pins it): `provenance:
    // ResultProvenance | null` maps to `Option::None`, and the provenance
    // rules only run when provenance is on record — with no provenance,
    // connection/revision/target moves do not drop the entry, but a
    // handle move still does.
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
    // Supplementary (no React case pins it): the React suite only reads
    // `valid` / the null read, never the reasons list. Each single-rule
    // move must fire exactly its own literal — and only it — and an
    // everything-moved entry must report all four in the order the
    // rules run: handle → connection → config revision → target.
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
    // Supplementary (no React case pins it): the React fixture only
    // moves the namespace database layer, so the schema / catalog legs
    // and the target's own connectionId leg of the four-way comparison
    // are unpinned. Each alone must drop the entry.
    let entry = entry();

    let mut schema = current();
    schema.target = target_at(Some("db"), Some("other"));
    assert_eq!(read_temporary_result(Some(&entry), &schema), None);

    let mut catalog = current();
    catalog.target = target_with("c1", Some("db"), Some("public"), Some("cat"));
    assert_eq!(read_temporary_result(Some(&entry), &catalog), None);

    // The target's own connectionId is a dimension of the *target* rule:
    // moving it alone (caller-level connectionId untouched) fires
    // TargetChanged, not ConnectionChanged.
    let mut target_connection = current();
    target_connection.target = target_with("c9", Some("db"), Some("public"), None);
    let decision = check_temporary_result(&entry, &target_connection);
    assert!(!decision.valid);
    assert_eq!(decision.reasons, vec![InvalidationReason::TargetChanged]);
}

#[test]
fn a_missing_entry_reads_back_none() {
    // Supplementary (no React case pins it): React's `if (!entry) return
    // null;` — an absent entry reads back null regardless of how the
    // current context moved (the read must not inspect or demand the
    // entry at all).
    assert_eq!(read_temporary_result::<i32>(None, &current()), None);
    let mut moved = current();
    moved.handle = handle_at("s2", "e2");
    moved.connection_id = "c2".to_string();
    assert_eq!(read_temporary_result::<i32>(None, &moved), None);
}

#[test]
fn is_provenance_current_compares_all_three_namespace_layers() {
    // Supplementary (no React case pins it): the React case only moves
    // the database layer, so the schema and catalog legs of the
    // namespace comparison are unpinned. Each alone flips the verdict
    // stale.
    let mut schema = provenance_context();
    schema.target = target_at(Some("db"), Some("other"));
    assert!(!is_provenance_current(&provenance(), &schema));

    let mut catalog = provenance_context();
    catalog.target = target_with("c1", Some("db"), Some("public"), Some("cat"));
    assert!(!is_provenance_current(&provenance(), &catalog));
}

#[test]
fn is_provenance_current_ignores_the_targets_own_connection_id() {
    // Supplementary (no React case pins it): unlike the target rule in
    // `check_temporary_result`, `isProvenanceCurrent` deliberately does
    // not compare the target's own connectionId — the caller-level
    // connectionId comparison already covers that dimension (see the
    // fn docs). Moving the target's connectionId alone, caller-level
    // connection untouched, must leave the provenance classified
    // current.
    let mut target_connection = provenance_context();
    target_connection.target = target_with("c9", Some("db"), Some("public"), None);
    assert!(is_provenance_current(&provenance(), &target_connection));
}
