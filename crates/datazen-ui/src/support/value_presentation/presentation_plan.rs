//! Port of `packages/frontend/src/lib/valuePresentation/presentationPlan.ts`
//! (issue-32 T04) — the host presentation pipeline and per-column plans.
//!
//! Pure logic: no state, no Store, no Rune tree. The host builds one
//! [`ColumnPresentationPlan`] per column at panel-plan time (prepare runs
//! once per plan, never per row); the grid and aside consume the same
//! `plan.present(value)`.
//!
//! # Decision order (React verbatim)
//!
//! 1. Overrides: with a source, look up [`column_override_key`] in
//!    `snapshot.overrides`; query-result columns (no source) never match.
//! 2. Override `raw` → status `raw`, prepare never runs.
//! 3. Override `custom` → validate the options against the target
//!    contribution's `validate_config` (failure → `invalid-config`);
//!    an explicit custom override **bypasses the enabled gate** — a
//!    specific choice beats the global switch.
//! 4. Rules (overrides > rules > global default): after overrides, before
//!    the default route. The snapshot's rules are non-empty only while the
//!    timestamp renderer is enabled (the snapshot builder gates); the
//!    first matching rule's options become the effective config and the
//!    plan records `matched_rule_name`. A missing contribution falls to
//!    the default route (which reports missing-renderer / default).
//! 5. `inherit` or no match → the default route: temporal semantic kinds
//!    default to `datazen.timestamp`; the route checks the enabled gate
//!    (→ `disabled`), contribution presence (→ `missing-renderer`) and
//!    config presence (→ `missing-config`) in that order.
//! 6. An effective config whose version differs from the contribution's
//!    declaration → `invalid-config` without calling prepare.
//! 7. A panicking `prepare` is isolated into status `error` /
//!    `plan-error` (React's try/catch, here `catch_unwind`) — the plan
//!    stays usable and never records raw row values.
//!
//! # What maps where
//!
//! - The persisted column override identity remains compact JSON, identical
//!   to React's key. The internal plan memo compares typed metadata directly
//!   with the equivalent invalidation semantics; no JSON on cache hits.
//! - `isZonedCellType` / `resolveCellType` come from the already-ported
//!   `support::cell_types` (T253-256 base layer).
//! - `resolvePresentationEnvironment`'s `navigator.language` /
//!   `Intl.DateTimeFormat().resolvedOptions().timeZone` fallbacks become
//!   `'en-US'` and `iana-time-zone`'s answer: the Rust host has no
//!   navigator, and callers pass the app locale explicitly in practice.
//! - The global `valuePresentationRegistry` default parameter becomes an
//!   explicit `&ValuePresentationRegistry` argument (the Rust host owns
//!   its registry instance).
//! - prepare's exception isolation → `catch_unwind` around the
//!   contribution call (the trait cannot express failure, so isolation is
//!   the host's job, exactly like React's).

use std::collections::BTreeMap;

use serde_json::json;

use crate::support::cell_types::{
    is_zoned_cell_type_with_hints, resolve_cell_type, CellType, CellTypeHints,
};
use crate::support::value_presentation::contracts::{
    ColumnPresentationOverride, ColumnSource, OwnedColumnSource, PreparedPresentation,
    PresentationColumnContext, PresentationEnvironment, PresentationPrepareInput,
    PresentationResult, SemanticKind, VersionedPresentationConfig,
};
use crate::support::value_presentation::registry::ValuePresentationRegistry;
use crate::support::value_presentation::timestamp_config::TimestampOptions;
use crate::support::value_presentation::timestamp_contribution::{
    timestamp_options_to_config_value, TIMESTAMP_CONTRIBUTION_ID,
};
use crate::support::value_presentation::value_presentation_rules::{
    find_first_matching_rule, ValuePresentationRule, ValuePresentationRuleContext,
};

// ---------------------------------------------------------------------------
// Semantic kinds (via the ported cellTypes layer)
// ---------------------------------------------------------------------------

/// A column input for plan building (React `PresentationPlanColumn`): the
/// host's minimal metadata, independent of the grid's column model.
#[derive(Clone, Copy, Debug)]
pub struct PresentationPlanColumn<'a> {
    pub name: &'a str,
    pub data_type: Option<&'a str>,
    pub cell_type: Option<CellType>,
    pub hints: Option<&'a CellTypeHints>,
}

/// The semantic-kind mapping table (React's verbatim):
/// datetime → zoned ? instant : local-datetime; date → date; time → time;
/// number → number; text / enum / uuid → text; bool / json / bytes /
/// unknown → other. A missing cellType resolves through
/// [`resolve_cell_type`].
pub fn resolve_presentation_semantic_kind(column: &PresentationPlanColumn<'_>) -> SemanticKind {
    let cell_type = column
        .cell_type
        .unwrap_or_else(|| resolve_cell_type(column.data_type, column.hints));
    semantic_kind(cell_type, column.data_type, column.hints)
}

pub(crate) fn semantic_kind(
    cell_type: CellType,
    data_type: Option<&str>,
    hints: Option<&CellTypeHints>,
) -> SemanticKind {
    match cell_type {
        CellType::DateTime => {
            let zoned = data_type.is_some_and(|name| is_zoned_cell_type_with_hints(name, hints));
            if zoned {
                SemanticKind::Instant
            } else {
                SemanticKind::LocalDatetime
            }
        }
        CellType::Date => SemanticKind::Date,
        CellType::Time => SemanticKind::Time,
        CellType::Number => SemanticKind::Number,
        CellType::Text | CellType::Enum | CellType::Uuid => SemanticKind::Text,
        CellType::Bool | CellType::Json | CellType::Bytes | CellType::Unknown => {
            SemanticKind::Other
        }
    }
}

/// Column input + full source → the column context prepare receives.
pub fn build_presentation_column_context<'a>(
    column: &PresentationPlanColumn<'a>,
    source: Option<ColumnSource<'a>>,
) -> PresentationColumnContext<'a> {
    PresentationColumnContext {
        column_name: column.name,
        database_type_name: column.data_type,
        semantic_kind: resolve_presentation_semantic_kind(column),
        source,
    }
}

// ---------------------------------------------------------------------------
// The override key
// ---------------------------------------------------------------------------

/// The table-column override key:
/// `JSON.stringify([connectionId, database ?? null, namespace ?? null,
/// table, column])` — no case folding (driver identifier semantics are
/// preserved); missing fields are null and empty strings stay distinct
/// from them (design §6, BUG-004 lesson).
pub fn column_override_key(source: &ColumnSource<'_>) -> String {
    json!([
        source.connection_id,
        source.database,
        source.namespace,
        source.table,
        source.column,
    ])
    .to_string()
}

pub(crate) fn explicit_override_for_plan<'a>(
    snapshot: &'a ValuePresentationSnapshot,
    source: Option<ColumnSource<'_>>,
    use_stored_override: bool,
) -> Option<&'a ColumnPresentationOverride> {
    if !use_stored_override {
        return None;
    }
    source.and_then(|source| snapshot.overrides.get(&column_override_key(&source)))
}

// ---------------------------------------------------------------------------
// Environment + snapshot
// ---------------------------------------------------------------------------

/// An owned environment snapshot (React's `PresentationEnvironment`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentationEnvironmentSnapshot {
    pub locale: String,
    pub local_time_zone: String,
}

impl Default for PresentationEnvironmentSnapshot {
    fn default() -> Self {
        Self::new("en-US", "UTC")
    }
}

impl PresentationEnvironmentSnapshot {
    pub fn new(locale: impl Into<String>, local_time_zone: impl Into<String>) -> Self {
        Self {
            locale: locale.into(),
            local_time_zone: local_time_zone.into(),
        }
    }

    pub(crate) fn borrowed(&self) -> PresentationEnvironment<'_> {
        PresentationEnvironment {
            locale: &self.locale,
            local_time_zone: &self.local_time_zone,
        }
    }
}

/// Environment resolution: an explicit non-empty locale wins; otherwise
/// 'en-US' (React's navigator.language fallback — the Rust host has no
/// navigator and passes the app locale explicitly). The local time zone
/// comes from `iana-time-zone` (React's Intl resolvedOptions), never
/// empty.
pub fn resolve_presentation_environment(locale: Option<&str>) -> PresentationEnvironmentSnapshot {
    let locale = match locale {
        Some(locale) if !locale.is_empty() => locale.to_string(),
        _ => "en-US".to_string(),
    };
    let local_time_zone = iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".to_string());
    let local_time_zone = if local_time_zone.is_empty() {
        "UTC".to_string()
    } else {
        local_time_zone
    };
    PresentationEnvironmentSnapshot::new(locale, local_time_zone)
}

/// The in-memory presentation snapshot (immutable; revision identifies
/// the configuration generation). Rules ride the same revision as the
/// global config (one save bumps one revision — see the cache key).
/// `PartialEq` is the hook layer's memo key (T158: React's `useMemo`
/// deps are the base object's identity; equal content is the ownership
/// world's faithful stand-in — an equal base yields an equal merge).
#[derive(Clone, Debug, PartialEq)]
pub struct ValuePresentationSnapshot {
    pub revision: u64,
    pub environment: PresentationEnvironmentSnapshot,
    pub configs: BTreeMap<String, VersionedPresentationConfig>,
    pub enabled_renderer_ids: Vec<String>,
    pub overrides: BTreeMap<String, ColumnPresentationOverride>,
    pub rules: Vec<ValuePresentationRule>,
}

impl ValuePresentationSnapshot {
    /// The default snapshot (revision 0, all collections empty): the
    /// loading state — temporal columns answer `disabled` and render with
    /// the default display.
    pub fn default_snapshot(environment: PresentationEnvironmentSnapshot) -> Self {
        Self {
            revision: 0,
            environment,
            configs: BTreeMap::new(),
            enabled_renderer_ids: Vec::new(),
            overrides: BTreeMap::new(),
            rules: Vec::new(),
        }
    }
}

impl Default for ValuePresentationSnapshot {
    /// The default environment (`en-US` / `UTC`) with nothing configured.
    fn default() -> Self {
        Self::default_snapshot(PresentationEnvironmentSnapshot::default())
    }
}

// ---------------------------------------------------------------------------
// Plans
// ---------------------------------------------------------------------------

/// A plan's status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnPresentationStatus {
    Ready,
    Default,
    Raw,
    Disabled,
    MissingRenderer,
    MissingConfig,
    InvalidConfig,
    Error,
}

/// The stable present-fallback reason for each non-ready status.
pub fn fallback_presentation_reason(status: ColumnPresentationStatus) -> &'static str {
    match status {
        // Ready always carries a prepared presenter; defensive parity with
        // React's error value.
        ColumnPresentationStatus::Ready => "plan-error",
        ColumnPresentationStatus::Default => "no-renderer",
        ColumnPresentationStatus::Raw => "raw-override",
        ColumnPresentationStatus::Disabled => "disabled",
        ColumnPresentationStatus::MissingRenderer => "missing-renderer",
        ColumnPresentationStatus::MissingConfig => "missing-config",
        ColumnPresentationStatus::InvalidConfig => "invalid-config",
        ColumnPresentationStatus::Error => "plan-error",
    }
}

/// The plan owns its name and prepared presenter. Metadata is borrowed only
/// while resolving rules and preparing a presenter, never across a refresh.
pub struct ColumnPresentationPlan {
    pub column_name: String,
    pub status: ColumnPresentationStatus,
    pub renderer_id: Option<String>,
    pub reason: Option<&'static str>,
    pub matched_rule_name: Option<String>,
    pub prepared: Option<Box<dyn PreparedPresentation>>,
}

impl ColumnPresentationPlan {
    fn fallback(mut self, status: ColumnPresentationStatus) -> Self {
        self.status = status;
        self.reason = Some(fallback_presentation_reason(status));
        self
    }

    crate::state_macros::getters! {
        pub column_name: &str => borrow;
        pub status: ColumnPresentationStatus;
        pub renderer_id: Option<&str> => as_deref;
        pub reason: Option<&str>;
        pub matched_rule_name: Option<&str> => as_deref;
    }

    pub fn present(&self, value: &serde_json::Value) -> PresentationResult {
        match &self.prepared {
            Some(prepared) => prepared.present(value),
            None => PresentationResult::unchanged(self.reason.unwrap_or("plan-error")),
        }
    }
}

pub(crate) enum PlanConfig<'a, T> {
    Custom(&'a serde_json::Value),
    Rule(&'a T),
    Global,
}

/// The timestamp rule lookup every plan builder shares: an empty rule
/// list, a missing contribution, or no match reads as `None` — the plan
/// falls through to the global config.
pub(crate) fn timestamp_rule_lookup<'a>(
    snapshot: &'a ValuePresentationSnapshot,
    registry: &ValuePresentationRegistry,
    ctx: &ValuePresentationRuleContext<'_>,
) -> Option<(&'a str, &'a TimestampOptions)> {
    if snapshot.rules.is_empty() {
        return None;
    }
    registry.get(TIMESTAMP_CONTRIBUTION_ID)?;
    let rule = find_first_matching_rule(&snapshot.rules, ctx)?;
    Some((rule.name.as_str(), &rule.options))
}

/// Both preview and runtime choose exactly one configuration. A renderer
/// error is final, even for a matching rule. Never fall through to a lower
/// priority rule, or present a raw override as a timestamp.
pub(crate) fn resolve_plan<'a, T: 'a>(
    column: PresentationColumnContext<'_>,
    explicit: Option<&'a ColumnPresentationOverride>,
    enabled: &[String],
    find_rule: impl FnOnce(&ValuePresentationRuleContext<'_>) -> Option<(&'a str, &'a T)>,
    prepare: impl FnOnce(
        &str,
        PlanConfig<'a, T>,
    ) -> Result<Box<dyn PreparedPresentation>, ColumnPresentationStatus>,
) -> ColumnPresentationPlan {
    use ColumnPresentationStatus as Status;
    let mut plan = ColumnPresentationPlan {
        column_name: column.column_name.to_owned(),
        status: Status::Default,
        renderer_id: None,
        reason: None,
        matched_rule_name: None,
        prepared: None,
    };
    let (id, config) = match explicit {
        Some(ColumnPresentationOverride::Raw) => return plan.fallback(Status::Raw),
        Some(ColumnPresentationOverride::Custom {
            renderer_id,
            options,
        }) => (renderer_id.as_str(), PlanConfig::Custom(options)),
        _ => {
            let context = ValuePresentationRuleContext {
                connection_id: column.source.map(|s| s.connection_id),
                database: column.source.and_then(|s| s.database),
                namespace: column.source.and_then(|s| s.namespace),
                table: column.source.map(|s| s.table),
                column: column.column_name,
                database_type_name: column.database_type_name,
            };
            if let Some((name, options)) = find_rule(&context) {
                plan.matched_rule_name = Some(name.to_owned());
                (TIMESTAMP_CONTRIBUTION_ID, PlanConfig::Rule(options))
            } else if matches!(
                column.semantic_kind,
                SemanticKind::Instant
                    | SemanticKind::LocalDatetime
                    | SemanticKind::Date
                    | SemanticKind::Time
            ) {
                (TIMESTAMP_CONTRIBUTION_ID, PlanConfig::Global)
            } else {
                return plan.fallback(Status::Default);
            }
        }
    };
    plan.renderer_id = Some(id.to_owned());
    if matches!(config, PlanConfig::Global) && !enabled.iter().any(|item| item == id) {
        return plan.fallback(Status::Disabled);
    }
    match prepare(id, config) {
        Ok(prepared) => {
            plan.status = Status::Ready;
            plan.prepared = Some(prepared);
            plan
        }
        Err(status) => plan.fallback(status),
    }
}

pub struct BuildColumnPresentationPlansInput<'a> {
    pub columns: Vec<PresentationPlanColumn<'a>>,
    /// The table identity; absent for query-result columns (overrides
    /// unavailable).
    pub source: Option<ColumnSource<'a>>,
    pub snapshot: &'a ValuePresentationSnapshot,
}

pub(crate) fn build_one_column_plan(
    column: &PresentationPlanColumn<'_>,
    source: Option<ColumnSource<'_>>,
    snapshot: &ValuePresentationSnapshot,
    registry: &ValuePresentationRegistry,
    use_stored_override: bool,
) -> ColumnPresentationPlan {
    use super::contracts::ConfigValidationResult;
    use std::borrow::Cow;
    use ColumnPresentationStatus as Status;

    let source = source.map(|base| ColumnSource {
        column: column.name,
        ..base
    });
    let context = build_presentation_column_context(column, source);
    let explicit = explicit_override_for_plan(snapshot, source, use_stored_override);
    resolve_plan(
        context,
        explicit,
        &snapshot.enabled_renderer_ids,
        |ctx| timestamp_rule_lookup(snapshot, registry, ctx),
        |id, config| {
            let contribution = registry.get(id).ok_or(Status::MissingRenderer)?;
            let config = match config {
                PlanConfig::Global => {
                    Cow::Borrowed(snapshot.configs.get(id).ok_or(Status::MissingConfig)?)
                }
                PlanConfig::Rule(options) => Cow::Owned(VersionedPresentationConfig {
                    config_version: contribution.config_version(),
                    config: timestamp_options_to_config_value(options),
                }),
                PlanConfig::Custom(options) => {
                    let ConfigValidationResult::Ok(config) = contribution.validate_config(options)
                    else {
                        return Err(Status::InvalidConfig);
                    };
                    Cow::Owned(VersionedPresentationConfig {
                        config_version: contribution.config_version(),
                        config,
                    })
                }
            };
            if config.config_version != contribution.config_version() {
                return Err(Status::InvalidConfig);
            }
            let input = PresentationPrepareInput {
                config: &config,
                column_override: explicit,
                column: context,
                environment: snapshot.environment.borrowed(),
            };
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                contribution.prepare(&input)
            }))
            .map_err(|_| Status::Error)
        },
    )
}

/// Build plans for every column, in input order. Empty input → empty
/// output; duplicate names produce independent plans (no dedup, no
/// error).
pub fn build_column_presentation_plans(
    input: &BuildColumnPresentationPlansInput<'_>,
    registry: &ValuePresentationRegistry,
) -> Vec<ColumnPresentationPlan> {
    input
        .columns
        .iter()
        .map(|column| build_one_column_plan(column, input.source, input.snapshot, registry, true))
        .collect()
}

// ---------------------------------------------------------------------------
// Plan cache key
// ---------------------------------------------------------------------------

/// `columnsRevision` — a number or a string (React's `number | string`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColumnsRevision {
    Number(u64),
    Text(String),
}

/// `compute_presentation_plan_cache_key`'s input.
pub struct PresentationPlanCacheKeyInput<'a> {
    pub source: Option<ColumnSource<'a>>,
    pub columns: Vec<PresentationPlanColumn<'a>>,
    pub config_revision: u64,
    pub contribution_revision: u64,
    pub locale: &'a str,
    pub local_time_zone: &'a str,
    pub columns_revision: Option<ColumnsRevision>,
}

/// The internal cache identity. It keeps the exact factors of the previous
/// JSON array without producing bytes on every render poll. Persisted override
/// keys still use the independent four-source-plus-column JSON contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentationPlanCacheKey {
    source: Option<OwnedColumnSource>,
    columns: Vec<CacheColumn>,
    config_revision: u64,
    contribution_revision: u64,
    environment: PresentationEnvironmentSnapshot,
    columns_revision: Option<ColumnsRevision>,
}

#[derive(Clone, Debug)]
struct CacheColumn {
    name: String,
    data_type: String,
    semantic_kind: SemanticKind,
    // This is a fast-path witness, not part of the logical cache identity.
    // With no override/type hints, semantic_kind is a deterministic function
    // of data_type; None and the empty string both resolve to Unknown.
    implicit: bool,
}

impl PartialEq for CacheColumn {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.data_type == other.data_type
            && self.semantic_kind == other.semantic_kind
    }
}

impl Eq for CacheColumn {}

impl CacheColumn {
    fn new(column: &PresentationPlanColumn<'_>) -> Self {
        Self {
            name: column.name.to_owned(),
            data_type: column.data_type.unwrap_or("").to_owned(),
            semantic_kind: resolve_presentation_semantic_kind(column),
            implicit: column.cell_type.is_none() && column.hints.is_none(),
        }
    }

    fn matches(&self, column: &PresentationPlanColumn<'_>) -> bool {
        self.name == column.name
            && self.data_type == column.data_type.unwrap_or("")
            && ((self.implicit && column.cell_type.is_none() && column.hints.is_none())
                || self.semantic_kind == resolve_presentation_semantic_kind(column))
    }
}

impl PresentationPlanCacheKey {
    /// On a cache hit, compare with borrowed live metadata instead of
    /// constructing a second key or serializing a document. Hinted columns
    /// still use the canonical semantic resolver whenever needed.
    pub fn matches(&self, input: &PresentationPlanCacheKeyInput<'_>) -> bool {
        self.source.as_ref().map(OwnedColumnSource::base) == input.source.map(ColumnSource::base)
            && self.config_revision == input.config_revision
            && self.contribution_revision == input.contribution_revision
            && self.environment.locale == input.locale
            && self.environment.local_time_zone == input.local_time_zone
            && self.columns_revision == input.columns_revision
            && self.columns.len() == input.columns.len()
            && self
                .columns
                .iter()
                .zip(&input.columns)
                .all(|(key, column)| key.matches(column))
    }
}

/// Construct the owned memo key only when the borrowed match has failed.
pub fn compute_presentation_plan_cache_key(
    input: &PresentationPlanCacheKeyInput<'_>,
) -> PresentationPlanCacheKey {
    PresentationPlanCacheKey {
        source: input
            .source
            .map(|source| OwnedColumnSource::from(source.base())),
        columns: input.columns.iter().map(CacheColumn::new).collect(),
        config_revision: input.config_revision,
        contribution_revision: input.contribution_revision,
        environment: PresentationEnvironmentSnapshot::new(input.locale, input.local_time_zone),
        columns_revision: input.columns_revision.clone(),
    }
}

/// A registry handle the plan builder can share with callers that also
/// need to register (kept for API symmetry with React's default-parameter
/// form).
pub fn registry_with_timestamp() -> ValuePresentationRegistry {
    let mut registry = ValuePresentationRegistry::new();
    let _ = registry.register(
        crate::support::value_presentation::timestamp_contribution::timestamp_contribution(),
    );
    registry
}
