use super::*;

#[test]
fn named_integer_result_preserves_nulls_and_refuses_wrong_series_even_in_history() {
    let dir = tempfile::tempdir().unwrap();
    let root = File::open(dir.path()).unwrap();
    let id = Uuid::new_v4();
    let key = Key {
        widget_birth: [1; 32],
        workflow_revision: [3; 32],
        connection_store_revision: [5; 32],
        source_identity_digest: [7; 32],
    };
    let series = vec![
        TerminalSeries {
            column: "amount".into(),
            values: vec![None, Some(-3)],
        },
        TerminalSeries {
            column: "fee".into(),
            values: vec![Some(i64::MAX), Some(0)],
        },
    ];
    let good = Terminal::from_projection(id, key.clone(), vec![4, 9], series).unwrap();
    assert_eq!(good.version, 3);
    publish(&root, good).unwrap();
    drop(root);
    let root = File::open(dir.path()).unwrap();
    let record = read_record(&root, id, &key).unwrap();
    assert_eq!(record.integer_rows, vec![4, 9]);
    assert_eq!(record.series[0].values, vec![None, Some(-3)]);
    assert_eq!(record.series[1].values, vec![Some(i64::MAX), Some(0)]);
    assert_eq!(
        list_exact(&root, &key, &["amount".into(), "fee".into()]).unwrap()[0].row_count,
        2
    );
    assert_eq!(
        list_exact(&root, &key, &["fee".into(), "amount".into()]),
        Err(Error::WrongScope)
    );
    assert_eq!(list_exact(&root, &key, &[]), Err(Error::WrongScope));
    assert!(matches!(
        Terminal::from_projection(
            Uuid::new_v4(),
            key,
            vec![4, 9],
            vec![TerminalSeries {
                column: "amount".into(),
                values: vec![None]
            }]
        ),
        Err(Error::Invalid)
    ));
}

#[test]
fn restart_never_overwrites_and_refuses_other_revision_or_birth() {
    let dir = tempfile::tempdir().unwrap();
    let root = File::open(dir.path()).unwrap();
    let execution = Uuid::new_v4();
    let original = Key {
        widget_birth: [1; 32],
        workflow_revision: [3; 32],
        connection_store_revision: [5; 32],
        source_identity_digest: [7; 32],
    };
    publish(
        &root,
        Terminal::from_driver_success(execution, original.clone(), vec![Some(42)]).unwrap(),
    )
    .unwrap();
    drop(root);
    let root = File::open(dir.path()).unwrap();
    assert_eq!(read_exact(&root, execution, &original), Ok(vec![42]));
    assert_eq!(
        publish(
            &root,
            Terminal::from_driver_success(execution, original.clone(), vec![Some(99)]).unwrap()
        ),
        Err(Error::AlreadyRecorded)
    );
    assert_eq!(read_exact(&root, execution, &original), Ok(vec![42]));
    assert_eq!(
        read_exact(
            &root,
            execution,
            &Key {
                widget_birth: [2; 32],
                ..original.clone()
            }
        ),
        Err(Error::Unavailable)
    );
    assert_eq!(
        read_exact(
            &root,
            execution,
            &Key {
                workflow_revision: [4; 32],
                ..original.clone()
            }
        ),
        Err(Error::Unavailable)
    );
    assert_eq!(
        read_exact(
            &root,
            execution,
            &Key {
                connection_store_revision: [6; 32],
                ..original.clone()
            }
        ),
        Err(Error::Unavailable)
    );
    assert_eq!(
        read_exact(
            &root,
            execution,
            &Key {
                source_identity_digest: [8; 32],
                ..original.clone()
            }
        ),
        Err(Error::Unavailable)
    );
    let history = list_exact(&root, &original, &[]).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].execution, execution);
    assert_eq!(history[0].row_count, 1);
    let other = Key {
        widget_birth: [2; 32],
        ..original.clone()
    };
    assert!(list_exact(&root, &other, &[]).unwrap().is_empty());
    std::fs::rename(
        dir.path().join(event_name(&original, execution)),
        dir.path().join(event_name(&other, execution)),
    )
    .unwrap();
    assert_eq!(list_exact(&root, &other, &[]), Err(Error::WrongScope));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn the_persisted_history_index_returns_only_the_newest_fifty_for_its_scope() {
    let dir = tempfile::tempdir().unwrap();
    let root = File::open(dir.path()).unwrap();
    let scope = Key {
        widget_birth: [1; 32],
        workflow_revision: [2; 32],
        connection_store_revision: [3; 32],
        source_identity_digest: [4; 32],
    };
    let other = Key {
        widget_birth: [5; 32],
        ..scope.clone()
    };
    let mut ids = Vec::new();
    for at in 0..53 {
        let execution = Uuid::new_v4();
        let mut entry =
            Terminal::from_driver_success(execution, scope.clone(), vec![Some(at)]).unwrap();
        entry.completed_at_ms = at as u64 + 1;
        publish(&root, entry).unwrap();
        ids.push(execution);
    }
    let outside = Uuid::new_v4();
    let mut foreign =
        Terminal::from_driver_success(outside, other.clone(), vec![Some(999)]).unwrap();
    foreign.completed_at_ms = 1000;
    publish(&root, foreign).unwrap();
    drop(root);
    let root = File::open(dir.path()).unwrap();
    let actual = list_exact(&root, &scope, &[]).unwrap();
    assert_eq!(actual.len(), 50);
    assert!(actual
        .iter()
        .map(|row| row.execution)
        .eq(ids[3..].iter().rev().copied()));
    assert_eq!(
        list_exact(&root, &other, &[]).unwrap()[0].execution,
        outside
    );
    assert_eq!(
        read_exact(&root, ids[0], &scope).unwrap(),
        vec![0],
        "listing truncates the UI index, not the persisted archive"
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 54);
}
