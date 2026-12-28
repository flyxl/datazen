//! Verify the public schema diff identity key against the source UI's wire contract.
use datazen_ui::views::schema_diff::schema_diff_object_identity::{
    schema_diff_object_identity_key, SchemaDiffObjectIdentityVm, SchemaDiffObjectKindVm,
};

fn view(name: &str) -> SchemaDiffObjectIdentityVm {
    SchemaDiffObjectIdentityVm {
        kind: SchemaDiffObjectKindVm::View,
        schema: None,
        name: name.to_owned(),
        signature: None,
        target_schema: None,
        target_name: None,
    }
}

fn function(schema: &str, name: &str, signature: &str) -> SchemaDiffObjectIdentityVm {
    SchemaDiffObjectIdentityVm {
        kind: SchemaDiffObjectKindVm::Function,
        schema: Some(schema.to_owned()),
        name: name.to_owned(),
        signature: Some(signature.to_owned()),
        target_schema: None,
        target_name: None,
    }
}

fn trigger(target_name: &str) -> SchemaDiffObjectIdentityVm {
    SchemaDiffObjectIdentityVm {
        kind: SchemaDiffObjectKindVm::Trigger,
        schema: Some("public".to_owned()),
        name: "audit_row".to_owned(),
        signature: None,
        target_schema: Some("public".to_owned()),
        target_name: Some(target_name.to_owned()),
    }
}

/// React test 1: overloaded routines (same name, different signature)
/// and relation-bound triggers (same name, different target relation)
/// stay distinct — the reason the key exists.
#[test]
fn overloads_and_relation_bound_triggers_stay_distinct() {
    let integer_routine = function("public", "lookup_order", "integer");
    let text_routine = function("public", "lookup_order", "text");
    assert_ne!(
        schema_diff_object_identity_key(&integer_routine),
        schema_diff_object_identity_key(&text_routine)
    );
    let orders_trigger = trigger("orders");
    let users_trigger = trigger("users");
    assert_ne!(
        schema_diff_object_identity_key(&orders_trigger),
        schema_diff_object_identity_key(&users_trigger)
    );
}

/// React test 2: absent optional identity fields key the same as
/// explicit `null` fields. TypeScript needs the `?? null` fold for
/// that; `Option::None` already is the folded value — and the exact
/// wire form is pinned so the fold stays observable.
#[test]
fn absent_optionals_normalize_like_nulls() {
    assert_eq!(
        schema_diff_object_identity_key(&view("orders_view")),
        r#"["view",null,"orders_view",null,null,null]"#
    );
}

/// `?? null` normalizes only null/undefined: an empty-string optional
/// is a real value and must not collapse onto `null`.
#[test]
fn empty_string_optionals_stay_distinct_from_null() {
    let empty_schema = SchemaDiffObjectIdentityVm {
        schema: Some(String::new()),
        ..view("orders_view")
    };
    assert_eq!(
        schema_diff_object_identity_key(&empty_schema),
        r#"["view","","orders_view",null,null,null]"#
    );
    assert_ne!(
        schema_diff_object_identity_key(&empty_schema),
        schema_diff_object_identity_key(&view("orders_view"))
    );
}

/// The key is `JSON.stringify` byte for byte: compact separators,
/// double-quoted strings, `null` for the optionals.
#[test]
fn key_format_is_json_stringify() {
    assert_eq!(
        schema_diff_object_identity_key(&function("public", "lookup_order", "integer")),
        r#"["function","public","lookup_order","integer",null,null]"#
    );
    assert_eq!(
        schema_diff_object_identity_key(&trigger("orders")),
        r#"["trigger","public","audit_row",null,"public","orders"]"#
    );
}

/// Every identity field participates: changing any one of the six
/// slots changes the key, and the six single-field mutations stay
/// pairwise distinct (field order is part of the contract).
#[test]
fn every_field_participates() {
    let base = function("public", "lookup_order", "integer");
    let variants = [
        SchemaDiffObjectIdentityVm {
            kind: SchemaDiffObjectKindVm::Procedure,
            ..base.clone()
        },
        SchemaDiffObjectIdentityVm {
            schema: Some("sales".to_owned()),
            ..base.clone()
        },
        SchemaDiffObjectIdentityVm {
            name: "lookup_customer".to_owned(),
            ..base.clone()
        },
        SchemaDiffObjectIdentityVm {
            signature: Some("text".to_owned()),
            ..base.clone()
        },
        SchemaDiffObjectIdentityVm {
            target_schema: Some("public".to_owned()),
            ..base.clone()
        },
        SchemaDiffObjectIdentityVm {
            target_name: Some("orders".to_owned()),
            ..base
        },
    ];
    let base_key = schema_diff_object_identity_key(&SchemaDiffObjectIdentityVm {
        kind: SchemaDiffObjectKindVm::Function,
        schema: Some("public".to_owned()),
        name: "lookup_order".to_owned(),
        signature: Some("integer".to_owned()),
        target_schema: None,
        target_name: None,
    });
    let keys: std::collections::HashSet<String> = variants
        .iter()
        .map(schema_diff_object_identity_key)
        .collect();
    assert!(!keys.contains(&base_key));
    assert_eq!(keys.len(), variants.len());
}

/// The closed union's six kinds wire-spell to the React literals and
/// never collide for one name.
#[test]
fn the_six_kinds_are_distinct() {
    let kinds = [
        (SchemaDiffObjectKindVm::View, "view"),
        (SchemaDiffObjectKindVm::Function, "function"),
        (SchemaDiffObjectKindVm::Procedure, "procedure"),
        (SchemaDiffObjectKindVm::Trigger, "trigger"),
        (SchemaDiffObjectKindVm::Sequence, "sequence"),
        (SchemaDiffObjectKindVm::Type, "type"),
    ];
    let mut keys = std::collections::HashSet::new();
    for (kind, wire) in kinds {
        assert_eq!(kind.wire_str(), wire);
        keys.insert(schema_diff_object_identity_key(
            &SchemaDiffObjectIdentityVm {
                kind,
                schema: None,
                name: "thing".to_owned(),
                signature: None,
                target_schema: None,
                target_name: None,
            },
        ));
    }
    assert_eq!(keys.len(), 6);
}

/// JSON escaping matches `JSON.stringify` exactly: quotes and
/// backslashes escape, the five control short-escapes apply, other
/// control chars become lowercase `\u00xx`, non-ASCII stays raw
/// UTF-8 — and escaping is injective, so names differing only in
/// escapable characters never share a key.
#[test]
fn json_escaping_matches_json_stringify() {
    let key_of = |name: &str| schema_diff_object_identity_key(&view(name));
    assert_eq!(
        key_of("a\"b\\c"),
        r#"["view",null,"a\"b\\c",null,null,null]"#
    );
    assert_eq!(
        key_of("row\t1\n"),
        r#"["view",null,"row\t1\n",null,null,null]"#
    );
    assert_eq!(
        key_of("a\u{1}b"),
        r#"["view",null,"a\u0001b",null,null,null]"#
    );
    assert_eq!(
        key_of("订单视图"),
        r#"["view",null,"订单视图",null,null,null]"#
    );
    assert_ne!(key_of("weird\"name"), key_of("weird\\name"));
    assert_ne!(key_of("weird\"name"), key_of("weird\\\"name"));
}
