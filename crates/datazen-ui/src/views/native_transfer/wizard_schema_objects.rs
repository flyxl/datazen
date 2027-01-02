use crate::ui::typography::styled_text;
use crate::{
    commands::schema_diff::selection::ObjectSide,
    native_schema_objects_state::catalog_busy,
    state_def::AppState,
    ui::theme::{app_theme, colors},
    views::schema_diff::schema_diff_unified_objects_picker::SchemaDiffUnifiedObjectsPicker,
};
use rune::{El, TextStyle};

pub(super) fn picker(state: &AppState, dark: bool, stacked: bool) -> El {
    let draft = &state.tools.native_transfer;
    let form = &draft.schema_objects;
    let picker = &form.picker;
    let cross_dialect = draft.schema_cross_dialect();
    let mut body = crate::ui::layout::stack("native-schema-objects", 8.0);
    if let Some(error) = &form.error {
        body = body
            .child(styled_text(
                error.clone(),
                TextStyle::new(12.0, 500.0),
                colors(dark).fg_muted,
            ))
            .child(super::button(
                "native-schema-object-retry",
                crate::i18n::t("common.retry"),
                app_theme(dark),
                |state| state.load_schema_objects(None, true),
            ));
    }
    body.child(
        SchemaDiffUnifiedObjectsPicker::<AppState>::new(
            catalog_busy(form),
            picker.source_objects(),
            picker.target_objects(),
            picker.selected_source_keys(),
            picker.selected_target_keys(),
            &picker.errors().source,
            &picker.errors().target,
            cross_dialect,
        )
        .stacked(stacked)
        .groups(&form.kind_overrides, |state, side, kind| {
            let overrides = &mut state.tools.native_transfer.schema_objects.kind_overrides;
            if let Some(index) = overrides.iter().position(|entry| *entry == (side, kind)) {
                overrides.remove(index);
            } else {
                overrides.push((side, kind));
            }
        })
        .on_toggle_source(|state, object| state.toggle_schema_object(ObjectSide::Source, object))
        .on_toggle_target(|state, object| state.toggle_schema_object(ObjectSide::Target, object))
        .on_select_all(AppState::select_schema_objects)
        .on_clear_selections(|state| {
            state.select_schema_objects(ObjectSide::Source, false);
            state.select_schema_objects(ObjectSide::Target, false);
        })
        .on_retry(|state| state.load_schema_objects(None, true))
        .build(dark),
    )
}
