
#![allow(dead_code)]

use std::collections::HashMap;

use crate::support::value_presentation::contracts::{ColumnSourceBase, PresentationResult};
use crate::support::value_presentation::presentation_plan::{
    build_column_presentation_plans, compute_presentation_plan_cache_key,
    BuildColumnPresentationPlansInput, ColumnPresentationPlan, PresentationPlanCacheKey,
    PresentationPlanCacheKeyInput, PresentationPlanColumn, ValuePresentationSnapshot,
};
use crate::support::value_presentation::registry::ValuePresentationRegistry;

pub struct ValuePresentationPlans {
    pub plans: Vec<ColumnPresentationPlan>,
    pub plan_by_column: HashMap<String, usize>,
    pub contribution_revision: u64,
    pub cache_key: PresentationPlanCacheKey,
}

impl std::fmt::Debug for ValuePresentationPlans {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let columns: Vec<&str> = self.plans.iter().map(|p| p.column_name.as_str()).collect();
        let map: std::collections::BTreeMap<&str, usize> = self
            .plan_by_column
            .iter()
            .map(|(k, v)| (k.as_str(), *v))
            .collect();
        f.debug_struct("ValuePresentationPlans")
            .field("plan_columns", &columns)
            .field("plan_by_column", &map)
            .field("contribution_revision", &self.contribution_revision)
            .field("cache_key", &self.cache_key)
            .finish()
    }
}

#[derive(Debug, Default)]
pub struct ValuePresentationHookState {
    contribution_revision: u64,
    built: Option<ValuePresentationPlans>,
}

impl ValuePresentationHookState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn note_registry_revision(&mut self, revision: u64) {
        self.contribution_revision = revision;
    }

    pub fn contribution_revision(&self) -> u64 {
        self.contribution_revision
    }

    pub fn plans(&self) -> &[ColumnPresentationPlan] {
        self.built
            .as_ref()
            .map(|b| b.plans.as_slice())
            .unwrap_or(&[])
    }

    pub fn plan_by_column(&self, column_name: &str) -> Option<&ColumnPresentationPlan> {
        let built = self.built.as_ref()?;
        built
            .plan_by_column
            .get(column_name)
            .and_then(|index| built.plans.get(*index))
    }

    pub fn cache_key(&self) -> Option<&PresentationPlanCacheKey> {
        self.built.as_ref().map(|built| &built.cache_key)
    }

    pub fn reconcile<'a>(
        &mut self,
        columns: Vec<PresentationPlanColumn<'a>>,
        source: Option<ColumnSourceBase<'a>>,
        snapshot: &'a ValuePresentationSnapshot,
    ) -> bool {
        let input = PresentationPlanCacheKeyInput {
            source: source.map(|source| source.with_column("")),
            columns,
            config_revision: snapshot.revision,
            contribution_revision: self.contribution_revision,
            locale: &snapshot.environment.locale,
            local_time_zone: &snapshot.environment.local_time_zone,
            columns_revision: None,
        };
        if self
            .built
            .as_ref()
            .is_some_and(|built| built.cache_key.matches(&input))
        {
            return false;
        }
        let key = compute_presentation_plan_cache_key(&input);
        let plans = build_column_presentation_plans(
            &BuildColumnPresentationPlansInput {
                columns: input.columns,
                source: input.source,
                snapshot,
            },
            &with_default_contributions(),
        );
        let mut plan_by_column: HashMap<String, usize> = HashMap::new();
        for (index, plan) in plans.iter().enumerate() {
            plan_by_column
                .entry(plan.column_name.clone())
                .or_insert(index);
        }
        self.built = Some(ValuePresentationPlans {
            plans,
            plan_by_column,
            contribution_revision: self.contribution_revision,
            cache_key: key,
        });
        true
    }

    pub fn present_value(
        &self,
        column_name: &str,
        value: &serde_json::Value,
    ) -> PresentationResult {
        match self.plan_by_column(column_name) {
            Some(plan) => plan.present(value),
            None => PresentationResult::unchanged("no-plan"),
        }
    }
}

fn with_default_contributions() -> ValuePresentationRegistry {
    crate::support::value_presentation::presentation_plan::registry_with_timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::value_presentation::presentation_plan::PresentationEnvironmentSnapshot;

    fn environment() -> PresentationEnvironmentSnapshot {
        PresentationEnvironmentSnapshot {
            locale: "zh-CN".to_owned(),
            local_time_zone: "Asia/Shanghai".to_owned(),
        }
    }

    fn snapshot() -> ValuePresentationSnapshot {
        ValuePresentationSnapshot::default_snapshot(environment())
    }

    fn columns(names: &[&'static str]) -> Vec<PresentationPlanColumn<'static>> {
        names
            .iter()
            .map(|name| PresentationPlanColumn {
                name: *name,
                data_type: Some("text"),
                cell_type: None,
                hints: None,
            })
            .collect()
    }

    #[test]
    fn the_plans_rebuild_only_on_a_key_change() {
        let mut hook = ValuePresentationHookState::new();
        let snapshot = snapshot();

        assert!(hook.reconcile(columns(&["a", "b"]), None, &snapshot));
        assert_eq!(hook.plans().len(), 2);
        let first_key = hook.cache_key().cloned();

        let first_plans = hook.plans().as_ptr();
        assert!(!hook.reconcile(columns(&["a", "b"]), None, &snapshot));
        assert_eq!(hook.cache_key(), first_key.as_ref());
        assert_eq!(hook.plans().as_ptr(), first_plans);

        assert!(hook.reconcile(columns(&["a", "b", "c"]), None, &snapshot));
        assert_eq!(hook.plans().len(), 3);
        assert_ne!(hook.cache_key(), first_key.as_ref());

        let first_key = hook.cache_key().cloned();
        let mut next = snapshot.clone();
        next.revision += 1;
        assert!(hook.reconcile(columns(&["a", "b", "c"]), None, &next));
        assert_ne!(hook.cache_key(), first_key.as_ref());

        hook.note_registry_revision(7);
        assert!(hook.reconcile(columns(&["a", "b", "c"]), None, &next));
        assert_eq!(
            hook.built.as_ref().unwrap().contribution_revision,
            7,
            "the build records the revision it used"
        );
        assert_eq!(hook.contribution_revision(), 7);
    }

    #[test]
    fn retained_memo_observes_source_changes_but_only_resolved_semantic_changes() {
        use crate::support::cell_types::CellType;
        let mut hook = ValuePresentationHookState::new();
        let snapshot = snapshot();
        let source = ColumnSourceBase {
            connection_id: "connection-exact",
            database: None,
            namespace: Some(""),
            table: "same_table",
        };
        assert!(hook.reconcile(columns(&["a"]), Some(source), &snapshot));
        let original = hook.plans().as_ptr();
        let mut same_semantic = columns(&["a"]);
        same_semantic[0].cell_type = Some(CellType::Text);
        assert!(!hook.reconcile(same_semantic, Some(source), &snapshot));
        assert_eq!(hook.plans().as_ptr(), original);

        let mut changed_semantic = columns(&["a"]);
        changed_semantic[0].cell_type = Some(CellType::DateTime);
        assert!(hook.reconcile(changed_semantic, Some(source), &snapshot));
        assert!(hook.reconcile(columns(&["a"]), Some(source), &snapshot));
        assert!(hook.reconcile(
            columns(&["a"]),
            Some(ColumnSourceBase {
                database: Some(""),
                ..source
            }),
            &snapshot,
        ));
    }

    #[test]
    fn same_named_columns_keep_the_first_plan() {
        let mut hook = ValuePresentationHookState::new();
        let snapshot = snapshot();
        let columns = vec![
            PresentationPlanColumn {
                name: "a",
                data_type: Some("text"),
                cell_type: None,
                hints: None,
            },
            PresentationPlanColumn {
                name: "a",
                data_type: Some("datetime"),
                cell_type: None,
                hints: None,
            },
            PresentationPlanColumn {
                name: "b",
                data_type: Some("text"),
                cell_type: None,
                hints: None,
            },
        ];
        assert!(hook.reconcile(columns, None, &snapshot));
        assert_eq!(hook.plans().len(), 3, "no dedup in the list");
        match hook.present_value("a", &serde_json::json!("x")) {
            PresentationResult::Unchanged { reason } => {
                assert_eq!(
                    reason.as_deref(),
                    Some("no-renderer"),
                    "the first (text) plan answers, not the temporal one"
                );
            }
            other => panic!("unexpected result: {other:?}"),
        }
        assert!(hook.plan_by_column("b").is_some());
        assert!(hook.plan_by_column("missing").is_none());
    }

    #[test]
    fn a_missing_plan_presents_unchanged() {
        let mut hook = ValuePresentationHookState::new();
        let snapshot = snapshot();
        assert!(hook.reconcile(columns(&["a"]), None, &snapshot));
        match hook.present_value("missing", &serde_json::json!("x")) {
            PresentationResult::Unchanged { reason } => {
                assert_eq!(reason.as_deref(), Some("no-plan"));
            }
            other => panic!("unexpected result: {other:?}"),
        }
        let result = hook.present_value("a", &serde_json::json!("x"));
        assert!(
            matches!(result, PresentationResult::Unchanged { .. }),
            "the default snapshot's text plan has no renderer: {result:?}"
        );
    }

    #[test]
    fn a_fresh_hook_answers_nothing() {
        let hook = ValuePresentationHookState::new();
        assert!(hook.plans().is_empty());
        assert!(hook.cache_key().is_none());
        assert_eq!(hook.contribution_revision(), 0);
        assert!(hook.plan_by_column("a").is_none());
    }
}
