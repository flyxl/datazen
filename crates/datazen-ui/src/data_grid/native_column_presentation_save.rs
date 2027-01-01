//! Persist one migrated dialog override through the Native host's path update.

use serde_json::Value;

use crate::components::data_table::column_presentation_plan::ColumnSource;
use crate::support::value_presentation::column_overrides::{
    save_column_override, SaveColumnOverrideInput, SaveColumnOverrideReason,
};
use crate::support::value_presentation::column_presentation::ColumnSourceBase;
use crate::support::value_presentation::column_presentation_session::ColumnPresentationSession;
use crate::support::value_presentation::contracts::ColumnPresentationOverride;
use crate::support::value_presentation::settings::StoredValuePresentationSettings;
use datazen_ui_api::{
    DesktopAdapter, NativeColumnPresentationOverrideUpdate, NativeValuePresentationUpdate,
};

pub(super) fn save(
    desktop: &mut dyn DesktopAdapter,
    session: &mut ColumnPresentationSession,
    stored: &StoredValuePresentationSettings,
    source: &ColumnSource,
    column_name: &str,
    override_value: &ColumnPresentationOverride,
) -> Result<Option<Value>, SaveColumnOverrideReason> {
    let source_base = ColumnSourceBase {
        connection_id: &source.connection_id,
        database: source.database.as_deref(),
        namespace: source.namespace.as_deref(),
        table: &source.table,
    };
    let mut receipt = None;
    let result = {
        let mut persist = |validated: &ColumnPresentationOverride| {
            let value = (!matches!(validated, ColumnPresentationOverride::Inherit))
                .then(|| serde_json::to_value(validated))
                .transpose()
                .map_err(|_| ())?;
            let update = NativeValuePresentationUpdate {
                timestamp_renderer: None,
                rules: None,
                column_override: Some(NativeColumnPresentationOverrideUpdate {
                    connection_id: source.connection_id.clone(),
                    database: source.database.clone(),
                    namespace: source.namespace.clone(),
                    table: source.table.clone(),
                    column: column_name.to_owned(),
                    override_value: value,
                }),
            };
            receipt = Some(
                desktop
                    .update_native_value_presentation_settings(update)
                    .map_err(|_| ())?,
            );
            Ok(())
        };
        let mut input = SaveColumnOverrideInput {
            stored,
            source: Some(source_base),
            column_name,
            override_value,
            session,
            persist: &mut persist,
        };
        save_column_override(&mut input)
    };
    result.map(|()| receipt)
}

#[cfg(test)]
mod tests;
