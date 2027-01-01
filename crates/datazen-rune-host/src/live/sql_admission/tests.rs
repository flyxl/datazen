use super::*;
use crate::live::tests::opened_sqlite_adapter;
use datazen_driver_api::DriverCategory;

fn former_snapshot(session: &LiveSession) -> Option<QueuedSqlOwner> {
    if session.kv_epoch.is_some()
        || session.driver.as_ref()?.driver_category() != DriverCategory::Sql
    {
        return None;
    }
    let handle = session.handle.as_ref()?;
    Some(QueuedSqlOwner {
        connection: session.connection.clone()?,
        generation: session.generation,
        handle_id: handle.id.clone(),
        pool_id: handle.pool_id.clone(),
    })
}

fn formerly_matches(admission: &QueuedSqlAdmission, session: &LiveSession) -> bool {
    match admission {
        QueuedSqlAdmission::Legacy => true,
        QueuedSqlAdmission::Unavailable => false,
        QueuedSqlAdmission::ExactSql(expected) => &former_snapshot(session) == expected,
        QueuedSqlAdmission::ExactAsk {
            owner,
            default_database,
        } => {
            former_snapshot(session).as_ref() == Some(owner)
                && session.database.as_ref() == Some(default_database)
        }
    }
}

#[test]
fn borrowed_recheck_matches_owned_snapshot_on_real_sqlite_attachment() {
    let scratch = tempfile::tempdir().unwrap();
    let host = opened_sqlite_adapter(scratch.path(), "live.db", true);
    let seed = host.session.lock().unwrap();
    let attachment = || LiveSession {
        driver: seed.driver.clone(),
        handle: seed.handle.clone(),
        connection: seed.connection.clone(),
        generation: seed.generation,
        database: Some("expected".into()),
        ..Default::default()
    };

    let owner = || former_snapshot(&attachment()).unwrap();
    let admissions = [
        QueuedSqlAdmission::Legacy,
        QueuedSqlAdmission::Unavailable,
        QueuedSqlAdmission::ExactSql(None),
        QueuedSqlAdmission::ExactSql(Some(owner())),
        QueuedSqlAdmission::ExactAsk {
            owner: owner(),
            default_database: "expected".into(),
        },
    ];
    type Change = fn(&mut LiveSession);
    // In order: Legacy, Unavailable, ExactSql(None), ExactSql(Some), ExactAsk.
    let ok = [true, false, false, true, true];
    let stable_only = [true, false, false, true, false];
    let replaced = [true, false, false, false, false];
    let absent = [true, false, true, false, false];
    let cases: [(&str, Change, [bool; 5]); 10] = [
        ("same", |_| {}, ok),
        (
            "default changed",
            |live| live.database = Some("changed".into()),
            stable_only,
        ),
        ("missing default", |live| live.database = None, stable_only),
        ("generation", |live| live.generation += 1, replaced),
        (
            "profile",
            |live| live.connection = Some("another".into()),
            replaced,
        ),
        (
            "handle",
            |live| live.handle.as_mut().unwrap().id.push('_'),
            replaced,
        ),
        (
            "pool",
            |live| live.handle.as_mut().unwrap().pool_id.push('_'),
            replaced,
        ),
        ("no profile", |live| live.connection = None, absent),
        ("no handle", |live| live.handle = None, absent),
        ("KV epoch", |live| live.kv_epoch = Some(0), absent),
    ];
    for (category, change, expect) in cases {
        let mut live = attachment();
        change(&mut live);
        assert_eq!(
            QueuedSqlAdmission::snapshot(&live),
            former_snapshot(&live),
            "{category}"
        );
        let live = Mutex::new(live);
        for (admission, expected) in admissions.iter().zip(expect) {
            let prior = formerly_matches(admission, &live.lock().unwrap());
            assert_eq!(prior, expected, "{category}: old path");
            assert_eq!(
                admission.allows(&live),
                expected,
                "{category}: borrowed path"
            );
        }
    }
    let missing_driver = Mutex::new(LiveSession {
        driver: None,
        ..attachment()
    });
    for (admission, expected) in admissions.iter().zip(absent) {
        assert_eq!(admission.allows(&missing_driver), expected);
        assert_eq!(
            formerly_matches(admission, &missing_driver.lock().unwrap()),
            expected
        );
    }
}
