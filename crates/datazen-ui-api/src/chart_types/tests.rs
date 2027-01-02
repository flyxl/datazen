use super::*;


fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

#[test]
fn chart_types_keep_the_react_literals() {
    let table = [
        (ChartType::Bar, "bar"),
        (ChartType::Line, "line"),
        (ChartType::Pie, "pie"),
        (ChartType::Scatter, "scatter"),
        (ChartType::Area, "area"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: ChartType = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(
            serde_json::to_value(parsed).ok(),
            Some(serde_json::json!(literal))
        );
    }
    assert_eq!(ChartType::default(), ChartType::Bar);
}

#[test]
fn aggregation_types_keep_the_react_literals() {
    let table = [
        (AggregationType::None, "none"),
        (AggregationType::Sum, "sum"),
        (AggregationType::Avg, "avg"),
        (AggregationType::Count, "count"),
        (AggregationType::Min, "min"),
        (AggregationType::Max, "max"),
        (AggregationType::DistinctCount, "distinct_count"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: AggregationType = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(
            serde_json::to_value(parsed).ok(),
            Some(serde_json::json!(literal))
        );
    }
    assert_eq!(AggregationType::default(), AggregationType::None);
}

#[test]
fn inferred_field_types_keep_the_react_literals() {
    let table = [
        (InferredFieldType::Numeric, "numeric"),
        (InferredFieldType::Datetime, "datetime"),
        (InferredFieldType::Categorical, "categorical"),
        (InferredFieldType::Boolean, "boolean"),
        (InferredFieldType::Unknown, "unknown"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: InferredFieldType = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(
            serde_json::to_value(parsed).ok(),
            Some(serde_json::json!(literal))
        );
    }
}

#[test]
fn sort_modes_keep_the_react_literals() {
    let table = [
        (ChartSortBy::XAsc, "x_asc"),
        (ChartSortBy::XDesc, "x_desc"),
        (ChartSortBy::YAsc, "y_asc"),
        (ChartSortBy::YDesc, "y_desc"),
        (ChartSortBy::None, "none"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: ChartSortBy = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(
            serde_json::to_value(parsed).ok(),
            Some(serde_json::json!(literal))
        );
    }
    assert_eq!(ChartSortBy::default(), ChartSortBy::None);
}

#[test]
fn default_chart_config_pins_the_react_constant() {
    let default = ChartConfig::default();
    assert_eq!(default.chart_type, ChartType::Bar);
    assert_eq!(default.x_axis, None);
    assert!(default.y_axes.is_empty());
    assert_eq!(default.group_by, None);
    assert_eq!(default.aggregation, AggregationType::None);
    assert_eq!(default.sort_by, ChartSortBy::None);
    assert!(default.show_legend);
    assert!(default.show_grid);
    assert!(!default.show_values);
    assert_eq!(default.color_scheme, "default");
    assert_eq!(default.time_domain, None);
    assert_eq!(default.time_ticks, None);
    assert_eq!(
        serde_json::to_value(&default).ok(),
        Some(serde_json::json!({
            "chartType": "bar",
            "xAxis": null,
            "yAxes": [],
            "groupBy": null,
            "aggregation": "none",
            "sortBy": "none",
            "showLegend": true,
            "showGrid": true,
            "showValues": false,
            "colorScheme": "default"
        }))
    );
}

#[test]
fn a_chart_config_round_trips_its_null_and_optional_states() {
    let full = ChartConfig {
        chart_type: ChartType::Line,
        x_axis: Some(String::from("ts")),
        y_axes: vec![String::from("cpu"), String::from("mem")],
        group_by: Some(String::from("host")),
        aggregation: AggregationType::Avg,
        sort_by: ChartSortBy::XDesc,
        show_legend: false,
        show_grid: false,
        show_values: true,
        color_scheme: String::from("ocean"),
        time_domain: Some((1_767_225_600_000.0, 1_767_225_660_000.0)),
        time_ticks: Some(vec![0.0, 1.5, 2.5]),
    };
    let wire = serde_json::json!({
        "chartType": "line",
        "xAxis": "ts",
        "yAxes": ["cpu", "mem"],
        "groupBy": "host",
        "aggregation": "avg",
        "sortBy": "x_desc",
        "showLegend": false,
        "showGrid": false,
        "showValues": true,
        "colorScheme": "ocean",
        "timeDomain": [1767225600000.0, 1767225660000.0],
        "timeTicks": [0.0, 1.5, 2.5]
    });
    assert_eq!(serde_json::to_value(&full).ok(), Some(wire.clone()));
    let back: ChartConfig = decode(wire);
    assert_eq!(back, full);

    let bare = ChartConfig {
        x_axis: None,
        group_by: None,
        time_domain: None,
        time_ticks: None,
        ..ChartConfig::default()
    };
    let bare_wire = serde_json::json!({
        "chartType": "bar",
        "xAxis": null,
        "yAxes": [],
        "groupBy": null,
        "aggregation": "none",
        "sortBy": "none",
        "showLegend": true,
        "showGrid": true,
        "showValues": false,
        "colorScheme": "default"
    });
    assert_eq!(serde_json::to_value(&bare).ok(), Some(bare_wire.clone()));
    let bare_back: ChartConfig = decode(bare_wire);
    assert_eq!(bare_back, bare);
}

#[test]
fn chart_fields_round_trip_their_optionality() {
    let wire = serde_json::json!({
        "name": "created_at",
        "dataType": "timestamp with time zone",
        "inferredType": "datetime",
        "distinctCount": 4096,
        "sampleValues": ["2026-01-01", 42, null]
    });
    let field: ChartField = decode(wire.clone());
    assert_eq!(field.name, "created_at");
    assert_eq!(field.data_type, "timestamp with time zone");
    assert_eq!(field.inferred_type, InferredFieldType::Datetime);
    assert_eq!(field.distinct_count, Some(4096));
    assert_eq!(field.sample_values.as_ref().map(Vec::len), Some(3));
    assert_eq!(serde_json::to_value(&field).ok(), Some(wire));

    let minimal = serde_json::json!({
        "name": "flag",
        "dataType": "bool",
        "inferredType": "boolean"
    });
    let field: ChartField = decode(minimal.clone());
    assert_eq!(field.inferred_type, InferredFieldType::Boolean);
    assert_eq!(field.distinct_count, None);
    assert_eq!(field.sample_values, None);
    assert_eq!(serde_json::to_value(&field).ok(), Some(minimal));
}

#[test]
fn a_recommendation_round_trips_its_null_shape() {
    let wire = serde_json::json!({
        "chartType": "scatter",
        "xAxis": null,
        "yAxes": ["latency_ms"],
        "groupBy": null,
        "aggregation": "distinct_count",
        "confidence": 0.8,
        "reason": "two numeric columns, no time axis"
    });
    let rec: ChartRecommendation = decode(wire.clone());
    assert_eq!(rec.chart_type, ChartType::Scatter);
    assert_eq!(rec.x_axis, None);
    assert_eq!(rec.y_axes, vec![String::from("latency_ms")]);
    assert_eq!(rec.group_by, None);
    assert_eq!(rec.aggregation, AggregationType::DistinctCount);
    assert_eq!(rec.confidence, 0.8);
    assert_eq!(rec.reason, "two numeric columns, no time axis");
    assert_eq!(serde_json::to_value(&rec).ok(), Some(wire));

    let wire = serde_json::json!({
        "chartType": "bar",
        "xAxis": "category",
        "yAxes": ["amount"],
        "groupBy": "region",
        "aggregation": "sum",
        "confidence": 0.65,
        "reason": "low-cardinality category axis"
    });
    let rec: ChartRecommendation = decode(wire.clone());
    assert_eq!(rec.x_axis.as_deref(), Some("category"));
    assert_eq!(rec.group_by.as_deref(), Some("region"));
    assert_eq!(serde_json::to_value(&rec).ok(), Some(wire));
}

#[test]
fn data_points_carry_dynamic_keys_in_deterministic_order() {
    let mut point = ChartDataPoint(BTreeMap::new());
    point
        .0
        .insert(String::from("y"), ChartDataPointValue::Number(7.5));
    point.0.insert(
        String::from("x"),
        ChartDataPointValue::Str(String::from("q1")),
    );
    point.0.insert(String::from("z"), ChartDataPointValue::Null);

    let mut same = ChartDataPoint(BTreeMap::new());
    same.0.insert(String::from("z"), ChartDataPointValue::Null);
    same.0.insert(
        String::from("x"),
        ChartDataPointValue::Str(String::from("q1")),
    );
    same.0
        .insert(String::from("y"), ChartDataPointValue::Number(7.5));
    assert_eq!(point, same);

    let keys: Vec<&str> = point.0.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["x", "y", "z"]);
    assert_eq!(
        point.0.get("x"),
        Some(&ChartDataPointValue::Str(String::from("q1")))
    );
    assert!(!point.0.contains_key("missing"));
}

#[test]
fn data_point_values_cover_the_string_number_null_union() {
    let wire = serde_json::json!({
        "category": "tools",
        "amount": 120.5,
        "note": null
    });
    let point: ChartDataPoint = decode(wire.clone());
    assert_eq!(
        point.0.get("category"),
        Some(&ChartDataPointValue::Str(String::from("tools")))
    );
    assert_eq!(
        point.0.get("amount"),
        Some(&ChartDataPointValue::Number(120.5))
    );
    assert_eq!(point.0.get("note"), Some(&ChartDataPointValue::Null));
    assert_eq!(serde_json::to_value(&point).ok(), Some(wire));

    let point: ChartDataPoint = decode(serde_json::json!({ "amount": 42 }));
    assert_eq!(
        point.0.get("amount"),
        Some(&ChartDataPointValue::Number(42.0))
    );

    let rejected = serde_json::from_value::<ChartDataPoint>(serde_json::json!({
        "flag": true
    }));
    assert!(rejected.is_err());
}


#[test]
fn the_chart_vocabulary_is_reexported_at_the_crate_root() {
    let config: crate::ChartConfig = crate::ChartConfig::default();
    assert_eq!(config.chart_type, crate::ChartType::Bar);
    assert_eq!(config.aggregation, crate::AggregationType::None);
    assert_eq!(config.sort_by, crate::ChartSortBy::None);

    let field: crate::ChartField = decode(serde_json::json!({
        "name": "flag",
        "dataType": "bool",
        "inferredType": "boolean"
    }));
    assert_eq!(field.inferred_type, crate::InferredFieldType::Boolean);

    let rec: crate::ChartRecommendation = decode(serde_json::json!({
        "chartType": "pie",
        "xAxis": null,
        "yAxes": ["amount"],
        "groupBy": null,
        "aggregation": "count",
        "confidence": 0.5,
        "reason": "one numeric column"
    }));
    assert_eq!(rec.chart_type, crate::ChartType::Pie);
    assert_eq!(rec.confidence, 0.5);

    let point: crate::ChartDataPoint = decode(serde_json::json!({ "amount": 1.0 }));
    assert_eq!(
        point.0.get("amount"),
        Some(&crate::ChartDataPointValue::Number(1.0))
    );
}

#[test]
fn the_literal_unions_are_closed() {
    for unknown in ["heatmap", "histogram", "table"] {
        let rejected = serde_json::from_value::<ChartType>(serde_json::json!(unknown));
        assert!(rejected.is_err());
    }
    let rejected = serde_json::from_value::<AggregationType>(serde_json::json!("average"));
    assert!(rejected.is_err());
    let rejected = serde_json::from_value::<InferredFieldType>(serde_json::json!("date"));
    assert!(rejected.is_err());
    let rejected = serde_json::from_value::<ChartSortBy>(serde_json::json!("asc"));
    assert!(rejected.is_err());
}
