use crate::{ExplainPlanDetail, ExplainPlanNode};
use serde_json::Value;

const MYSQL_OPERATION_KEYS: &[&str] = &[
    "nested_loop",
    "grouping_operation",
    "ordering_operation",
    "duplicating_weedout",
    "materialized_from_subquery",
    "buffer_result",
    "hash_join",
];

fn is_record(value: &Value) -> Option<&serde_json::Map<String, Value>> {
    value.as_object()
}

fn format_value(value: &Value) -> String {
    match value {
        Value::Null => "NULL".into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}

fn parse_numeric(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse::<f64>().ok(),
        _ => None,
    }
}

fn parse_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.parse::<i64>().ok(),
        _ => None,
    }
}

fn parse_estimated_rows(value: &Value) -> Option<i64> {
    parse_i64(value).or_else(|| {
        let rows = parse_numeric(value)?;
        (rows.is_finite() && rows >= 0.0 && rows.fract() == 0.0 && rows < i64::MAX as f64)
            .then_some(rows as i64)
    })
}

fn parse_postgres_node(node: &serde_json::Map<String, Value>, id: &str) -> ExplainPlanNode {
    let node_type = node
        .get("Node Type")
        .and_then(|v| v.as_str())
        .unwrap_or("Plan");

    let suffix = ["Relation Name", "Index Name", "Alias"]
        .iter()
        .find_map(|key| node.get(*key).and_then(|v| v.as_str()));

    let label = match suffix {
        Some(name) => format!("{node_type} · {name}"),
        None => node_type.to_string(),
    };

    let details = node
        .iter()
        .filter(|(key, _)| {
            !matches!(
                key.as_str(),
                "Plans"
                    | "Node Type"
                    | "Total Cost"
                    | "Plan Rows"
                    | "Startup Cost"
                    | "Relation Name"
                    | "Index Name"
                    | "Alias"
            )
        })
        .map(|(key, value)| ExplainPlanDetail {
            key: key.clone(),
            value: format_value(value),
        })
        .collect();

    let children = node
        .get("Plans")
        .and_then(|v| v.as_array())
        .map(|plans| {
            plans
                .iter()
                .enumerate()
                .filter_map(|(index, child)| {
                    is_record(child)
                        .map(|child_obj| parse_postgres_node(child_obj, &format!("{id}.{index}")))
                })
                .collect()
        })
        .unwrap_or_default();

    ExplainPlanNode {
        id: id.to_string(),
        label,
        cost: node.get("Total Cost").and_then(parse_numeric),
        rows: node.get("Plan Rows").and_then(parse_i64),
        details,
        children,
    }
}

/// Normalize PostgreSQL `EXPLAIN (FORMAT JSON)` output into a driver-neutral plan tree.
pub fn normalize_postgres_explain_plan(plan_json: &Value) -> Option<ExplainPlanNode> {
    let root = plan_json.as_array()?.first()?;
    let plan = is_record(root)?.get("Plan")?;
    let plan_obj = is_record(plan)?;
    Some(parse_postgres_node(plan_obj, "pg"))
}

fn mysql_table_label(table: &serde_json::Map<String, Value>) -> String {
    let table_name = table
        .get("table_name")
        .and_then(|v| v.as_str())
        .unwrap_or("table");
    let access_type = table
        .get("access_type")
        .and_then(|v| v.as_str())
        .unwrap_or("access");
    format!("{access_type} → {table_name}")
}

fn mysql_table_details(table: &serde_json::Map<String, Value>) -> Vec<ExplainPlanDetail> {
    table
        .iter()
        .filter(|(key, _)| key.as_str() != "table_name" && key.as_str() != "access_type")
        .map(|(key, value)| ExplainPlanDetail {
            key: key.clone(),
            value: format_value(value),
        })
        .collect()
}

fn parse_mysql_block(block: &serde_json::Map<String, Value>, id: &str) -> Vec<ExplainPlanNode> {
    let mut nodes = Vec::new();

    if let Some(table) = block.get("table").and_then(is_record) {
        let cost = block
            .get("cost_info")
            .and_then(is_record)
            .and_then(|info| info.get("query_cost"))
            .and_then(parse_numeric);
        nodes.push(ExplainPlanNode {
            id: format!("{id}.table"),
            label: mysql_table_label(table),
            cost,
            rows: table.get("rows_examined_per_scan").and_then(parse_i64),
            details: mysql_table_details(table),
            children: Vec::new(),
        });
    }

    for key in MYSQL_OPERATION_KEYS {
        let Some(value) = block.get(*key) else {
            continue;
        };

        if *key == "nested_loop" {
            if let Some(items) = value.as_array() {
                for (index, item) in items.iter().enumerate() {
                    let Some(item_obj) = is_record(item) else {
                        continue;
                    };
                    let children = parse_mysql_block(item_obj, &format!("{id}.nl.{index}"));
                    match children.len() {
                        0 => {}
                        1 => nodes.push(children.into_iter().next().unwrap()),
                        _ => nodes.push(ExplainPlanNode {
                            id: format!("{id}.nl.{index}"),
                            label: "nested loop".into(),
                            cost: None,
                            rows: None,
                            details: Vec::new(),
                            children,
                        }),
                    }
                }
            }
            continue;
        }

        if let Some(value_obj) = is_record(value) {
            let children = parse_mysql_block(value_obj, &format!("{id}.{key}"));
            nodes.push(ExplainPlanNode {
                id: format!("{id}.{key}"),
                label: key.replace('_', " "),
                cost: value_obj
                    .get("cost_info")
                    .and_then(is_record)
                    .and_then(|info| info.get("query_cost"))
                    .and_then(parse_numeric),
                rows: None,
                details: Vec::new(),
                children,
            });
        }
    }

    nodes
}

fn parse_mysql_query_plan(value: &Value, id: &str) -> Option<ExplainPlanNode> {
    let plan = is_record(value)?;
    let label = plan.get("operation")?.as_str()?;
    let details = plan
        .iter()
        .filter(|(key, _)| {
            !matches!(
                key.as_str(),
                "operation" | "inputs" | "estimated_total_cost" | "estimated_rows"
            )
        })
        .map(|(key, value)| ExplainPlanDetail {
            key: key.clone(),
            value: format_value(value),
        })
        .collect();
    let children = plan
        .get("inputs")
        .and_then(Value::as_array)
        .map(|inputs| {
            inputs
                .iter()
                .enumerate()
                .filter_map(|(index, child)| {
                    parse_mysql_query_plan(child, &format!("{id}.{index}"))
                })
                .collect()
        })
        .unwrap_or_default();

    Some(ExplainPlanNode {
        id: id.to_string(),
        label: label.to_string(),
        cost: plan.get("estimated_total_cost").and_then(parse_numeric),
        rows: plan.get("estimated_rows").and_then(parse_estimated_rows),
        details,
        children,
    })
}

/// Normalize MySQL `EXPLAIN FORMAT=JSON` output into a driver-neutral plan tree.
pub fn normalize_mysql_explain_plan(plan_json: &Value) -> Option<ExplainPlanNode> {
    let plan = is_record(plan_json)?;
    if let Some(query_plan) = plan.get("query_plan") {
        return parse_mysql_query_plan(query_plan, "mysql");
    }

    let query_block = plan.get("query_block")?;
    let query_block_obj = is_record(query_block)?;
    let children = parse_mysql_block(query_block_obj, "mysql");
    if children.is_empty() {
        return None;
    }
    if children.len() == 1 {
        return Some(children.into_iter().next().unwrap());
    }
    Some(ExplainPlanNode {
        id: "mysql.root".into(),
        label: "query block".into(),
        cost: query_block_obj
            .get("cost_info")
            .and_then(is_record)
            .and_then(|info| info.get("query_cost"))
            .and_then(parse_numeric),
        rows: None,
        details: Vec::new(),
        children,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalize_postgres_explain_plan_parses_nested_nodes() {
        let plan = json!([{
            "Plan": {
                "Node Type": "Seq Scan",
                "Relation Name": "users",
                "Total Cost": 12.5,
                "Plan Rows": 100,
                "Filter": "id > 1",
                "Plans": [{
                    "Node Type": "Index Scan",
                    "Index Name": "users_pkey",
                    "Total Cost": 0.5
                }]
            }
        }]);

        let root = normalize_postgres_explain_plan(&plan).expect("plan tree");
        assert_eq!(root.label, "Seq Scan · users");
        assert_eq!(root.cost, Some(12.5));
        assert_eq!(root.rows, Some(100));
        assert_eq!(root.details.len(), 1);
        assert_eq!(root.children.len(), 1);
        assert_eq!(root.children[0].label, "Index Scan · users_pkey");
    }

    #[test]
    fn normalize_mysql_explain_plan_parses_query_block() {
        let plan = json!({
            "query_block": {
                "cost_info": { "query_cost": 3.2 },
                "table": {
                    "table_name": "users",
                    "access_type": "ALL",
                    "rows_examined_per_scan": 50
                }
            }
        });

        let root = normalize_mysql_explain_plan(&plan).expect("plan tree");
        assert_eq!(root.label, "ALL → users");
        assert_eq!(root.cost, Some(3.2));
        assert_eq!(root.rows, Some(50));
    }

    #[test]
    fn normalize_mysql_explain_plan_parses_json_schema_v2() {
        let plan = json!({
            "query_type": "select",
            "json_schema_version": "2.0",
            "query_plan": {
                "operation": "Nested loop inner join",
                "estimated_total_cost": 1.5,
                "estimated_rows": 4.0,
                "inputs": [{
                    "operation": "Index lookup on users using PRIMARY",
                    "table_name": "users",
                    "schema_name": "app",
                    "access_type": "index",
                    "estimated_total_cost": 0.2,
                    "estimated_rows": 2.0,
                    "used_columns": ["id"]
                }]
            }
        });

        let root = normalize_mysql_explain_plan(&plan).expect("MySQL JSON v2 plan tree");
        assert_eq!(root.label, "Nested loop inner join");
        assert_eq!(root.cost, Some(1.5));
        assert_eq!(root.rows, Some(4));
        assert_eq!(root.children.len(), 1);
        assert_eq!(
            root.children[0].label,
            "Index lookup on users using PRIMARY"
        );
        assert_eq!(root.children[0].cost, Some(0.2));
        assert_eq!(root.children[0].rows, Some(2));
        assert!(root.children[0]
            .details
            .iter()
            .any(|detail| detail.key == "schema_name" && detail.value == "app"));
    }
}
