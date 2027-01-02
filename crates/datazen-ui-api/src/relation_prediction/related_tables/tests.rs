use super::super::from_table_schema::{DeclaredForeignKey, PredictionColumn, PredictionTable};
use super::*;


fn col(name: &str) -> PredictionColumn {
    PredictionColumn {
        name: name.to_string(),
        data_type: "integer".to_string(),
        nullable: false,
        indexed: false,
    }
}

fn declared_fk(
    columns: &[&str],
    referenced_table: &str,
    referenced_columns: &[&str],
) -> DeclaredForeignKey {
    DeclaredForeignKey {
        columns: columns.iter().map(|column| column.to_string()).collect(),
        referenced_table: referenced_table.to_string(),
        referenced_columns: referenced_columns
            .iter()
            .map(|column| column.to_string())
            .collect(),
    }
}

fn base_orders() -> PredictionTable {
    PredictionTable {
        id: "orders".to_string(),
        name: "orders".to_string(),
        schema: Some("public".to_string()),
        columns: vec![col("id"), col("user_id")],
        primary_key: vec!["id".to_string()],
        unique_column_sets: Vec::new(),
        declared_foreign_keys: Vec::new(),
    }
}

fn users() -> PredictionTable {
    PredictionTable {
        id: "users".to_string(),
        name: "users".to_string(),
        columns: vec![col("id")],
        ..base_orders()
    }
}

fn hint(name: &str, origin: RelatedTableOrigin, boost: i64, via: &str) -> RelatedTableHint {
    RelatedTableHint {
        name: name.to_string(),
        origin,
        boost,
        via: via.to_string(),
    }
}

#[test]
fn returns_nothing_for_no_loaded_tables() {
    assert_eq!(related_table_hints(&[]), Vec::new());
}

#[test]
fn surfaces_a_declared_foreign_key_target() {
    let orders = PredictionTable {
        declared_foreign_keys: vec![declared_fk(&["user_id"], "users", &["id"])],
        ..base_orders()
    };
    assert_eq!(
        related_table_hints(&[orders, users()]),
        vec![hint(
            "users",
            RelatedTableOrigin::Declared,
            DECLARED_RELATION_BOOST,
            "orders"
        )]
    );
}

#[test]
fn never_suggests_a_table_as_related_to_itself() {
    let self_ref = PredictionTable {
        declared_foreign_keys: vec![declared_fk(&["manager_id"], "orders", &["id"])],
        ..base_orders()
    };
    assert_eq!(related_table_hints(&[self_ref]), Vec::new());
}

#[test]
fn nudges_towards_a_predicted_target() {
    assert_eq!(
        related_table_hints(&[base_orders(), users()]),
        vec![hint(
            "users",
            RelatedTableOrigin::Predicted,
            PREDICTED_RELATION_BOOST,
            "orders"
        )]
    );
}

#[test]
fn prefers_the_declared_reason_when_both_apply() {
    let orders = PredictionTable {
        declared_foreign_keys: vec![declared_fk(&["user_id"], "users", &["id"])],
        ..base_orders()
    };
    let hints = related_table_hints(&[orders, users()]);
    assert_eq!(hints.len(), 1);
    assert_eq!(hints[0].origin, RelatedTableOrigin::Declared);
}

#[test]
fn drops_an_ambiguous_prediction_instead_of_ranking_a_coin_flip_first() {
    let legacy = PredictionTable {
        id: "person".to_string(),
        name: "person".to_string(),
        columns: vec![col("id")],
        ..base_orders()
    };
    let modern = PredictionTable {
        id: "people".to_string(),
        name: "people".to_string(),
        ..legacy.clone()
    };
    let rows = PredictionTable {
        id: "rows".to_string(),
        name: "rows".to_string(),
        columns: vec![col("id"), col("person_id")],
        ..base_orders()
    };
    assert_eq!(related_table_hints(&[legacy, modern, rows]), Vec::new());
}

#[test]
fn orders_the_strongest_hint_first() {
    let orders = PredictionTable {
        declared_foreign_keys: vec![declared_fk(&["user_id"], "users", &["id"])],
        ..base_orders()
    };
    let invoices = PredictionTable {
        id: "invoices".to_string(),
        name: "invoices".to_string(),
        columns: vec![col("id"), col("order_id")],
        ..base_orders()
    };
    let hints = related_table_hints(&[orders, users(), invoices]);
    assert_eq!(
        hints[0],
        hint(
            "users",
            RelatedTableOrigin::Declared,
            DECLARED_RELATION_BOOST,
            "orders"
        )
    );
    assert!(hints.contains(&hint(
        "orders",
        RelatedTableOrigin::Predicted,
        PREDICTED_RELATION_BOOST,
        "invoices"
    )));
}

#[test]
fn sorts_equal_boost_hints_by_name_ascending() {
    let w = PredictionTable {
        id: "w".to_string(),
        name: "w".to_string(),
        columns: vec![col("id"), col("zeta_id")],
        declared_foreign_keys: vec![declared_fk(&["zeta_id"], "zeta", &["id"])],
        ..base_orders()
    };
    let zeta = PredictionTable {
        id: "zeta".to_string(),
        name: "zeta".to_string(),
        columns: vec![col("id")],
        ..base_orders()
    };
    let m = PredictionTable {
        id: "m".to_string(),
        name: "m".to_string(),
        columns: vec![col("id"), col("beta_id")],
        declared_foreign_keys: vec![declared_fk(&["beta_id"], "beta", &["id"])],
        ..base_orders()
    };
    let beta = PredictionTable {
        id: "beta".to_string(),
        name: "beta".to_string(),
        columns: vec![col("id")],
        ..base_orders()
    };
    assert_eq!(
        related_table_hints(&[w, zeta, m, beta]),
        vec![
            hint(
                "beta",
                RelatedTableOrigin::Declared,
                DECLARED_RELATION_BOOST,
                "m"
            ),
            hint(
                "zeta",
                RelatedTableOrigin::Declared,
                DECLARED_RELATION_BOOST,
                "w"
            ),
        ]
    );
}

#[test]
fn keeps_the_first_hint_when_an_equal_boost_hint_arrives_second() {
    let w = PredictionTable {
        id: "w".to_string(),
        name: "w".to_string(),
        columns: vec![col("id"), col("x_id")],
        declared_foreign_keys: vec![declared_fk(&["x_id"], "x", &["id"])],
        ..base_orders()
    };
    let m = PredictionTable {
        id: "m".to_string(),
        name: "m".to_string(),
        columns: vec![col("id"), col("x_id")],
        declared_foreign_keys: vec![declared_fk(&["x_id"], "x", &["id"])],
        ..base_orders()
    };
    let x = PredictionTable {
        id: "x".to_string(),
        name: "x".to_string(),
        columns: vec![col("id")],
        ..base_orders()
    };
    assert_eq!(
        related_table_hints(&[w, m, x]),
        vec![hint(
            "x",
            RelatedTableOrigin::Declared,
            DECLARED_RELATION_BOOST,
            "w"
        )]
    );
}

#[test]
fn folds_names_so_quoting_differences_resolve_to_one_entry() {
    let map = related_table_boost_map(
        &[hint("Users", RelatedTableOrigin::Declared, 20, "orders")],
        |name| name.to_lowercase(),
    );
    assert_eq!(
        map.get("users"),
        Some(&hint("Users", RelatedTableOrigin::Declared, 20, "orders"))
    );
}

#[test]
fn keeps_the_strongest_hint_per_table() {
    let map = related_table_boost_map(
        &[
            hint("users", RelatedTableOrigin::Predicted, 12, "a"),
            hint("users", RelatedTableOrigin::Declared, 20, "b"),
            hint("users", RelatedTableOrigin::Predicted, 12, "c"),
        ],
        |name| name.to_string(),
    );
    assert_eq!(
        map.get("users"),
        Some(&hint("users", RelatedTableOrigin::Declared, 20, "b"))
    );
    assert_eq!(map.len(), 1);
}

#[test]
fn origin_as_str_pins_the_react_literals() {
    assert_eq!(RelatedTableOrigin::Declared.as_str(), "declared");
    assert_eq!(RelatedTableOrigin::Predicted.as_str(), "predicted");
}

#[test]
fn the_boost_constants_are_the_react_literals() {
    assert_eq!(DECLARED_RELATION_BOOST, 20);
    assert_eq!(PREDICTED_RELATION_BOOST, 12);

    let orders = PredictionTable {
        declared_foreign_keys: vec![declared_fk(&["user_id"], "users", &["id"])],
        ..base_orders()
    };
    assert_eq!(
        related_table_hints(&[orders, users()]),
        vec![hint("users", RelatedTableOrigin::Declared, 20, "orders")]
    );
}
