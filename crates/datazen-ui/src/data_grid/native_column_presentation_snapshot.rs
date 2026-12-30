//! Build the migrated dialog's snapshot from Native's stored presentation data.

use std::collections::HashMap;
use std::rc::Rc;

use crate::components::data_table::column_presentation_dialog as dialog;
use crate::components::data_table::column_presentation_plan as dialog_plan;
use crate::components::data_table::column_presentation_rules as dialog_rules;
use crate::support::value_presentation::column_presentation_session::ColumnPresentationSession;
use crate::support::value_presentation::contracts as runtime;
use crate::support::value_presentation::settings::{
    build_value_presentation_snapshot, StoredValuePresentationSettings,
};
use crate::support::value_presentation::timestamp_contribution::{
    timestamp_contribution, versioned_config,
};
use crate::support::value_presentation::value_presentation_rules as runtime_rules;

use crate::AppState;

pub(super) fn build(
    state: &AppState,
    stored: &StoredValuePresentationSettings,
    session: &ColumnPresentationSession,
) -> dialog::ValuePresentationSnapshot {
    let environment =
        crate::support::value_presentation::presentation_plan::resolve_presentation_environment(
            Some(state.builtin_language().code()),
        );
    let stored_snapshot = build_value_presentation_snapshot(
        stored,
        &environment,
        &state.value_presentation_registry,
        0,
    );
    let merged = session.apply_session_column_overrides(&stored_snapshot);

    let configs = merged
        .configs
        .iter()
        .map(|(id, config)| {
            (
                id.clone(),
                dialog::VersionedPresentationConfig {
                    config_version: u64::from(config.config_version),
                    config: config.config.clone(),
                },
            )
        })
        .collect::<HashMap<_, _>>();
    let overrides = merged.overrides.into_iter().collect();
    let rules = merged.rules.iter().filter_map(component_rule).collect();

    dialog::ValuePresentationSnapshot {
        revision: merged.revision,
        environment,
        configs,
        enabled_renderer_ids: merged.enabled_renderer_ids,
        overrides,
        rules,
    }
}

fn component_pattern(
    value: &runtime_rules::ValuePresentationNamePattern,
) -> dialog_rules::ValuePresentationNamePattern {
    match value {
        runtime_rules::ValuePresentationNamePattern::Exact { value } => {
            dialog_rules::ValuePresentationNamePattern::Exact(value.clone())
        }
        runtime_rules::ValuePresentationNamePattern::Regex { source, flags } => {
            dialog_rules::ValuePresentationNamePattern::Regex {
                source: source.clone(),
                flags: flags.clone(),
            }
        }
    }
}

fn component_rule(
    rule: &runtime_rules::ValuePresentationRule,
) -> Option<dialog_rules::ValuePresentationRule> {
    let options_json = serde_json::to_value(&rule.options).ok()?;
    let options = dialog::validate_timestamp_options(&options_json).ok()?;
    Some(dialog_rules::ValuePresentationRule {
        name: rule.name.clone(),
        enabled: rule.enabled,
        match_: dialog_rules::ValuePresentationRuleMatch {
            connection_id: rule.r#match.connection_id.clone(),
            database: rule.r#match.database.clone(),
            namespace: rule.r#match.namespace.clone(),
            table: rule.r#match.table.as_ref().map(component_pattern),
            column: rule.r#match.column.as_ref().map(component_pattern),
            database_type_name: rule
                .r#match
                .database_type_name
                .as_ref()
                .map(component_pattern),
        },
        options,
    })
}

pub(super) fn timestamp_presenter() -> dialog_plan::TimestampPresenter {
    let contribution = timestamp_contribution();
    Rc::new(move |options, semantic_kind, value, environment| {
        let config = versioned_config(options.to_json());
        let column = runtime::PresentationColumnContext {
            column_name: "column-presentation-preview",
            database_type_name: None,
            semantic_kind,
            source: None,
        };
        let prepared = contribution.prepare(&runtime::PresentationPrepareInput {
            config: &config,
            column_override: None,
            column,
            environment: environment.borrowed(),
        });
        prepared.present(value)
    })
}

pub(super) fn is_known_time_zone(name: &str) -> bool {
    crate::support::value_presentation::temporal_math::is_valid_time_zone_name(name)
}

pub(super) fn default_registry() -> dialog_rules::ValuePresentationRegistry {
    dialog_rules::ValuePresentationRegistry::with_timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::value_presentation::timestamp_contribution::TIMESTAMP_CONTRIBUTION_ID;

    #[test]
    fn native_dialog_snapshot_keeps_column_override_and_global_timestamp_config() {
        let mut state = AppState::default();
        crate::support::value_presentation::register_bundled_contributions::register_bundled_value_presentation_contributions(
            &mut state.value_presentation_registry,
        );
        let stored =
            crate::support::value_presentation::settings::parse_stored_value_presentation_settings(
                &serde_json::json!({
                    "version": 1,
                    "renderers": {
                        "datazen.timestamp": {
                            "enabled": true,
                            "options": {
                                "interpretation": { "kind": "native" },
                                "format": "iso",
                                "displayTimeZone": { "kind": "utc" }
                            }
                        }
                    },
                    "columnOverrides": {
                        "[\"connection\",\"db\",\"public\",\"events\",\"created_at\"]": {
                            "mode": "raw"
                        }
                    }
                }),
            );
        let snapshot = build(&state, &stored, &ColumnPresentationSession::new());

        assert!(snapshot
            .enabled_renderer_ids
            .iter()
            .any(|id| id == TIMESTAMP_CONTRIBUTION_ID));
        assert_eq!(snapshot.overrides.len(), 1);
        assert!(matches!(
            snapshot.overrides.values().next(),
            Some(dialog::ColumnPresentationOverride::Raw)
        ));
    }

    #[test]
    fn preview_and_runtime_require_all_supplied_column_conditions() {
        use runtime_rules::{ValuePresentationNamePattern::Exact, ValuePresentationRuleContext};
        let rule = runtime_rules::ValuePresentationRuleMatch {
            connection_id: Some("local".into()),
            database: Some("db".into()),
            namespace: Some("main".into()),
            table: Some(Exact {
                value: "orders".into(),
            }),
            column: Some(Exact {
                value: "placed_at".into(),
            }),
            database_type_name: Some(Exact {
                value: "TEXT".into(),
            }),
        };
        let preview = dialog_rules::ValuePresentationRuleMatch {
            connection_id: rule.connection_id.clone(),
            database: rule.database.clone(),
            namespace: rule.namespace.clone(),
            table: rule.table.as_ref().map(component_pattern),
            column: rule.column.as_ref().map(component_pattern),
            database_type_name: rule.database_type_name.as_ref().map(component_pattern),
        };
        let ctx = ValuePresentationRuleContext {
            connection_id: Some("local"),
            database: Some("db"),
            namespace: Some("main"),
            table: Some("orders"),
            column: "placed_at",
            database_type_name: Some("TEXT"),
        };
        for (context, expected) in [
            (ctx, true),
            (
                ValuePresentationRuleContext {
                    connection_id: None,
                    ..ctx
                },
                false,
            ),
            (
                ValuePresentationRuleContext {
                    database: Some("other"),
                    ..ctx
                },
                false,
            ),
            (
                ValuePresentationRuleContext {
                    namespace: None,
                    ..ctx
                },
                false,
            ),
            (ValuePresentationRuleContext { table: None, ..ctx }, false),
            (
                ValuePresentationRuleContext {
                    column: "id",
                    ..ctx
                },
                false,
            ),
            (
                ValuePresentationRuleContext {
                    database_type_name: None,
                    ..ctx
                },
                false,
            ),
        ] {
            assert_eq!(
                rule.matches(&context, runtime_rules::match_name_pattern),
                expected
            );
            assert_eq!(
                preview.matches(&context, dialog_rules::match_name_pattern),
                expected
            );
        }
    }

    #[test]
    fn shared_conditions_preserve_each_regex_engine() {
        let pattern = runtime_rules::ValuePresentationNamePattern::Regex {
            source: "^é$".into(),
            flags: Some("i".into()),
        };
        let preview = component_pattern(&pattern);
        assert!(runtime_rules::match_name_pattern(&pattern, "É"));
        assert!(!dialog_rules::match_name_pattern(&preview, "É"));
    }
}
