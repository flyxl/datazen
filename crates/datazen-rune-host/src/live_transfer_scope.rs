use datazen::migration::data_transfer::{
    model::{Endpoint, TableMapping},
    recordset::{
        build_source_scope_for_driver, count_scoped_rows_sql, parse_scoped_row_count, SourceScope,
    },
    SourceFilter,
};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver, TableSchema};
use datazen_ui_api::native_transfer_scope::{SourceSelection, SourceSelectionReview};

pub(super) fn apply(mapping: &mut TableMapping, selection: &SourceSelection) -> Result<(), String> {
    mapping.source_filter = selection
        .predicate
        .as_ref()
        .map(serde_json::to_value)
        .transpose()
        .map_err(|_| "The source row filter is invalid.")?
        .map(SourceFilter);
    mapping.recordset = selection
        .recordset
        .clone()
        .map(|range| range.with_wire::<false>());
    Ok(())
}

pub(super) fn read(mapping: &TableMapping) -> Result<SourceSelection, String> {
    let predicate = mapping
        .source_filter
        .as_ref()
        .map(|filter| {
            serde_json::from_value::<datazen_ui_api::native_transfer_scope::Predicate>(
                filter.0.clone(),
            )
        })
        .transpose()
        .map_err(|_| "The saved source row filter is invalid.")?;
    if predicate.as_ref().is_some_and(|predicate| {
        predicate.filters.iter().any(|condition| {
            use datazen_ui_api::FilterOperator::*;
            !matches!(
                condition.operator,
                Eq | Ne | Gt | Lt | Gte | Lte | Like | In | IsNull | IsNotNull
            )
        })
    }) {
        return Err("The saved row filter uses an unsupported operator.".into());
    }
    let recordset = mapping
        .recordset
        .clone()
        .map(|range| range.with_wire::<true>());
    Ok(SourceSelection {
        predicate,
        recordset,
    })
}

pub(super) fn validate(
    mapping: &TableMapping,
    schema: &TableSchema,
    driver: &dyn DatabaseDriver,
) -> Result<SourceScope, String> {
    build_source_scope_for_driver(
        schema,
        mapping.source_filter.as_ref(),
        mapping.recordset.as_ref(),
        driver,
    )
    .map_err(|_| {
        "Check the source row filter and recordset range against the selected table.".into()
    })
}

pub(super) async fn summarize(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    endpoint: &Endpoint,
    mapping: &TableMapping,
    scope: SourceScope,
    approximate: Option<u64>,
) -> Result<SourceSelectionReview, String> {
    let filtered = mapping.source_filter.is_some() || mapping.recordset.is_some();
    let estimated_rows = if filtered {
        let sql = count_scoped_rows_sql(driver, endpoint, &mapping.source_table, &scope);
        let result = driver
            .query_with_params(handle, &sql, &scope.count_params)
            .await
            .map_err(|_| "Could not count rows in the selected source scope.")?;
        let value = result
            .rows
            .first()
            .and_then(|row| row.first())
            .and_then(Option::as_ref);
        Some(
            parse_scoped_row_count(
                value,
                mapping
                    .recordset
                    .as_ref()
                    .and_then(|recordset| recordset.limit),
            )
            .map_err(|_| "Could not count rows in the selected source scope.")?,
        )
    } else {
        approximate
    };
    Ok(SourceSelectionReview {
        estimated_rows,
        predicate: scope.where_sql,
        recordset: scope.recordset_sql,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::native_transfer_scope::Recordset;

    #[test]
    fn typed_transfer_recordset_roundtrip_keeps_both_profile_wires() {
        for text in [
            r#"{"orderBy":"id","start":{"value":9007199254740993},"limit":18446744073709551615}"#,
            r#"{"tupleRange":{"columns":["tenant","id"],"start":{"values":["0001",9007199254740993],"inclusive":false}}}"#,
        ] {
            let selection = SourceSelection {
                recordset: Some(serde_json::from_str::<Recordset>(text).unwrap()),
                ..Default::default()
            };
            let mut mapping = TableMapping::auto("records");
            apply(&mut mapping, &selection).unwrap();
            assert_eq!(
                mapping.recordset,
                selection.recordset.clone().map(|r| r.with_wire::<false>())
            );
            assert_eq!(read(&mapping).unwrap(), selection);
            apply(&mut mapping, &SourceSelection::default()).unwrap();
            assert!(mapping.recordset.is_none());
        }
    }
}
