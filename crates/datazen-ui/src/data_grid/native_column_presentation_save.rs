//! Persist one migrated dialog override through the Native host's path update.

use serde_json::Value;

use crate::components::data_table::column_presentation_dialog as dialog;
use crate::components::data_table::column_presentation_plan::ColumnSource;
use crate::support::value_presentation::column_overrides::{
    save_column_override, SaveColumnOverrideInput, SaveColumnOverrideReason,
};
use crate::support::value_presentation::column_presentation::ColumnSourceBase;
use crate::support::value_presentation::column_presentation_session::ColumnPresentationSession;
use crate::support::value_presentation::contracts::ColumnPresentationOverride;
use crate::support::value_presentation::settings::StoredValuePresentationSettings;
use crate::support::value_presentation::value_presentation_save::ValuePresentationSettingsUpdate;
use datazen_ui_api::{
    DesktopAdapter, NativeColumnPresentationOverrideUpdate, NativeValuePresentationUpdate,
};

pub(super) fn save(
    desktop: &mut dyn DesktopAdapter,
    session: &mut ColumnPresentationSession,
    stored: &StoredValuePresentationSettings,
    source: &ColumnSource,
    column_name: &str,
    override_value: &dialog::ColumnPresentationOverride,
) -> Result<Option<Value>, SaveColumnOverrideReason> {
    let source_base = ColumnSourceBase {
        connection_id: &source.connection_id,
        database: source.database.as_deref(),
        namespace: source.namespace.as_deref(),
        table: &source.table,
    };
    let support_override = match override_value {
        dialog::ColumnPresentationOverride::Inherit => ColumnPresentationOverride::Inherit,
        dialog::ColumnPresentationOverride::Raw => ColumnPresentationOverride::Raw,
        dialog::ColumnPresentationOverride::Custom {
            renderer_id,
            options,
        } => ColumnPresentationOverride::Custom {
            renderer_id: renderer_id.clone(),
            options: options.clone(),
        },
    };
    let mut receipt = None;
    let result = {
        let mut persist = |update: ValuePresentationSettingsUpdate<'_>| {
            let updated = match update {
                ValuePresentationSettingsUpdate::Apply(updater) => updater(stored.clone()),
                ValuePresentationSettingsUpdate::Whole(_) => return Err(()),
            };
            let key = crate::support::value_presentation::presentation_plan::column_override_key(
                &source_base.with_column(column_name),
            );
            let value = updated
                .column_overrides
                .as_ref()
                .and_then(|overrides| overrides.get(&key))
                .filter(|value| !matches!(value, ColumnPresentationOverride::Inherit))
                .map(serde_json::to_value)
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
            override_value: &support_override,
            session,
            persist: &mut persist,
        };
        save_column_override(&mut input)
    };
    result.map(|()| receipt)
}
