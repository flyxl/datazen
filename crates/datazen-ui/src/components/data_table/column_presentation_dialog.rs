//! 表格列显示草稿、预览和保存前的校验。
//! 列对话框与全局规则共用选项和存储类型。列草稿仍保留未提交的时区输入，
//! 保存时再验证并按列覆盖协议生成配置。

use std::collections::HashMap;

use serde_json::Value;

// 校验镜像的实现在同目录的 `column_presentation_validation.rs`；这里
// 重导出，S2 与测试只从本模块一个入口导入。
pub use super::column_presentation_validation::{
    problem, validate_column_presentation_override, validate_timestamp_options, ValidationProblem,
};

/// `datazen.timestamp`（`lib/valuePresentation/timestampContribution.ts`）。
pub use crate::support::value_presentation::timestamp_contribution::TIMESTAMP_CONTRIBUTION_ID;

/// 草稿里 IANA 名缺省时的占位（React 硬编码 `'Asia/Shanghai'` 四处，
//  这里只写一次；它是输入框的初始值，不是校验通过的保证）。
pub const DEFAULT_DISPLAY_IANA_NAME: &str = "Asia/Shanghai";

/// 面板模式：跟随规则 / 原始值 / 时间（custom）。
// S1 只读 mode；S2（对话框）构造各模式的草稿。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentationMode {
    Inherit,
    Raw,
    Custom,
}

pub use crate::components::presentation_choices::{
    InterpretationChoice, SourceTimeZoneChoice, TimeZoneKindChoice,
};
pub use crate::support::value_presentation::{
    contracts::{ColumnPresentationOverride, SemanticKind as PresentationSemanticKind},
    timestamp_config::{
        FormatSerde as TimestampOutputFormat, TimestampInterpretation, TimestampOptions,
        UnixUnitSerde as UnixUnit,
    },
    timestamp_format::{is_valid_iana_time_zone_name, TimeZoneSpec},
};

/// 面板草稿：模式 + 时间选项的表单状态（IANA 名为原始输入，保存时 trim）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnPresentationDraft {
    pub mode: PresentationMode,
    pub interpretation: InterpretationChoice,
    pub format: TimestampOutputFormat,
    pub display_time_zone_kind: TimeZoneKindChoice,
    pub display_iana_name: String,
    pub source_time_zone_kind: SourceTimeZoneChoice,
    pub source_iana_name: String,
}

/// 已验证的版本化配置快照（`VersionedPresentationConfig`）。
/// `config` 是原始 JSON（`PresentationConfigValue`），宿主在边界交给
/// 目标贡献的 `validateConfig` 验证。
// S2 / 宿主构建快照；S1 只读 `configs`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionedPresentationConfig {
    pub config_version: u64,
    pub config: Value,
}

/// 展示快照的 S1 最小镜像：只有 [`global_timestamp_options_from_snapshot`]
/// 读到的 `configs`；S2 需要 `revision` / `environment` /
/// `enabledRendererIds` / `overrides` / `rules` 时再扩。
///
/// S2 已扩（T054-S2）：`revision` / `environment` /
/// `enabled_renderer_ids` / `overrides` / `rules` 全部就位 ——
/// 规则与环境类型的定义在同目录的 `column_presentation_plan.rs`
/// （计划层），本模块只存字段，不解释它们。
// S2 / 宿主构建快照；S1 只读 `configs`。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValuePresentationSnapshot {
    pub revision: u64,
    pub environment: super::column_presentation_plan::PresentationEnvironment,
    pub configs: HashMap<String, VersionedPresentationConfig>,
    pub enabled_renderer_ids: Vec<String>,
    pub overrides: HashMap<String, ColumnPresentationOverride>,
    pub rules: Vec<crate::support::value_presentation::value_presentation_rules::ValuePresentationRule>,
}

// ---------------------------------------------------------------------------
// 小守卫（React 的 `isInterpretationChoice` / `isOutputFormat` /
// `isTimeZoneKindChoice` / `isSourceTimeZoneChoice`；S2 的 Select `onChange`
// 先守卫再更新草稿）
// ---------------------------------------------------------------------------

/// `value` 是合法的 [`InterpretationChoice`] 字符串吗？
pub fn is_interpretation_choice(value: &str) -> bool {
    InterpretationChoice::from_str(value).is_some()
}

/// `value` 是合法的 [`TimestampOutputFormat`] 字符串吗？
pub fn is_output_format(value: &str) -> bool {
    TimestampOutputFormat::from_str(value).is_some()
}

/// `value` 是合法的 [`TimeZoneKindChoice`] 字符串吗？
pub fn is_time_zone_kind_choice(value: &str) -> bool {
    TimeZoneKindChoice::from_str(value).is_some()
}

/// `value` 是合法的 [`SourceTimeZoneChoice`] 字符串吗？
pub fn is_source_time_zone_choice(value: &str) -> bool {
    SourceTimeZoneChoice::from_str(value).is_some()
}

// ---------------------------------------------------------------------------
// 草稿 → 配置 / 覆盖
// ---------------------------------------------------------------------------

use crate::components::presentation_choices::time_zone_spec;

/// Unix timestamps are absolute. Ignore hidden source zone fields.
pub fn draft_to_timestamp_options(draft: &ColumnPresentationDraft) -> TimestampOptions {
    let display_time_zone = time_zone_spec(draft.display_time_zone_kind, &draft.display_iana_name);
    // Unix 数值本身无墙上时间语义，不带源时区。
    let source_time_zone = match draft.interpretation {
        InterpretationChoice::UnixSeconds | InterpretationChoice::UnixMilliseconds => None,
        _ => draft.source_time_zone_kind.spec(&draft.source_iana_name),
    };
    TimestampOptions {
        interpretation: draft.interpretation.into(),
        format: draft.format,
        display_time_zone,
        source_time_zone,
    }
}

/// 草稿 → 列覆盖（非 custom 模式不带 options）。
pub fn draft_to_column_override(draft: &ColumnPresentationDraft) -> ColumnPresentationOverride {
    match draft.mode {
        PresentationMode::Inherit => ColumnPresentationOverride::Inherit,
        PresentationMode::Raw => ColumnPresentationOverride::Raw,
        PresentationMode::Custom => ColumnPresentationOverride::Custom {
            renderer_id: TIMESTAMP_CONTRIBUTION_ID.to_owned(),
            options: draft_to_timestamp_options(draft).to_json(),
        },
    }
}

// ---------------------------------------------------------------------------
// 草稿校验与还原
// ---------------------------------------------------------------------------

/// 草稿校验（保存与预览共用）：IANA 名 trim 后判格式与已知性
/// （T07 裁决：名内空白非法）；其余走 [`validate_timestamp_options`] 与
/// [`validate_column_presentation_override`]。返回问题列表，空即合法。
///
/// 有问题先返 IANA 问题，再走两层校验 —— 与 React 的返回顺序一致。
///
/// `is_known_time_zone` 是已知性检查的接线口（TS 用 Intl；本 crate
/// 无时区数据库，调用方传入平台检查；见模块头「依赖盘点」）。
pub fn validate_column_presentation_draft(
    draft: &ColumnPresentationDraft,
    is_known_time_zone: &dyn Fn(&str) -> bool,
) -> Vec<ValidationProblem> {
    if draft.mode != PresentationMode::Custom {
        return Vec::new();
    }
    let mut problems: Vec<ValidationProblem> = Vec::new();
    let check_iana =
        |kind_is_iana: bool, name: &str, path: &str, problems: &mut Vec<ValidationProblem>| {
            if !kind_is_iana {
                return;
            }
            let trimmed = name.trim();
            if trimmed.is_empty() || !is_valid_iana_time_zone_name(trimmed) {
                problems.push(problem(path, "expected a valid IANA time zone name"));
            } else if !is_known_time_zone(trimmed) {
                problems.push(problem(path, "unknown time zone name"));
            }
        };
    check_iana(
        draft.display_time_zone_kind == TimeZoneKindChoice::Iana,
        &draft.display_iana_name,
        "displayTimeZone.name",
        &mut problems,
    );
    if matches!(
        draft.interpretation,
        InterpretationChoice::Text | InterpretationChoice::Native
    ) {
        check_iana(
            draft.source_time_zone_kind == SourceTimeZoneChoice::Iana,
            &draft.source_iana_name,
            "sourceTimeZone.name",
            &mut problems,
        );
    }
    if !problems.is_empty() {
        return problems;
    }
    match validate_timestamp_options(&draft_to_timestamp_options(draft).to_json()) {
        Ok(_) => {}
        Err(option_problems) => return option_problems,
    }
    match validate_column_presentation_override(&draft_to_column_override(draft).to_json()) {
        Ok(_) => {}
        Err(override_problems) => return override_problems,
    }
    Vec::new()
}

/// 从当前覆盖 + 全局默认还原草稿（面板每次打开时重建）。
///
/// - `number` 种默认显式选 Unix 毫秒（下拉里可见、可改，不是按位数推断）；
///   原生时间列与其余列默认 `native`（预览会说明不适用）；
/// - `format` 默认全局值，否则 `iso-tz`；展示 IANA 默认
///   `Asia/Shanghai`；源时区默认无；
/// - `custom` 模式下非法 options 时回落到 base + `custom`。
pub fn draft_from_column_override(
    current: &ColumnPresentationOverride,
    global_options: Option<&TimestampOptions>,
    semantic_kind: PresentationSemanticKind,
) -> ColumnPresentationDraft {
    let base = ColumnPresentationDraft {
        mode: PresentationMode::Inherit,
        interpretation: if semantic_kind == PresentationSemanticKind::Number {
            InterpretationChoice::UnixMilliseconds
        } else {
            InterpretationChoice::Native
        },
        format: global_options.map_or(TimestampOutputFormat::IsoTz, |options| options.format),
        display_time_zone_kind: global_options.map_or(TimeZoneKindChoice::Local, |options| {
            (&options.display_time_zone).into()
        }),
        display_iana_name: match global_options.map(|options| &options.display_time_zone) {
            Some(TimeZoneSpec::Iana { name }) => name.clone(),
            _ => DEFAULT_DISPLAY_IANA_NAME.to_owned(),
        },
        source_time_zone_kind: SourceTimeZoneChoice::None,
        source_iana_name: DEFAULT_DISPLAY_IANA_NAME.to_owned(),
    };
    match current {
        ColumnPresentationOverride::Inherit => ColumnPresentationDraft {
            mode: PresentationMode::Inherit,
            ..base
        },
        ColumnPresentationOverride::Raw => ColumnPresentationDraft {
            mode: PresentationMode::Raw,
            ..base
        },
        ColumnPresentationOverride::Custom { options, .. } => {
            let Ok(options) = validate_timestamp_options(options) else {
                return ColumnPresentationDraft {
                    mode: PresentationMode::Custom,
                    ..base
                };
            };
            ColumnPresentationDraft {
                mode: PresentationMode::Custom,
                interpretation: (&options.interpretation).into(),
                format: options.format,
                display_time_zone_kind: (&options.display_time_zone).into(),
                display_iana_name: match &options.display_time_zone {
                    TimeZoneSpec::Iana { name } => name.clone(),
                    _ => DEFAULT_DISPLAY_IANA_NAME.to_owned(),
                },
                source_time_zone_kind: options.source_time_zone.as_ref().into(),
                source_iana_name: match &options.source_time_zone {
                    Some(TimeZoneSpec::Iana { name }) => name.clone(),
                    _ => DEFAULT_DISPLAY_IANA_NAME.to_owned(),
                },
            }
        }
    }
}

/// 全局默认时间选项（快照 `configs` 里 `datazen.timestamp` 一项，
/// 非法时缺省）。
pub fn global_timestamp_options_from_snapshot(
    snapshot: &ValuePresentationSnapshot,
) -> Option<TimestampOptions> {
    let config = snapshot.configs.get(TIMESTAMP_CONTRIBUTION_ID)?;
    validate_timestamp_options(&config.config).ok()
}
