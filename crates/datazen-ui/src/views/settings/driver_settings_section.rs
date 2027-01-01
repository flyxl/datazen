//! The live driver settings view. Capabilities come directly from the
//! host's admitted, typed descriptor catalog. Only declared controls can
//! issue writes, and the host revalidates the driver/setting and value.

use crate::ui::prelude::*;
use std::rc::Rc;

use crate::ui::{select::Select, toggle::Checkbox};
use rune::tok;

use super::settings_ui::plain_title;

/// Render the actual admitted controls in their original driver cards.
pub(crate) fn native_capabilities<S: 'static>(
    contributions: &[datazen_ui_api::NativeDriverSettingsContribution],
    setting_values: &[(&str, &str, serde_json::Value)],
    open_select: Option<&str>,
    error: Option<&str>,
    dark: bool,
    on_toggle: impl Fn(&mut S, &'static str, &'static str, bool) + 'static,
    on_choice: impl Fn(&mut S, &'static str, &'static str, String) + 'static,
    on_select_toggle: impl Fn(&mut S, String) + 'static,
    on_select_close: impl Fn(&mut S) + 'static,
    layer: &mut Vec<El>,
) -> El {
    let k = kit(dark);
    let on_toggle = Rc::new(on_toggle);
    let on_choice = Rc::new(on_choice);
    let on_select_toggle = Rc::new(on_select_toggle);
    let on_select_close = Rc::new(on_select_close);
    let mut section = layout::stack("driver-settings", 20.0).child(plain_title(
        k,
        "driver-settings-title",
        t("settings.extensions.title"),
    ));
    if contributions.is_empty() {
        section = section.child(
            k.faint_text(
                t("settings.extensions.empty").to_owned(),
                crate::ui::typography::SMALL,
            )
            .w_full()
            .wrap()
            .key("driver-settings-empty"),
        );
    } else {
        let mut list = layout::stack("driver-settings-list", 24.0);
        for descriptor in contributions {
            let rows =
                col()
                    .fit_width()
                    .gap(12.0)
                    .children(
                        descriptor
                            .entries
                            .iter()
                            .enumerate()
                            .map(|(index, capability)| {
                                let key = format!(
                                    "driver-settings-capability-{}-{index}",
                                    descriptor.driver_id
                                );
                                if let Some(setting_key) = capability.boolean_setting_key {
                                    let checked = setting_values
                                        .iter()
                                        .find(|(driver, setting, _)| {
                                            *driver == descriptor.driver_id
                                                && *setting == setting_key
                                        })
                                        .and_then(|(_, _, value)| value.as_bool())
                                        .unwrap_or(false);
                                    let mut checkbox =
                                        Checkbox::new(format!("{key}-toggle"), checked)
                                            .label(t(capability.label_key))
                                            .description(t(capability.status_key));
                                    let on_toggle = Rc::clone(&on_toggle);
                                    let driver_id = descriptor.driver_id;
                                    checkbox = checkbox.on_toggle(move |state: &mut S| {
                                        on_toggle(state, driver_id, setting_key, !checked);
                                    });
                                    layout::flexible_column(key).child(checkbox.build(&k))
                                } else if let Some(choice) = capability.choice {
                                    let stored = setting_values
                                        .iter()
                                        .find(|(driver, setting, _)| {
                                            *driver == descriptor.driver_id
                                                && *setting == choice.setting_key
                                        })
                                        .and_then(|(_, _, value)| value.as_str());
                                    let selected = choice
                                        .options
                                        .iter()
                                        .find(|option| Some(option.value) == stored)
                                        .or_else(|| {
                                            choice
                                                .options
                                                .iter()
                                                .find(|option| option.value == choice.default_value)
                                        });
                                    let selected_value =
                                        selected.map(|option| option.value).unwrap_or("");
                                    let selected_label =
                                        selected.map(|option| t(option.label_key)).unwrap_or("");
                                    let open_id =
                                        format!("{}/{}", descriptor.driver_id, choice.setting_key);
                                    let mut select = Select::from_pairs(
                                        format!("{key}-select"),
                                        choice
                                            .options
                                            .iter()
                                            .map(|option| (option.value, t(option.label_key))),
                                    )
                                    .current(Some(selected_label))
                                    .label(t(capability.label_key).to_owned())
                                    .open(open_select == Some(open_id.as_str()));
                                    let toggle = Rc::clone(&on_select_toggle);
                                    select = select.on_toggle(move |state: &mut S| {
                                        toggle(state, open_id.clone());
                                    });
                                    let close = Rc::clone(&on_select_close);
                                    select = select.on_close(move |state: &mut S| close(state));
                                    let choose = Rc::clone(&on_choice);
                                    let close = Rc::clone(&on_select_close);
                                    let driver_id = descriptor.driver_id;
                                    let setting_key = choice.setting_key;
                                    select = select.on_choose(
                                        move |state: &mut S, value: &str, _tx: &mut rune::Tx| {
                                            close(state);
                                            if value != selected_value {
                                                choose(
                                                    state,
                                                    driver_id,
                                                    setting_key,
                                                    value.to_owned(),
                                                );
                                            }
                                        },
                                    );
                                    layout::flexible_stack(key.clone(), 4.0)
                                        .child(
                                            k.base_text(
                                                t(capability.label_key).to_owned(),
                                                tok::type_::LABEL,
                                            )
                                            .key(format!("{key}-label"))
                                            .w_full()
                                            .wrap(),
                                        )
                                        .child(select.build(&k, layer))
                                } else {
                                    layout::flexible_stack(key.clone(), 4.0)
                                        .child(
                                            k.base_text(
                                                t(capability.label_key).to_owned(),
                                                tok::type_::LABEL,
                                            )
                                            .key(format!("{key}-label"))
                                            .w_full()
                                            .wrap(),
                                        )
                                        .child(
                                            k.muted_text(
                                                t(capability.status_key).to_owned(),
                                                tok::type_::LABEL,
                                            )
                                            .key(format!("{key}-status"))
                                            .w_full()
                                            .wrap(),
                                        )
                                }
                            }),
                    );
            list = list.child(
                layout::stack(
                    format!("driver-settings-block-{}", descriptor.driver_id),
                    12.0,
                )
                .px(16.0)
                .py(16.0)
                .outlined(k, 6.0)
                .child(k.muted_text(descriptor.label.to_owned(), tok::type_::LABEL))
                .child(rows),
            );
        }
        section = section.child(list);
    }
    if let Some(error) = error {
        layout::stack("driver-settings-native-content", 8.0)
            .child(section)
            .child(
                k.error_text(error.to_owned(), tok::type_::LABEL)
                    .key("driver-settings-error")
                    .w_full()
                    .wrap(),
            )
    } else {
        section
    }
}

/// The Extensions page reads only fields declared by the admitted descriptor.
pub(crate) fn native_settings(state: &crate::AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let contributions = state.desktop.native_driver_settings_contributions();
    let mut values = Vec::new();
    let mut read_error = None;
    for contribution in &contributions {
        for field in contribution.entries {
            let Some(setting_key) = field
                .boolean_setting_key
                .or_else(|| field.choice.map(|choice| choice.setting_key))
            else {
                continue;
            };
            match state
                .desktop
                .read_native_driver_setting(contribution.driver_id, setting_key)
            {
                Ok(Some(value)) => values.push((contribution.driver_id, setting_key, value)),
                Ok(None) => {}
                Err(error) => read_error = Some(error),
            }
        }
    }
    let error = read_error.or_else(|| state.native_driver_settings_error.clone());
    native_capabilities::<crate::AppState>(
        &contributions,
        &values,
        state.settings_content.open_contribution_select.as_deref(),
        error.as_deref(),
        dark,
        |state, driver_id, setting_key, enabled| {
            state.write_native_driver_boolean_setting(driver_id, setting_key, enabled);
        },
        |state, driver_id, setting_key, value| {
            state.write_native_driver_setting_value(
                driver_id,
                setting_key,
                serde_json::Value::String(value),
            );
        },
        |state, open_id| {
            state.settings_content.open_contribution_select =
                if state.settings_content.open_contribution_select.as_deref() == Some(&open_id) {
                    None
                } else {
                    Some(open_id)
                };
        },
        |state| state.settings_content.close_select(),
        layer,
    )
}

#[cfg(test)]
mod native_tests;
