//! Host wiring for the migrated React table-data and value-presentation
//! settings sections. The views stay reusable; this module owns Native reads,
//! writes and verification.

use rune::{El, TextEdit};
use rune_kit::Kit;

use crate::state_def::AppState;
use crate::support::value_presentation::contracts::PresentationEnvironment;
use crate::support::value_presentation::presentation_plan::resolve_presentation_environment;
use crate::support::value_presentation::settings::parse_stored_value_presentation_settings;
use crate::support::value_presentation::timestamp_contribution::TIMESTAMP_CONTRIBUTION_ID;
use crate::views::settings::table_data_settings_section::{
    TableDataField, TableDataSettings, TableDataSettingsSection, TableDataSettingsState,
};
use crate::views::settings::value_presentation_settings_section::{
    SavePlan, ValuePresentationSettingsSection, ValuePresentationSettingsSectionState,
};

fn read_table_data(state: &AppState) -> Result<TableDataSettings, String> {
    let row_count_mode = state.desktop.read_native_row_count_mode()?;
    let default_table_sort = state.desktop.read_native_default_table_sort()?;
    let grid_density = state.desktop.read_native_grid_density()?;
    Ok(TableDataSettings {
        row_count_mode,
        row_count_estimate_threshold: state.desktop.read_native_row_count_estimate_threshold()?,
        default_table_sort,
        grid_density,
        grid_alternating_rows: state.desktop.read_native_grid_alternating_rows()?,
        grid_row_numbers: state.desktop.read_native_grid_row_numbers()?,
        grid_auto_hide_scrollbar: state.desktop.read_native_grid_auto_hide_scrollbar()?,
    })
}

/// Refresh the settings snapshot when the Data Browsing route is entered.
pub(crate) fn refresh(state: &mut AppState) {
    state.settings_content.native_table_data_settings = read_table_data(state)
        .ok()
        .map(|settings| TableDataSettingsState::new(&settings));
    state.settings_content.native_value_presentation_environment = Some(
        resolve_presentation_environment(Some(state.builtin_language().code())),
    );
    state.settings_content.native_value_presentation_settings = state
        .desktop
        .read_native_value_presentation_settings()
        .ok()
        .map(|stored| {
            let parsed = parse_stored_value_presentation_settings(&stored);
            ValuePresentationSettingsSectionState::new(&parsed)
        });
}

fn table_state_mut(state: &mut AppState) -> &mut TableDataSettingsState {
    state
        .settings_content
        .native_table_data_settings
        .get_or_insert_with(|| TableDataSettingsState::new(&TableDataSettings::default()))
}

fn threshold_edit_mut(state: &mut AppState) -> &mut TextEdit {
    &mut table_state_mut(state).threshold_edit
}

fn value_presentation_state_mut(
    state: &mut AppState,
) -> &mut ValuePresentationSettingsSectionState {
    state
        .settings_content
        .native_value_presentation_settings
        .get_or_insert_with(|| {
            let defaults =
                crate::support::value_presentation::settings::default_value_presentation_settings();
            ValuePresentationSettingsSectionState::new(&defaults)
        })
}

fn update_table_field(state: &mut AppState, field: TableDataField) {
    let result = match field {
        TableDataField::RowCountMode(mode) => state.desktop.write_native_row_count_mode(mode),
        TableDataField::RowCountEstimateThreshold(rows) => state
            .desktop
            .write_native_row_count_estimate_threshold(rows),
        TableDataField::DefaultTableSort(sort) => {
            state.desktop.write_native_default_table_sort(sort)
        }
        TableDataField::GridDensity(density) => state.desktop.write_native_grid_density(density),
        TableDataField::GridAlternatingRows(enabled) => {
            state.desktop.write_native_grid_alternating_rows(enabled)
        }
        TableDataField::GridRowNumbers(enabled) => {
            state.desktop.write_native_grid_row_numbers(enabled)
        }
        TableDataField::GridAutoHideScrollbar(enabled) => {
            state.desktop.write_native_grid_auto_hide_scrollbar(enabled)
        }
    };
    match result {
        Err(error) => state.settings_error = Some(error),
        Ok(()) => match read_table_data(state) {
            Ok(settings) => {
                if let Some(current) = state.settings_content.native_table_data_settings.as_mut() {
                    if matches!(field, TableDataField::RowCountEstimateThreshold(_)) {
                        current.resync_settings_preserving_threshold_draft(&settings);
                    } else {
                        current.resync(&settings);
                    }
                }
                state.settings_error = None;
            }
            Err(error) => state.settings_error = Some(error),
        },
    }
}

pub(crate) fn table_section(
    state: &AppState,
    dark: bool,
    kit: &Kit,
    layer: &mut Vec<El>,
) -> Option<El> {
    let section = state.settings_content.native_table_data_settings.as_ref()?;
    Some(
        TableDataSettingsSection::new(section, dark, table_state_mut, threshold_edit_mut)
            .on_update_field(update_table_field)
            .build(kit, layer),
    )
}

fn save_value_presentation(state: &mut AppState, plan: SavePlan) {
    let timestamp_renderer = if plan.format_dirty {
        match serde_json::to_value(&plan.options) {
            Ok(options) => Some(datazen_ui_api::NativeTimestampRendererUpdate {
                enabled: plan.enabled,
                options,
            }),
            Err(_) => {
                value_presentation_state_mut(state).note_save_error();
                return;
            }
        }
    } else {
        None
    };
    let rules = if plan.rules_dirty {
        match plan
            .rules
            .iter()
            .map(|rule| serde_json::to_value(rule))
            .collect::<Result<Vec<_>, _>>()
        {
            Ok(rules) => Some(rules),
            Err(_) => {
                value_presentation_state_mut(state).note_save_error();
                return;
            }
        }
    } else {
        None
    };
    match state.desktop.update_native_value_presentation_settings(
        datazen_ui_api::NativeValuePresentationUpdate {
            timestamp_renderer,
            rules,
            column_override: None,
        },
    ) {
        Ok(stored) => {
            crate::data_grid::native_column_presentation::refresh_from_stored_value(state, &stored);
            let parsed = parse_stored_value_presentation_settings(&stored);
            let panel = value_presentation_state_mut(state);
            panel.note_stored(&parsed);
            panel.note_save_ok();
        }
        Err(_) => value_presentation_state_mut(state).note_save_error(),
    }
}

pub(crate) fn value_presentation_section(
    state: &AppState,
    dark: bool,
    kit: &Kit,
    layer: &mut Vec<El>,
) -> Option<El> {
    let section = state
        .settings_content
        .native_value_presentation_settings
        .as_ref()?;
    let environment = state
        .settings_content
        .native_value_presentation_environment
        .as_ref()?;
    let environment = PresentationEnvironment {
        locale: &environment.locale,
        local_time_zone: &environment.local_time_zone,
    };
    let contribution = state
        .value_presentation_registry
        .get(TIMESTAMP_CONTRIBUTION_ID);
    Some(
        ValuePresentationSettingsSection::new(
            section,
            dark,
            value_presentation_state_mut,
            contribution,
            environment,
        )
        .on_save(save_value_presentation)
        .build(kit, layer),
    )
}

pub(crate) fn has_table_settings(state: &AppState) -> bool {
    state.settings_content.native_table_data_settings.is_some()
}

pub(crate) fn has_value_presentation_settings(state: &AppState) -> bool {
    state
        .settings_content
        .native_value_presentation_settings
        .is_some()
}
