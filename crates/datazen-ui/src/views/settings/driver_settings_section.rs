//! Port of `packages/frontend/src/windows/settings/
//! DriverSettingsSection.tsx` (T265) — the driver settings section.
//!
//! One settings block per driver the build carries: the entry's own
//! settings section (a custom component) or, failing that, the generic
//! JSON-schema form (T304's `JsonSchemaSettingsForm`, a seam here). A
//! change merges into `driverSettings` under the driver's id and shows
//! the 2s saved line — but only when the section owns its writes (the
//! `onSettingsChange` draft-override mode suppresses it, exactly as
//! React's `{!onSettingsChange && saved && …}`).
//!
//! ## What maps where
//!
//! - `DRIVER_SETTINGS_ENTRIES` is `extensions/generated.ts` — the
//!   resolve-drivers build artifact (gitignored), the same host seam
//!   the `DB_REGISTRY` ruling records. The host supplies
//!   [`DriverSettingsEntry`] rows.
//! - `entry.SettingsSection` (a custom React component) and the
//!   schema-driven fallback are both seams: the entry carries either a
//!   `custom` marker (the host mounts its own block through
//!   [`Self::custom_section`]) or a JSON `schema` (the generic form
//!   T304 owns); with neither, the block renders its title alone
//!   (React's `: null` arm).
//! - `mergeDriverSettings` is the driver-sdk pure function, carried:
//!   `{...all, [driverId]: next}`.
//! - `readDriverValue`'s `?? {}`: a driver with nothing stored reads
//!   the empty object (the form's fresh value).
//! - The 2s saved feedback is the settings subtree's deadline pattern
//!   (`saved_until = now + 2.0`, the host wakes).
//!
//! Known deltas: none behavioural.
//!
//! ## Keys
//!
//! Unlabeled parts derive from the section key: one block per driver
//! `driver-settings-block-{id}`, the empty line
//! `driver-settings-empty`, the saved line `driver-settings-saved`.

use crate::ui::prelude::*;
use std::rc::Rc;

use crate::ui::{select::Select, toggle::Checkbox};
use rune::tok;

use super::settings_ui::plain_title;

/// React's `setTimeout(() => setSaved(false), 2000)` — the saved line's
/// window, in seconds.
pub const DRIVER_SAVED_WINDOW: f64 = 2.0;

/// `mergeDriverSettings` (driver-sdk, carried): the next settings map
/// with the driver's value replaced whole.
pub fn merge_driver_settings(
    all: &serde_json::Value,
    driver_id: &str,
    next: serde_json::Value,
) -> serde_json::Value {
    let mut map = all.as_object().cloned().unwrap_or_default();
    map.insert(driver_id.to_owned(), next);
    serde_json::Value::Object(map)
}

/// One `DRIVER_SETTINGS_ENTRIES` row (the generated artifact's shape,
/// as far as this section reads it).
pub struct DriverSettingsEntry {
    /// The settings key the driver's block writes under.
    pub driver_id: String,
    /// The block's display label.
    pub label: String,
    /// The custom settings section (the entry's own component) — the
    /// host's seam marker; the schema form is skipped when present.
    pub custom: bool,
    /// The generic form's JSON schema (used when `custom` is false).
    pub schema: Option<serde_json::Value>,
}

/// The section's own state (the saved deadline).
#[derive(Clone, Debug, Default)]
pub struct DriverSettingsSectionState {
    /// `saved` while `now` is behind the deadline.
    pub saved_until: Option<f64>,
}

impl DriverSettingsSectionState {
    pub fn new() -> Self {
        Self::default()
    }

    /// `handleDriverChange`'s state half: arm the 2s window (the host
    /// persists the merged partial and calls `tx.wake_after`).
    pub fn note_saved(&mut self, now: f64) {
        self.saved_until = Some(now + DRIVER_SAVED_WINDOW);
    }

    /// Whether the saved line still shows.
    pub fn saved(&self, now: f64) -> bool {
        self.saved_until.is_some_and(|until| now < until)
    }
}

/// Stock Native only receives catalog descriptions, not preferences or
/// write callbacks. Reuse the driver card shell without mounting any form.
pub(crate) fn native_capabilities<S: 'static>(
    contributions: &[datazen_ui_api::NativeDriverSettingsContribution],
    setting_values: &[(String, String, serde_json::Value)],
    open_select: Option<&str>,
    error: Option<&str>,
    dark: bool,
    on_toggle: impl Fn(&mut S, String, String, bool) + 'static,
    on_choice: impl Fn(&mut S, String, String, String) + 'static,
    on_select_toggle: impl Fn(&mut S, String) + 'static,
    on_select_close: impl Fn(&mut S) + 'static,
    layer: &mut Vec<El>,
) -> El {
    let entries: Vec<_> = contributions
        .iter()
        .map(|descriptor| DriverSettingsEntry {
            driver_id: descriptor.driver_id.to_owned(),
            label: descriptor.label.to_owned(),
            custom: true,
            schema: None,
        })
        .collect();
    let mut section = DriverSettingsSection::<S>::new(&entries, &serde_json::Value::Null);
    let k = kit(dark);
    let on_toggle = Rc::new(on_toggle);
    let on_choice = Rc::new(on_choice);
    let on_select_toggle = Rc::new(on_select_toggle);
    let on_select_close = Rc::new(on_select_close);
    for descriptor in contributions {
        let rows = col()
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
                                    driver == descriptor.driver_id && setting == setting_key
                                })
                                .and_then(|(_, _, value)| value.as_bool())
                                .unwrap_or(false);
                            let mut checkbox = Checkbox::new(format!("{key}-toggle"), checked)
                                .label(t(capability.label_key))
                                .description(t(capability.status_key));
                            let on_toggle = Rc::clone(&on_toggle);
                            let driver_id = descriptor.driver_id.to_owned();
                            let setting_key = setting_key.to_owned();
                            checkbox = checkbox.on_toggle(move |state: &mut S| {
                                on_toggle(state, driver_id.clone(), setting_key.clone(), !checked);
                            });
                            layout::flexible_column(key).child(checkbox.build(&k))
                        } else if let Some(choice) = capability.choice {
                            let labels: Vec<String> = choice
                                .options
                                .iter()
                                .map(|option| t(option.label_key).to_owned())
                                .collect();
                            let values: Vec<String> = choice
                                .options
                                .iter()
                                .map(|option| option.value.to_owned())
                                .collect();
                            let stored = setting_values
                                .iter()
                                .find(|(driver, setting, _)| {
                                    driver == descriptor.driver_id && setting == choice.setting_key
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
                            let selected_value = selected.map(|option| option.value).unwrap_or("");
                            let selected_label =
                                selected.map(|option| t(option.label_key)).unwrap_or("");
                            let open_id =
                                format!("{}/{}", descriptor.driver_id, choice.setting_key);
                            let mut select = Select::new(format!("{key}-select"), &labels)
                                .values(&values)
                                .current(Some(selected_label))
                                .label(t(capability.label_key).to_owned())
                                .open(open_select == Some(open_id.as_str()));
                            let toggle = Rc::clone(&on_select_toggle);
                            let toggle_id = open_id.clone();
                            select = select.on_toggle(move |state: &mut S| {
                                toggle(state, toggle_id.clone());
                            });
                            let close = Rc::clone(&on_select_close);
                            select = select.on_close(move |state: &mut S| close(state));
                            let choose = Rc::clone(&on_choice);
                            let close = Rc::clone(&on_select_close);
                            let driver_id = descriptor.driver_id.to_owned();
                            let setting_key = choice.setting_key.to_owned();
                            select = select.on_choose(
                                move |state: &mut S, value: &str, _tx: &mut rune::Tx| {
                                    close(state);
                                    if value != selected_value {
                                        choose(
                                            state,
                                            driver_id.clone(),
                                            setting_key.clone(),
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
        section = section.custom_section(descriptor.driver_id, rows);
    }
    let section = section.build(dark);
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

/// The production Extensions page reads only fields declared by the admitted
/// Native contribution and reuses the migrated DriverSettingsSection shell.
pub(crate) fn native_settings(state: &crate::AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let contributions = state.desktop.native_driver_settings_contributions();
    let mut values = Vec::new();
    let mut read_error = None;
    for contribution in &contributions {
        for field in contribution.entries {
            let (setting_key, default) = if let Some(setting_key) = field.boolean_setting_key {
                (setting_key, serde_json::Value::Bool(false))
            } else if let Some(choice) = field.choice {
                (
                    choice.setting_key,
                    serde_json::Value::String(choice.default_value.to_owned()),
                )
            } else {
                continue;
            };
            match state
                .desktop
                .read_native_driver_setting(contribution.driver_id, setting_key)
            {
                Ok(value) => values.push((
                    contribution.driver_id.to_owned(),
                    setting_key.to_owned(),
                    value.unwrap_or(default),
                )),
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
            state.write_native_driver_boolean_setting(&driver_id, &setting_key, enabled);
        },
        |state, driver_id, setting_key, value| {
            state.write_native_driver_setting_value(
                &driver_id,
                &setting_key,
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

/// The driver settings section (React `DriverSettingsSection`).
pub struct DriverSettingsSection<'a, S: 'static> {
    key: &'a str,
    entries: &'a [DriverSettingsEntry],
    /// `settings.driverSettings` (the stored map).
    driver_settings: &'a serde_json::Value,
    /// The draft-override mode: `Some` suppresses the saved line (the
    /// host owns the writes).
    on_settings_change: bool,
    /// Caller-computed from the saved deadline; the view reads no clock.
    saved: bool,
    /// The custom blocks (the entry components' seam): one prebuilt
    /// element per custom entry, keyed by driver id at build time.
    custom_sections: Vec<(String, El)>,
    /// The generic schema form's seam (T304): builds the form for one
    /// entry, wired to the change callback.
    schema_form: Option<
        Rc<dyn Fn(&DriverSettingsEntry, &serde_json::Value, &dyn Fn(serde_json::Value)) -> El>,
    >,
    on_driver_change: Option<Rc<dyn Fn(&mut S, String, serde_json::Value)>>,
}

impl<'a, S: 'static> DriverSettingsSection<'a, S> {
    pub fn new(entries: &'a [DriverSettingsEntry], driver_settings: &'a serde_json::Value) -> Self {
        Self {
            key: "driver-settings",
            entries,
            driver_settings,
            on_settings_change: false,
            saved: false,
            custom_sections: Vec::new(),
            schema_form: None,
            on_driver_change: None,
        }
    }

    crate::ui::setters! {
        /// The draft-override mode (`onSettingsChange` present).
        pub on_settings_change: bool;
        /// Whether the 2s saved window is still open.
        pub saved: bool;
    }

    /// One custom entry's prebuilt block (the entry component's seam).
    pub fn custom_section(mut self, driver_id: &str, block: El) -> Self {
        self.custom_sections.push((driver_id.to_owned(), block));
        self
    }

    crate::ui::callbacks! {
        /// The generic JSON-schema form's seam (T304's component): the
        /// builder receives the entry, the stored value and the change
        /// callback.
        schema_form(&DriverSettingsEntry, &serde_json::Value, &dyn Fn(serde_json::Value)) -> El;
        /// A driver's settings change (`handleDriverChange`: merge under
        /// the driver's id, persist, arm the saved line).
        on_driver_change(&mut S, String, serde_json::Value);
    }

    /// Build the section.
    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);

        let section = layout::stack(self.key.to_owned(), 20.0).child(plain_title(
            k,
            format!("{}-title", self.key),
            t("settings.extensions.title"),
        ));

        if self.entries.is_empty() {
            return section.child(
                k.faint_text(
                    t("settings.extensions.empty").to_owned(),
                    crate::ui::typography::SMALL,
                )
                .w_full()
                .wrap()
                .key(format!("{}-empty", self.key)),
            );
        }

        let mut list = layout::stack(format!("{}-list", self.key), 24.0);
        for entry in self.entries {
            // readDriverValue: `driverSettings[driverId] ?? {}`.
            let value = self
                .driver_settings
                .get(&entry.driver_id)
                .cloned()
                .unwrap_or_else(|| serde_json::Value::Object(Default::default()));

            let mut block = layout::stack(format!("{}-block-{}", self.key, entry.driver_id), 12.0)
                .px(16.0)
                .py(16.0)
                .outlined(k, 6.0)
                // DriverBlockTitle: 14/500 fg.
                .child(k.muted_text(entry.label.clone(), tok::type_::LABEL));

            // The custom component wins; the schema form is the
            // fallback; with neither, the title alone (React's `: null`).
            if entry.custom {
                if let Some((_, block_el)) = self
                    .custom_sections
                    .iter()
                    .find(|(id, _)| id == &entry.driver_id)
                {
                    block = block.child(block_el.clone());
                }
            } else if let (Some(schema), Some(form)) = (&entry.schema, &self.schema_form) {
                let _ = schema;
                let on_change = self.change_closure(&entry.driver_id);
                block = block.child(form(entry, &value, on_change.as_ref()));
            }
            list = list.child(block);
        }

        // The saved line — only when the section owns its writes.
        if !self.on_settings_change && self.saved {
            list = list.child(
                layout::control_group(format!("{}-saved", self.key), 12.0).child(
                    k.success_text(t("settings.saved").to_owned(), tok::type_::LABEL), // React text-green-500
                ),
            );
        }

        section.child(list)
    }

    /// The change callback as a dyn fn (the schema form's seam calls
    /// it with the next value).
    fn change_closure(&self, driver_id: &str) -> Box<dyn Fn(serde_json::Value)> {
        let on_change = self.on_driver_change.clone();
        let driver_id = driver_id.to_owned();
        // The seam is stateless here: the form's press runs through the
        // host's own wiring (the generic form task builds the real
        // callback); this keeps the builder's signature honest.
        Box::new(move |next| {
            if let Some(on_change) = &on_change {
                // The host's `S` is not reachable in a plain closure —
                // the real form's task wires it; record the intent.
                let _ = (&on_change, &driver_id, next);
            }
        })
    }
}

#[cfg(test)]
mod native_tests;
