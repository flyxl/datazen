//! The Settings prompt page is local-only. Use the shared prompt resolver and
//! existing persisted file; never construct a completion client for this job.
use std::path::Path;

use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen::prompt_resolver::{
    PromptInfo as CorePromptInfo, PromptOverrideEntry, PromptResolver, PromptSource as CoreSource,
};
use datazen_driver_api::PromptScenario as CoreScenario;
use datazen_ui_api::native_prompts::{
    NativePromptChange, NativePromptRequest, NativePromptView, PromptInfo, PromptScenario,
    PromptSource,
};

pub(super) const UNAVAILABLE: &str = "Could not update local prompt settings.";

// Both scenario contracts have the same wire vocabulary. Keep these adapters
// exhaustive so a future new scenario requires an explicit boundary decision.
fn core_scenario(scenario: PromptScenario) -> CoreScenario {
    match scenario {
        PromptScenario::Nl2sql => CoreScenario::Nl2Sql,
        PromptScenario::Diagnose => CoreScenario::Diagnose,
        PromptScenario::NlFilter => CoreScenario::NlFilter,
        PromptScenario::SchemaDocSelectTables => CoreScenario::SchemaDocSelectTables,
        PromptScenario::SchemaDoc => CoreScenario::SchemaDoc,
        PromptScenario::ConnectionDiagnose => CoreScenario::ConnectionDiagnose,
        PromptScenario::QuerySummary => CoreScenario::QuerySummary,
        PromptScenario::ExplainAnalysis => CoreScenario::ExplainAnalysis,
        PromptScenario::Chat => CoreScenario::Chat,
        PromptScenario::WorkflowGenerate => CoreScenario::WorkflowGenerate,
    }
}

fn ui_scenario(scenario: CoreScenario) -> PromptScenario {
    match scenario {
        CoreScenario::Nl2Sql => PromptScenario::Nl2sql,
        CoreScenario::Diagnose => PromptScenario::Diagnose,
        CoreScenario::NlFilter => PromptScenario::NlFilter,
        CoreScenario::SchemaDocSelectTables => PromptScenario::SchemaDocSelectTables,
        CoreScenario::SchemaDoc => PromptScenario::SchemaDoc,
        CoreScenario::ConnectionDiagnose => PromptScenario::ConnectionDiagnose,
        CoreScenario::QuerySummary => PromptScenario::QuerySummary,
        CoreScenario::ExplainAnalysis => PromptScenario::ExplainAnalysis,
        CoreScenario::Chat => PromptScenario::Chat,
        CoreScenario::WorkflowGenerate => PromptScenario::WorkflowGenerate,
    }
}

fn ui_prompt(info: CorePromptInfo) -> PromptInfo {
    let CorePromptInfo {
        scenario,
        label,
        source,
        system,
        default_system,
    } = info;
    PromptInfo {
        scenario: ui_scenario(scenario),
        label,
        source: match source {
            CoreSource::Default => PromptSource::Default,
            CoreSource::Driver => PromptSource::Driver,
            CoreSource::User => PromptSource::User,
        },
        system,
        default_system,
    }
}

pub(super) async fn run(
    data_dir: &Path,
    registry: &DriverRegistry,
    request: NativePromptRequest,
) -> Result<NativePromptView, String> {
    let driver = if request.driver == "*" {
        None
    } else {
        if !registry.available_types().contains(&request.driver) {
            return Err(UNAVAILABLE.into());
        }
        Some(
            registry
                .get_sql_driver_by_name(&request.driver)
                .await
                .ok_or(UNAVAILABLE)?,
        )
    };
    // Registry aliases must write into the same canonical slot the resolver
    // will actually read, not a second alias-only override.
    let scope = driver
        .as_ref()
        .map(|value| value.driver_type().to_string())
        .unwrap_or_else(|| "*".to_owned());
    let resolver = PromptResolver::new(data_dir, None); // production embedded defaults
                                                        // Unlike lazy AI readiness, abort on a corrupt override file so a request
                                                        // cannot "repair" it by silently replacing somebody's saved overrides.
    resolver.load().await.map_err(|_| UNAVAILABLE.to_owned())?;
    match request.change {
        NativePromptChange::List => {}
        NativePromptChange::Save { scenario, system } => {
            resolver
                .set_override(PromptOverrideEntry {
                    driver_type: scope.clone(),
                    scenario: core_scenario(scenario),
                    system,
                })
                .await
                .map_err(|_| UNAVAILABLE.to_owned())?;
        }
        NativePromptChange::Reset { scenario } => {
            let scenario = core_scenario(scenario);
            let exact = resolver
                .get_all_overrides()
                .await
                .into_iter()
                .any(|entry| entry.driver_type == scope && entry.scenario == scenario);
            if !exact {
                return Err(UNAVAILABLE.into());
            }
            resolver
                .remove_override(&scope, scenario)
                .await
                .map_err(|_| UNAVAILABLE.to_owned())?;
        }
    }
    let resettable = resolver
        .get_all_overrides()
        .await
        .into_iter()
        .filter(|entry| entry.driver_type == scope)
        .map(|entry| ui_scenario(entry.scenario))
        .collect();
    Ok(NativePromptView {
        prompts: resolver
            .list_prompts(driver.as_deref())
            .await
            .into_iter()
            .map(ui_prompt)
            .collect(),
        resettable,
    })
}

#[cfg(test)]
#[path = "live_prompts/tests.rs"]
mod tests;
