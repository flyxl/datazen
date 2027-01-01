use super::*;
fn owner(revision: u64) -> Owner {
    Owner { mount: 1, revision }
}
fn draft<'a>() -> Draft<'a> {
    Draft {
        is_ollama: true,
        endpoint: Some(OLLAMA),
        model: "test:local",
        uses_secret: false,
        has_extra: false,
    }
}
#[test]
fn distinct_actions_require_explicit_supported_draft() {
    let mut s = ModelActions::default();
    assert!(s.pending.is_none());
    assert!(matches!(
        s.click(
            owner(1),
            Action::Fetch,
            Draft {
                endpoint: None,
                ..draft()
            }
        ),
        Err(Refusal::Unsupported)
    ));
    assert!(matches!(
        s.click(
            owner(1),
            Action::Validate,
            Draft {
                endpoint: None,
                model: "",
                ..draft()
            }
        ),
        Err(Refusal::InvalidModel)
    ));
    for d in [
        Draft {
            uses_secret: true,
            ..draft()
        },
        Draft {
            endpoint: Some("http://localhost:11434/v1"),
            ..draft()
        },
        Draft {
            has_extra: true,
            ..draft()
        },
        Draft {
            is_ollama: false,
            ..draft()
        },
    ] {
        assert!(matches!(
            s.click(owner(1), Action::Fetch, d),
            Err(Refusal::Unsupported)
        ));
    }
    let job = s
        .click(
            owner(1),
            Action::Validate,
            Draft {
                endpoint: None,
                ..draft()
            },
        )
        .unwrap();
    assert_eq!(job.model.as_deref(), Some("test:local"));
    assert!(matches!(
        s.finish(owner(1), job.ticket, Ok(Outcome::CatalogReachable)),
        Some(Ok(Outcome::CatalogReachable))
    ));
}
#[test]
fn stale_repeated_closed_and_cross_action_replies_never_apply() {
    let mut s = ModelActions::default();
    let old = s.click(owner(1), Action::Fetch, draft()).unwrap();
    assert!(old.model.is_none());
    assert!(matches!(
        s.click(owner(1), Action::Validate, draft()),
        Err(Refusal::Busy)
    ));
    let new = s.click(owner(2), Action::Validate, draft()).unwrap();
    assert!(s.finish(owner(2), old.ticket, models(vec![])).is_none());
    assert!(matches!(
        s.finish(owner(2), new.ticket, models(vec![])),
        Some(Err(Refusal::Unavailable))
    ));
    assert!(s
        .finish(owner(2), new.ticket, Ok(Outcome::CatalogReachable))
        .is_none());
    let third = s.click(owner(2), Action::Fetch, draft()).unwrap();
    assert!(s.finish(owner(3), third.ticket, models(vec![])).is_none());
    let last = s.click(owner(3), Action::Fetch, draft()).unwrap();
    s.retire();
    assert!(s.finish(owner(3), last.ticket, models(vec![])).is_none());
}
#[test]
fn catalog_bounds_do_not_publish_partial_or_unsafe_options() {
    assert!(matches!(models(vec![]),Ok(Outcome::Models(rows)) if rows.is_empty()));
    assert!(
        matches!(models(vec!["本地:7b".into()]),Ok(Outcome::Models(rows)) if rows==["本地:7b"])
    );
    assert!(matches!(
        models(vec!["x".repeat(257)]),
        Err(Refusal::InvalidList)
    ));
    assert!(matches!(
        models(vec!["a\nb".into()]),
        Err(Refusal::InvalidList)
    ));
    assert!(matches!(
        models(vec!["x".into(), "x".into()]),
        Err(Refusal::InvalidList)
    ));
    assert!(matches!(
        models((0..513).map(|n| n.to_string())),
        Err(Refusal::InvalidList)
    ));
}
