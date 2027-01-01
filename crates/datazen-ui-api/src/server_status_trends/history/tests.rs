use serde_json::json;

use super::*;

fn test_record() -> StatusRecord {
    let mut record = StatusRecord::new();
    record.insert("uptimeSeconds".to_owned(), json!(100));
    record.insert("questionsCounter".to_owned(), json!(1000));
    record.insert("xactCommitCounter".to_owned(), json!("200"));
    record.insert("sessionTotal".to_owned(), json!(5));
    record.insert("sessionActive".to_owned(), json!(-1));
    record
}

#[test]
fn number_from_accepts_finite_numbers_and_numeric_strings() {
    assert_eq!(number_from(Some(&json!(12.5))), Some(12.5));
    assert_eq!(number_from(Some(&json!(" 42 "))), Some(42.0));
    assert_eq!(number_from(Some(&json!(true))), None);
    assert_eq!(number_from(Some(&Value::Null)), None);
    assert_eq!(number_from(Some(&json!(""))), None);
    assert_eq!(number_from(Some(&json!("oops"))), None);
    assert_eq!(number_from(None), None);
}

#[test]
fn first_sample_seeds_rates_with_lifetime_average() {
    let input = TrendUpdateInput {
        record: test_record(),
        now: 17_203,
        period_ms: Some(5_000),
        prev: TrendPrevSample::default(),
        history: HashMap::new(),
        statements: None,
    };
    let result = update_trend_history(&input);
    let qps = result.history.get("qps").expect("qps series exists");
    assert_eq!(qps.len(), 1);
    assert_eq!(qps[0].t, 15_000);
    assert_eq!(qps[0].v, 10.0);
    let commits = result
        .history
        .get("commits")
        .expect("commits series exists");
    assert_eq!(commits[0].v, 2.0);
    assert_eq!(result.prev.ts, 15_000);
    assert_eq!(
        result.prev.values.get("questionsCounter"),
        Some(&Some(1000.0))
    );
    assert_eq!(
        result.prev.values.get("xactCommitCounter"),
        Some(&Some(200.0))
    );
}

#[test]
fn subsequent_samples_diff_the_counter_and_clamp_negative_deltas() {
    let mut prev_values = HashMap::new();
    prev_values.insert("questionsCounter".to_owned(), Some(1_000.0));
    let input = TrendUpdateInput {
        record: test_record(),
        now: 25_000,
        prev: TrendPrevSample {
            ts: 20_000,
            values: prev_values,
        },
        history: HashMap::new(),
        statements: None,
        period_ms: Some(5_000),
    };
    let result = update_trend_history(&input);
    assert_eq!(result.history["qps"][0].v, 0.0);

    let mut record = test_record();
    record.insert("questionsCounter".to_owned(), json!(1_050));
    let input = TrendUpdateInput {
        record,
        now: 25_000,
        prev: TrendPrevSample {
            ts: 20_000,
            values: {
                let mut values = HashMap::new();
                values.insert("questionsCounter".to_owned(), Some(1_000.0));
                values
            },
        },
        history: HashMap::new(),
        statements: None,
        period_ms: Some(5_000),
    };
    let result = update_trend_history(&input);
    assert_eq!(result.history["qps"][0].v, 10.0);
}

#[test]
fn gauges_keep_non_negative_instant_values_only() {
    let input = TrendUpdateInput {
        record: test_record(),
        now: 10_000,
        prev: TrendPrevSample::default(),
        history: HashMap::new(),
        statements: None,
        period_ms: Some(5_000),
    };
    let result = update_trend_history(&input);
    assert_eq!(result.history["sessionTotal"][0].v, 5.0);
    assert!(!result.history.contains_key("sessionActive"));
}

#[test]
fn stale_history_points_are_dropped_and_capped() {
    let mut history = HashMap::new();
    history.insert(
        "qps".to_owned(),
        vec![
            TrendPoint { t: 0, v: 1.0 },
            TrendPoint { t: 200_000, v: 2.0 },
        ],
    );
    let input = TrendUpdateInput {
        record: test_record(),
        now: 3_700_000,
        prev: TrendPrevSample::default(),
        history,
        statements: None,
        period_ms: Some(5_000),
    };
    let result = update_trend_history(&input);
    let qps = &result.history["qps"];
    assert_eq!(qps.len(), 2);
    assert_eq!(qps[0].t, 200_000);
    assert_eq!(qps[1].t, 3_700_000);
}

#[test]
fn command_series_use_statement_counters_and_store_baselines() {
    let mut record = test_record();
    record.insert("uptimeSeconds".to_owned(), json!(10));
    let statements = json!({"select": 100, "insert": 20, "update": "garbage", "delete": 5});
    let input = TrendUpdateInput {
        record,
        now: 10_000,
        prev: TrendPrevSample::default(),
        history: HashMap::new(),
        statements: Some(statements),
        period_ms: Some(5_000),
    };
    let result = update_trend_history(&input);
    assert_eq!(result.history["cmd_select"][0].v, 10.0);
    assert_eq!(result.history["cmd_delete"][0].v, 0.5);
    assert!(!result.history.contains_key("cmd_update"));
    assert_eq!(result.prev.values.get("__stmt_select"), Some(&Some(100.0)));

    let statements = json!({"select": 130, "insert": 20, "update": 0, "delete": 5});
    let mut prev_values = HashMap::new();
    prev_values.insert("__stmt_select".to_owned(), Some(100.0));
    let input = TrendUpdateInput {
        record: {
            let mut value = test_record();
            value.insert("uptimeSeconds".to_owned(), json!(10));
            value
        },
        now: 15_000,
        prev: TrendPrevSample {
            ts: 10_000,
            values: prev_values,
        },
        history: HashMap::new(),
        statements: Some(statements),
        period_ms: Some(5_000),
    };
    let result = update_trend_history(&input);
    assert_eq!(result.history["cmd_select"][0].v, 6.0);
    assert_eq!(result.history["cmd_insert"][0].v, 2.0);
}
