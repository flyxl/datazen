//! Projects the driver's public command catalog into the shared workflow form.

use super::workflow_form::{WorkflowCommandDefinition, WorkflowCommandMetadata};

pub(crate) fn from_driver_catalog(
    definitions: Vec<datazen_ui_api::DriverCommandDefinition>,
) -> Vec<WorkflowCommandDefinition> {
    definitions
        .into_iter()
        .map(|definition| WorkflowCommandDefinition {
            id: definition.id,
            name: definition.name,
            description: definition.description,
            input_schema: definition.input_schema,
            metadata: WorkflowCommandMetadata {
                category: Some(definition.metadata.category.as_str().to_owned()),
                risk: definition
                    .metadata
                    .risk
                    .map(|risk| risk.as_str().to_owned()),
                workflow: definition.metadata.workflow,
                deprecated: definition.metadata.deprecated,
            },
        })
        .collect()
}
