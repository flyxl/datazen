//! Single-table comparison preview and DDL presentation.
use super::super::{
    compare::{diff_table_schemas, diff_table_schemas_ir},
    types::{normalize_dialect, resolve_table_for_dialect, TableColumnDiff},
};
use super::{
    fetch_target_table_schema, schema_catalog_database, ComparisonPreviewHost,
    SchemaDiffAdapterHost, SchemaDiffApiError, SchemaDiffEndpoint,
};
use datazen_driver_api::{CatalogReader, LegacyCatalogReader, SchemaMigration as _};
use serde::Serialize;

/// 单表对比结果：与桌面此前手工拼装的 JSON 逐键一致（camelCase，DDL
/// 可选键缺席时不出现）。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableSchemaComparison {
    pub table: String,
    pub missing_on_target: Vec<super::super::types::ColumnSnapshot>,
    pub extra_on_target: Vec<super::super::types::ColumnSnapshot>,
    pub added: Vec<super::super::types::ColumnSnapshot>,
    pub removed: Vec<super::super::types::ColumnSnapshot>,
    pub changed: Vec<super::super::types::ChangedColumnDiff>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_ddl: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_ddl: Option<String>,
}

/// Compare column-level schema differences for a single table.
pub async fn compare_table_schemas(
    source: &SchemaDiffEndpoint,
    target: &SchemaDiffEndpoint,
    source_table_name: &str,
    target_table_name: &str,
    source_schema: Option<&str>,
    target_schema: Option<&str>,
    adapters: &dyn SchemaDiffAdapterHost,
    preview: &dyn ComparisonPreviewHost,
) -> Result<TableSchemaComparison, SchemaDiffApiError> {
    let src_config = &source.config;
    let tgt_config = &target.config;
    let src_driver = source.driver.as_ref();
    let src_handle = &source.handle;
    let tgt_driver = target.driver.as_ref();
    let tgt_handle = &target.handle;

    let src_table = resolve_table_for_dialect(&src_config.database_type, source_table_name);
    let tgt_table = resolve_table_for_dialect(&tgt_config.database_type, target_table_name);

    // 表结构读取走窄契约，而不是整块驱动。
    let src_catalog = LegacyCatalogReader::new(src_driver);
    let src_schema_snapshot = src_catalog
        .get_table_schema(
            src_handle,
            &src_table,
            schema_catalog_database(&src_config.database_type, src_config.database.as_deref()),
            source_schema.or(src_config.schema.as_deref()),
        )
        .await?;
    let tgt_schema_snapshot = fetch_target_table_schema(
        tgt_driver,
        tgt_handle,
        &tgt_table,
        tgt_config.database.as_deref().unwrap_or_default(),
        target_schema.or(tgt_config.schema.as_deref()),
    )
    .await?;

    // Source = desired: missingOnTarget → ADD, extraOnTarget → DROP.
    // `added`/`removed` kept as aliases for one release.
    let mut source_ddl: Option<String> = None;
    let mut target_ddl: Option<String> = None;
    let mut ir_diff: Option<TableColumnDiff> = None;

    if let Some(comparison) =
        adapters.comparison_adapters(&src_config.database_type, &tgt_config.database_type)
    {
        let src_full_types = preview
            .full_column_types(
                comparison.source_of_source.as_ref(),
                src_driver,
                src_handle,
                &src_table,
            )
            .await;
        let tgt_full_types = if tgt_schema_snapshot.columns.is_empty() {
            None
        } else {
            preview
                .full_column_types(
                    comparison.source_of_target.as_ref(),
                    tgt_driver,
                    tgt_handle,
                    &tgt_table,
                )
                .await
        };

        let src_ir = comparison
            .source_of_source
            .table_to_ir(&src_schema_snapshot, src_full_types.as_ref());
        let tgt_ir = comparison
            .source_of_target
            .table_to_ir(&tgt_schema_snapshot, tgt_full_types.as_ref());
        ir_diff = Some(diff_table_schemas_ir(source_table_name, &src_ir, &tgt_ir));
        source_ddl = Some(preview.create_table_ddl(&src_ir, comparison.target_of_source.as_ref()));
        target_ddl = if tgt_ir.columns.is_empty() {
            None
        } else {
            Some(preview.create_table_ddl(&tgt_ir, comparison.target_of_target.as_ref()))
        };
    }

    let src_d = normalize_dialect(&src_config.database_type);
    let tgt_d = normalize_dialect(&tgt_config.database_type);
    let normalizer_holder = if src_d == tgt_d {
        // Type equivalence is a structural-migration rule; read it through the
        // narrow SchemaMigration contract instead of the whole driver.
        datazen_driver_api::create_driver(&tgt_d).and_then(|d| {
            datazen_driver_api::LegacySchemaMigration::new(d.as_ref()).type_normalizer()
        })
    } else {
        None
    };
    let normalizer = normalizer_holder.as_deref();

    let diff = ir_diff.unwrap_or_else(|| {
        diff_table_schemas(
            source_table_name,
            &src_schema_snapshot,
            &tgt_schema_snapshot,
            normalizer,
        )
    });

    tracing::info!(%source_table_name, %target_table_name, "compare_table_schemas OK");
    Ok(TableSchemaComparison {
        table: source_table_name.to_string(),
        missing_on_target: diff.missing_on_target,
        extra_on_target: diff.extra_on_target,
        added: diff.added,
        removed: diff.removed,
        changed: diff.changed,
        source_ddl,
        target_ddl,
    })
}
