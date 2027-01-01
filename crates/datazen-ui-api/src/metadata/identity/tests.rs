use super::*;

/// The example request used by the pinned-literal tests: identity
/// `conn-1` at revision 7 in session `sess-9`, an execution target on
/// namespace `app/public` with path `[a, b]` and object `table.users`
/// whose signature is `table`.
fn execution_input() -> MetadataIdentityInput {
    let namespace = NamespaceTarget::new(
        Some("app".to_string()),
        None,
        Some("public".to_string()),
        vec!["a".to_string(), "b".to_string()],
    );
    MetadataIdentityInput {
        connection_id: "conn-1".to_string(),
        config_revision: 7,
        db_session_id: "sess-9".to_string(),
        target: MetadataTarget::Execution(ExecutionTarget {
            connection_id: "conn-1".to_string(),
            namespace,
            object: Some(ObjectTarget::new("table", "users").with_signature("table")),
        }),
    }
}

#[test]
fn the_cache_key_pins_the_json_stringify_form() {
    // Literal captured from Node's JSON.stringify on the same input.
    assert_eq!(
        metadata_cache_key(&execution_input()),
        r#"["conn-1",7,"sess-9","app",null,"public",["a","b"],["table","users","table"]]"#
    );
}

#[test]
fn a_null_object_signature_serializes_as_null() {
    let mut input = execution_input();
    if let MetadataTarget::Execution(target) = &mut input.target {
        target.object = Some(ObjectTarget::new("table", "users"));
    }
    assert_eq!(
        metadata_cache_key(&input),
        r#"["conn-1",7,"sess-9","app",null,"public",["a","b"],["table","users",null]]"#
    );
}

#[test]
fn an_execution_target_without_object_serializes_the_trailing_null() {
    let mut input = execution_input();
    if let MetadataTarget::Execution(target) = &mut input.target {
        target.object = None;
    }
    assert_eq!(
        metadata_cache_key(&input),
        r#"["conn-1",7,"sess-9","app",null,"public",["a","b"],null]"#
    );
}

#[test]
fn a_bare_namespace_target_spells_the_same_key_as_objectless_execution() {
    let namespace = NamespaceTarget::new(
        Some("app".to_string()),
        None,
        Some("public".to_string()),
        vec!["a".to_string(), "b".to_string()],
    );
    // Same namespace, no object — and a *different* connection id on the
    // execution target, pinning that the target's own connection id
    // never enters the key (React reads input.connectionId instead).
    let execution = MetadataIdentityInput {
        connection_id: "conn-1".to_string(),
        config_revision: 7,
        db_session_id: "sess-9".to_string(),
        target: MetadataTarget::Execution(ExecutionTarget {
            connection_id: "other-conn".to_string(),
            namespace: namespace.clone(),
            object: None,
        }),
    };
    let bare = MetadataIdentityInput {
        connection_id: "conn-1".to_string(),
        config_revision: 7,
        db_session_id: "sess-9".to_string(),
        target: MetadataTarget::Namespace(namespace),
    };
    assert_eq!(
        metadata_cache_key(&execution),
        r#"["conn-1",7,"sess-9","app",null,"public",["a","b"],null]"#
    );
    assert_eq!(metadata_cache_key(&bare), metadata_cache_key(&execution));
    assert_eq!(
        metadata_batch_bucket(&bare),
        metadata_batch_bucket(&execution)
    );
}

#[test]
fn the_session_key_is_identity_config_session_only() {
    // Literal captured from Node's JSON.stringify on the same input.
    assert_eq!(
        metadata_session_key(&execution_input().session_identity()),
        r#"["conn-1",7,"sess-9"]"#
    );
}

#[test]
fn the_config_bucket_is_the_session_key() {
    let input = execution_input();
    assert_eq!(
        metadata_config_bucket(&input),
        metadata_session_key(&input.session_identity())
    );
    assert_eq!(metadata_config_bucket(&input), r#"["conn-1",7,"sess-9"]"#);
}

#[test]
fn the_batch_bucket_drops_the_object_but_keeps_the_namespace() {
    // Literal captured from Node's JSON.stringify on the same input.
    assert_eq!(
        metadata_batch_bucket(&execution_input()),
        r#"["conn-1",7,"sess-9","app",null,"public",["a","b"]]"#
    );
}

#[test]
fn two_objects_in_one_namespace_share_a_bucket_but_not_a_cache_key() {
    // The T031 contract in miniature: a batch may coalesce the two
    // object requests of one namespace, but each keeps its own cache
    // cell — differing in the object triple only.
    let first = execution_input();
    let mut second = execution_input();
    if let MetadataTarget::Execution(target) = &mut second.target {
        if let Some(object) = &mut target.object {
            object.name = "events".to_string();
        }
    }
    assert_eq!(
        metadata_batch_bucket(&first),
        metadata_batch_bucket(&second)
    );
    assert_ne!(metadata_cache_key(&first), metadata_cache_key(&second));
}

#[test]
fn absent_layers_and_an_empty_path_serialize_as_nulls_and_an_empty_array() {
    // Literal captured from Node's JSON.stringify: all-null namespace,
    // empty path (`[]`, not `null`), revision 0.
    let input = MetadataIdentityInput {
        connection_id: "c".to_string(),
        config_revision: 0,
        db_session_id: "s".to_string(),
        target: MetadataTarget::Namespace(NamespaceTarget::default()),
    };
    assert_eq!(
        metadata_cache_key(&input),
        r#"["c",0,"s",null,null,null,[],null]"#
    );
    // The batch bucket ends at the path array — no object element at all.
    assert_eq!(
        metadata_batch_bucket(&input),
        r#"["c",0,"s",null,null,null,[]]"#
    );
}

#[test]
fn the_revision_stays_a_bare_number_up_to_the_frontend_safe_ceiling() {
    // Counter travels the wire as a decimal string, but identity sees the
    // decoded JS number, so the key prints bare digits — not `"7"`. The
    // ceiling case (2^53) is the largest integer the frontend can hold.
    let mut input = MetadataIdentityInput {
        connection_id: "c".to_string(),
        config_revision: 7,
        db_session_id: "s".to_string(),
        target: MetadataTarget::Namespace(NamespaceTarget::default()),
    };
    assert_eq!(
        metadata_cache_key(&input),
        r#"["c",7,"s",null,null,null,[],null]"#
    );
    input.config_revision = 9_007_199_254_740_992;
    assert_eq!(
        metadata_cache_key(&input),
        r#"["c",9007199254740992,"s",null,null,null,[],null]"#
    );
}

#[test]
fn string_escaping_matches_json_stringify_byte_for_byte() {
    // Literal captured from Node's JSON.stringify on inputs carrying a
    // quote, a backslash, a newline, a C0 control character, and an empty
    // path segment: `"`, `\`, `\n` and `\u0001` must escape exactly as
    // JavaScript escapes them.
    let input = MetadataIdentityInput {
        connection_id: "i\"d\\x\ny".to_string(),
        config_revision: 0,
        db_session_id: "s\u{0001}z".to_string(),
        target: MetadataTarget::Namespace(NamespaceTarget::new(
            Some("d\"b".to_string()),
            None,
            None,
            vec!["p\"q\\r".to_string(), String::new()],
        )),
    };
    assert_eq!(
        metadata_cache_key(&input),
        r#"["i\"d\\x\ny",0,"s\u0001z","d\"b",null,null,["p\"q\\r",""],null]"#
    );
}

#[test]
fn every_dimension_isolates_the_cache_key() {
    // The P4 contract, exercised dimension by dimension: mutating any
    // single coordinate of the input must move the key.
    let base = metadata_cache_key(&execution_input());
    let mutated = |mutate: fn(&mut MetadataIdentityInput)| {
        let mut variant = execution_input();
        mutate(&mut variant);
        metadata_cache_key(&variant)
    };

    // identity: which persistent config asked.
    let key = mutated(|input| input.connection_id = "conn-2".to_string());
    assert_ne!(key, base);

    // configuration: which revision it saw.
    let key = mutated(|input| input.config_revision = 8);
    assert_ne!(key, base);

    // runtime session.
    let key = mutated(|input| input.db_session_id = "sess-10".to_string());
    assert_ne!(key, base);

    // target: each namespace layer.
    let key = mutated(|input| {
        if let MetadataTarget::Execution(target) = &mut input.target {
            target.namespace.database = Some("other".to_string());
        }
    });
    assert_ne!(key, base);

    let key = mutated(|input| {
        if let MetadataTarget::Execution(target) = &mut input.target {
            target.namespace.catalog = Some("cat".to_string());
        }
    });
    assert_ne!(key, base);

    let key = mutated(|input| {
        if let MetadataTarget::Execution(target) = &mut input.target {
            target.namespace.schema = Some("other".to_string());
        }
    });
    assert_ne!(key, base);

    // target: path content…
    let key = mutated(|input| {
        if let MetadataTarget::Execution(target) = &mut input.target {
            target.namespace.path = vec!["a".to_string(), "c".to_string()];
        }
    });
    assert_ne!(key, base);

    // …and path order (["a","b"] vs ["b","a"] are different targets).
    let key = mutated(|input| {
        if let MetadataTarget::Execution(target) = &mut input.target {
            target.namespace.path = vec!["b".to_string(), "a".to_string()];
        }
    });
    assert_ne!(key, base);

    // Layer order matters even when values are interchangeable: swapping
    // database and schema values must move the key.
    let key = mutated(|input| {
        if let MetadataTarget::Execution(target) = &mut input.target {
            target.namespace.database = Some("public".to_string());
            target.namespace.schema = Some("app".to_string());
        }
    });
    assert_ne!(key, base);

    // object: kind, name, and signature each isolate.
    let key = mutated(|input| {
        if let MetadataTarget::Execution(target) = &mut input.target {
            if let Some(object) = &mut target.object {
                object.kind = "view".to_string();
            }
        }
    });
    assert_ne!(key, base);

    let key = mutated(|input| {
        if let MetadataTarget::Execution(target) = &mut input.target {
            if let Some(object) = &mut target.object {
                object.name = "events".to_string();
            }
        }
    });
    assert_ne!(key, base);

    let key = mutated(|input| {
        if let MetadataTarget::Execution(target) = &mut input.target {
            if let Some(object) = &mut target.object {
                object.signature = None;
            }
        }
    });
    assert_ne!(key, base);
}
