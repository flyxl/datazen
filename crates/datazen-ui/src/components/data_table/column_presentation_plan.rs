//! Column dialog adapter for the shared presentation plan.
//! The draft can be incomplete, while the runtime registry accepts validated
//! settings. Keep those two validation boundaries separate.

use std::rc::Rc;

use serde_json::Value;

use super::column_presentation_dialog::{
    validate_timestamp_options, ColumnPresentationOverride, PresentationSemanticKind,
    TimestampOptions, ValuePresentationSnapshot, TIMESTAMP_CONTRIBUTION_ID,
};
use crate::support::cell_types::{resolve_cell_type, CellTypeHints};
use crate::support::formatters::number_text;
use crate::support::value_presentation::{
    column_presentation as shared, contracts, presentation_plan as runtime,
    registry::ValuePresentationRegistry,
    timestamp_contribution::TIMESTAMP_CONTRIBUTION_CONFIG_VERSION,
    value_presentation_rules::find_first_matching_rule,
};
pub use runtime::{
    fallback_presentation_reason, ColumnPresentationPlan, ColumnPresentationStatus,
    PresentationEnvironmentSnapshot as PresentationEnvironment,
};
use shared::map_presentation_result;
pub use shared::ColumnPresentationPreview;

/// 表身份（TS 的 `Omit<ColumnSource, 'column'>`：列名不属于来源，
/// 调用时再拼；无来源即查询结果列，覆盖不可用）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColumnSource {
    pub connection_id: String,
    pub database: Option<String>,
    pub namespace: Option<String>,
    pub table: String,
}

/// 展示值（TS 的 `PresentationValue`：`null` / 数字 / 字符串 /
/// 布尔 / 数组 / 对象；`bigint` 在 JSON 层无对应，超大整数由宿主
/// 以十进制字符串传入，见 `timestampContribution.ts` 裁决 5）。
pub type PresentationValue = Value;

/// 计划输入的列（`PresentationPlanColumn`：TS 还可带 `cellType`，
/// 对话框调用处从不传，本片只从 `dataType` + `hints` 推导）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresentationPlanColumn {
    pub name: String,
    pub data_type: Option<String>,
    pub hints: Option<CellTypeHints>,
}

/// 表列覆盖键：`JSON.stringify([connectionId, database ?? null,
/// namespace ?? null, table, column])`，不做大小写归一；缺省字段
/// 用 null、空字符串保留为空串，二者键不同。
pub fn column_override_key(source: &ColumnSource, column: &str) -> String {
    runtime::column_override_key(&source.with_column(column))
}

impl ColumnSource {
    fn with_column<'a>(&'a self, column: &'a str) -> contracts::ColumnSource<'a> {
        contracts::ColumnSource {
            connection_id: &self.connection_id,
            database: self.database.as_deref(),
            namespace: self.namespace.as_deref(),
            table: &self.table,
            column,
        }
    }
}

impl PresentationPlanColumn {
    fn borrowed(&self) -> runtime::PresentationPlanColumn<'_> {
        runtime::PresentationPlanColumn {
            name: &self.name,
            data_type: self.data_type.as_deref(),
            hints: self.hints.as_ref(),
            cell_type: None,
        }
    }
}

/// 从快照取一列的当前覆盖：无来源（查询结果）或无条目时为 `inherit`。
pub fn column_override_from_snapshot(
    snapshot: &ValuePresentationSnapshot,
    source: Option<&ColumnSource>,
    column_name: &str,
) -> ColumnPresentationOverride {
    let Some(source) = source else {
        return ColumnPresentationOverride::Inherit;
    };
    snapshot
        .overrides
        .get(&column_override_key(source, column_name))
        .cloned()
        .unwrap_or(ColumnPresentationOverride::Inherit)
}

/// 剥离本列覆盖后的快照副本（T09-BUG-001）：键从复制的 overrides
/// 里删除（不是置 `undefined`），原快照不动；无来源列或本列无条目
/// 时返回原快照的克隆。
pub fn snapshot_without_column_override(
    snapshot: &ValuePresentationSnapshot,
    source: Option<&ColumnSource>,
    column_name: &str,
) -> ValuePresentationSnapshot {
    let Some(source) = source else {
        return snapshot.clone();
    };
    let key = column_override_key(source, column_name);
    if !snapshot.overrides.contains_key(&key) {
        return snapshot.clone();
    }
    let mut stripped = snapshot.clone();
    stripped.overrides.remove(&key);
    stripped
}

/// 语义种映射（`resolvePresentationSemanticKind`）：
/// datetime → zoned ? `instant` : `local-datetime`；date → `date`；
/// time → `time`；number → `number`；text / enum / uuid → `text`；
/// bool / json / bytes / unknown → `other`。
pub fn resolve_presentation_semantic_kind(
    data_type: Option<&str>,
    hints: Option<&CellTypeHints>,
) -> PresentationSemanticKind {
    runtime::semantic_kind(resolve_cell_type(data_type, hints), data_type, hints)
}

/// 按语义种给预览样本（PRD §3.2 双锚点；调用方有真实行值时优先用
/// 真实行值，本函数只在无行值时兜底）：
/// number → 1705316400000（Unix 毫秒锚点；秒/毫秒由用户显式选，
/// 不以位数自动决定）；instant → `'2026-01-15T14:30:00Z'`；
/// local-datetime → `'2026-01-15 14:30:00'`；date → `'2026-01-15'`；
/// time → `'14:30:00'`；text / other → `None`（无可预览的时间样本）。
pub fn fallback_sample_for_column(column: &PresentationPlanColumn) -> Option<PresentationValue> {
    shared::fallback_sample_for_column(&column.borrowed())
}

/// Keep JavaScript number formatting in the dialog (for example 1.0 → 1).
pub fn format_column_presentation_sample_value(value: &PresentationValue) -> String {
    match value {
        Value::Number(number) => number_text(number),
        _ => shared::format_column_presentation_sample_value(value),
    }
}

pub use crate::support::value_presentation::contracts::PresentationResult;

/// 时间引擎接线口（见模块头）：宿主传入的时间展示器 `present` ——
/// 生效配置 + 语义种 + 样本值 + 环境 → 展示结果。T253/T209/T274
/// 的时间引擎接上后由它注入；此前传 `None`，`ready` 计划按
/// `plan-error` 回退。
pub type TimestampPresenter = Rc<
    dyn Fn(
        &TimestampOptions,
        PresentationSemanticKind,
        &PresentationValue,
        &PresentationEnvironment,
    ) -> PresentationResult,
>;

struct PreviewTimestamp {
    options: TimestampOptions,
    kind: PresentationSemanticKind,
    environment: PresentationEnvironment,
    presenter: Option<TimestampPresenter>,
}

impl contracts::PreparedPresentation for PreviewTimestamp {
    fn present(&self, value: &PresentationValue) -> PresentationResult {
        match &self.presenter {
            Some(present) => present(&self.options, self.kind, value, &self.environment),
            None => PresentationResult::unchanged("plan-error"),
        }
    }
}

/// The preview knows how to prepare timestamps only. The runtime owns
/// routing, status, and the precedence of raw, custom, rule and global plans.
pub fn build_column_presentation_plan(
    column: &PresentationPlanColumn,
    source: Option<&ColumnSource>,
    snapshot: &ValuePresentationSnapshot,
    registry: &ValuePresentationRegistry,
    presenter: Option<&TimestampPresenter>,
) -> ColumnPresentationPlan {
    use runtime::PlanConfig;
    use ColumnPresentationStatus as Status;
    let source = source.map(|s| s.with_column(&column.name));
    let context = runtime::build_presentation_column_context(&column.borrowed(), source);
    let explicit = source.and_then(|s| snapshot.overrides.get(&runtime::column_override_key(&s)));
    runtime::resolve_plan(
        context,
        explicit,
        &snapshot.enabled_renderer_ids,
        |ctx| {
            if snapshot.rules.is_empty() {
                return None;
            }
            registry.get(TIMESTAMP_CONTRIBUTION_ID)?;
            let rule = find_first_matching_rule(&snapshot.rules, ctx)?;
            Some((&rule.name, &rule.options))
        },
        |id, config| {
            let contribution = registry.get(id).ok_or(Status::MissingRenderer)?;
            if id != TIMESTAMP_CONTRIBUTION_ID {
                return Err(Status::Error);
            }
            if !matches!(config, PlanConfig::Global) {
                debug_assert_eq!(
                    contribution.config_version(),
                    TIMESTAMP_CONTRIBUTION_CONFIG_VERSION
                );
            }
            let validate =
                |options| validate_timestamp_options(options).map_err(|_| Status::InvalidConfig);
            let options = match config {
                PlanConfig::Rule(options) => options.clone(),
                PlanConfig::Custom(options) => validate(options)?,
                PlanConfig::Global => {
                    let config = snapshot.configs.get(id).ok_or(Status::MissingConfig)?;
                    if config.config_version != u64::from(contribution.config_version()) {
                        return Err(Status::InvalidConfig);
                    }
                    validate(&config.config)?
                }
            };
            Ok(Box::new(PreviewTimestamp {
                options,
                kind: context.semantic_kind,
                environment: snapshot.environment.clone(),
                presenter: presenter.cloned(),
            }))
        },
    )
}

/// 列配置预览（与运行时同一条路，不另写解析）：
/// - `inherit`：先剥离本列仍存的覆盖再建计划并 `present(sample)` ——
///   预览的是清除覆盖后的结果（规则 / 全局默认），而不是仍存覆盖
///   的结果（T09-BUG-001）；
/// - `raw`：不调 presenter，直接 `unchanged`（原因 `raw-override`）；
/// - `custom`：贡献缺失 → `unavailable`；`validateConfig` 失败 →
///   `invalid` 与路径化问题；成功则经 presenter `present(sample)`
///   （无 presenter 时 `plan-error` 回退，见模块头）。
#[allow(clippy::too_many_arguments)]
pub fn compute_column_presentation_preview(
    candidate: &ColumnPresentationOverride,
    column: &PresentationPlanColumn,
    source: Option<&ColumnSource>,
    snapshot: &ValuePresentationSnapshot,
    sample: PresentationValue,
    registry: &ValuePresentationRegistry,
    presenter: Option<&TimestampPresenter>,
) -> ColumnPresentationPreview {
    match candidate {
        ColumnPresentationOverride::Inherit => {
            let stripped = snapshot_without_column_override(snapshot, source, &column.name);
            let plan =
                build_column_presentation_plan(column, source, &stripped, registry, presenter);
            map_presentation_result(plan.present(&sample), sample)
        }
        ColumnPresentationOverride::Raw => ColumnPresentationPreview::Unchanged {
            reason: Some("raw-override".to_owned()),
            sample,
        },
        ColumnPresentationOverride::Custom {
            renderer_id,
            options,
        } => {
            if registry.get(renderer_id).is_none() {
                return ColumnPresentationPreview::Unavailable { sample };
            }
            if renderer_id != TIMESTAMP_CONTRIBUTION_ID {
                // 见计划 c 分支：本片无法准备非时间贡献；预览按
                // S1 覆盖校验的同一 verdict 报 `invalid`。
                return ColumnPresentationPreview::Invalid {
                    problems: vec![super::column_presentation_dialog::problem(
                        "rendererId",
                        "unknown renderer",
                    )],
                    sample,
                };
            }
            match validate_timestamp_options(options) {
                Err(problems) => ColumnPresentationPreview::Invalid { problems, sample },
                Ok(options) => {
                    let semantic_kind = resolve_presentation_semantic_kind(
                        column.data_type.as_deref(),
                        column.hints.as_ref(),
                    );
                    let result = match presenter {
                        Some(presenter) => {
                            presenter(&options, semantic_kind, &sample, &snapshot.environment)
                        }
                        None => PresentationResult::unchanged("plan-error"),
                    };
                    map_presentation_result(result, sample)
                }
            }
        }
    }
}
