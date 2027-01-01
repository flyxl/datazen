use super::*;
use crate::history::QueryHistoryEntry;
use chrono::DateTime;

fn row(id: &str, owner: &str, database: &str, opaque: &str) -> Row {
    let entry = QueryHistoryEntry {
        id: id.into(),
        connection_id: owner.into(),
        database: database.into(),
        schema: None,
        sql: "synthetic SQL".into(),
        executed_at: DateTime::from_timestamp(0, 0).unwrap(),
        execution_time_ms: 0,
        rows_affected: None,
        success: true,
        error_message: None,
    };
    let mut wire = serde_json::to_value(&entry).unwrap();
    wire["untouchedUnknownField"] = opaque.into();
    Row {
        entry,
        raw: serde_json::to_vec(&wire).unwrap(),
    }
}

#[test]
fn counts_only_exact_reviewed_scope_and_keeps_opaque_input() {
    use ToolbarHistoryClearScope::*;
    let mut rows = [
        row("a", "ours", "main", "opaque original"),
        row("b", "ours", "archive", "preserve"),
        row("c", "theirs", "main", "preserve"),
    ];
    let before = rows.each_ref().map(|r| r.raw.clone());
    let current = CurrentExactDb("main".into());
    let first = candidates(&rows, "ours", &current).unwrap();
    assert_eq!(first.1, 1);
    assert_eq!(candidates(&rows, "ours", &AllForConnection).unwrap().1, 2);
    assert_eq!(candidates(&rows, "theirs", &AllForConnection).unwrap().1, 1);
    assert_eq!(rows.each_ref().map(|r| r.raw.clone()), before);

    rows[0] = row("a", "ours", "main", "opaque replaced");
    let replaced = candidates(&rows, "ours", &current).unwrap();
    assert_eq!(replaced.1, first.1);
    assert_ne!(
        replaced.0, first.0,
        "proof covers complete selected row bytes"
    );
}

#[test]
fn applies_only_exact_review_revision_and_preserves_other_raw_rows() {
    use ToolbarHistoryClearScope::*;
    let revision = Some((1, 2, 3, 4, 5, 6, 7));
    let mut rows = vec![
        row("keep-first", "theirs", "main", "opaque 1"),
        row("remove-only", "ours", "main", "opaque target"),
        row("keep-last", "ours", "archive", "opaque 2"),
    ];
    let before: Vec<_> = rows.iter().map(|r| r.raw.clone()).collect();
    let scope = CurrentExactDb("main".into());
    let (digest, count) = candidates(&rows, "ours", &scope).unwrap();
    assert!(
        apply_reviewed_scope(&mut rows, "ours", &scope, None, revision, digest, count).is_err()
    );
    assert!(apply_reviewed_scope(
        &mut rows,
        "ours",
        &AllForConnection,
        revision,
        revision,
        digest,
        count
    )
    .is_err());
    assert_eq!(
        rows.iter().map(|r| &r.raw).collect::<Vec<_>>(),
        before.iter().collect::<Vec<_>>()
    );

    rows[1] = row("remove-only", "ours", "main", "opaque revision drift");
    assert!(
        apply_reviewed_scope(&mut rows, "ours", &scope, revision, revision, digest, count)
            .is_err()
    );
    assert_eq!(rows.len(), 3);

    let (confirmed_digest, confirmed_count) = candidates(&rows, "ours", &scope).unwrap();
    assert_eq!(
        apply_reviewed_scope(
            &mut rows,
            "ours",
            &scope,
            revision,
            revision,
            confirmed_digest,
            confirmed_count
        )
        .unwrap(),
        (1, true)
    );
    assert_eq!(
        rows.iter().map(|r| &r.raw).collect::<Vec<_>>(),
        vec![&before[0], &before[2]]
    );

    let (all_digest, all_count) = candidates(&rows, "ours", &AllForConnection).unwrap();
    assert_eq!(
        apply_reviewed_scope(
            &mut rows,
            "ours",
            &AllForConnection,
            revision,
            revision,
            all_digest,
            all_count
        )
        .unwrap(),
        (1, true)
    );
    assert_eq!(
        rows[0].raw, before[0],
        "explicit All never removes another connection"
    );
}

#[test]
fn current_absence_never_widens_and_ambiguous_current_refuses() {
    use ToolbarHistoryClearScope::*;
    let rows = [
        row("a", "ours", "main", "kept"),
        row("b", "ours", " main ", "legacy ambiguous"),
        row("c", "theirs", "archive", "other owner"),
    ];
    assert_eq!(
        candidates(&rows, "ours", &CurrentExactDb("archive".into()))
            .unwrap()
            .1,
        0
    );
    assert!(candidates(&rows, "ours", &CurrentExactDb("main".into())).is_err());
    assert!(candidates(&rows, "ours", &CurrentExactDb(" main ".into())).is_err());
    assert!(candidates(&rows, "ours", &CurrentExactDb("/a/profile.sqlite".into())).is_err());
    assert!(candidates(&rows, "ours", &CurrentExactDb(String::new())).is_err());
    assert!(candidates(&rows, "", &AllForConnection).is_err());
    let no_current = candidates(&rows, "nobody", &CurrentExactDb("archive".into())).unwrap();
    let no_all = candidates(&rows, "nobody", &AllForConnection).unwrap();
    assert_eq!((no_current.1, no_all.1), (0, 0));
    assert_ne!(no_current.0, no_all.0, "even empty proofs bind their scope");
}
