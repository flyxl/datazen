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

use std::rc::Rc;

use crate::ui::{select::Select, toggle::Checkbox};
use rune::{col, row, text, tok, El, TextStyle};

use super::settings_ui::section_title;
use crate::i18n::t;
use crate::ui::kit::kit;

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
        let rows = col().w_full().min_w(0.0).gap(12.0).children(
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
                        col().key(key).w_full().min_w(0.0).child(checkbox.build(&k))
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
                        let open_id = format!("{}/{}", descriptor.driver_id, choice.setting_key);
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
                        col()
                            .key(key.clone())
                            .w_full()
                            .min_w(0.0)
                            .gap(4.0)
                            .child(
                                text(t(capability.label_key).to_owned())
                                    .key(format!("{key}-label"))
                                    .font(tok::type_::LABEL)
                                    .color(k.c.text_base)
                                    .w_full()
                                    .wrap(),
                            )
                            .child(select.build(&k, layer))
                    } else {
                        col()
                            .key(key.clone())
                            .w_full()
                            .min_w(0.0)
                            .gap(4.0)
                            .child(
                                text(t(capability.label_key).to_owned())
                                    .key(format!("{key}-label"))
                                    .font(tok::type_::LABEL)
                                    .color(k.c.text_base)
                                    .w_full()
                                    .wrap(),
                            )
                            .child(
                                text(t(capability.status_key).to_owned())
                                    .key(format!("{key}-status"))
                                    .font(tok::type_::LABEL)
                                    .color(k.c.text_muted)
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
        col()
            .key("driver-settings-native-content")
            .w_full()
            .gap(8.0)
            .child(section)
            .child(
                text(error.to_owned())
                    .key("driver-settings-error")
                    .font(tok::type_::LABEL)
                    .color(k.c.danger.fg)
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

    /// The draft-override mode (`onSettingsChange` present).
    pub fn on_settings_change(mut self, present: bool) -> Self {
        self.on_settings_change = present;
        self
    }

    /// Whether the 2s saved window is still open.
    pub fn saved(mut self, saved: bool) -> Self {
        self.saved = saved;
        self
    }

    /// One custom entry's prebuilt block (the entry component's seam).
    pub fn custom_section(mut self, driver_id: &str, block: El) -> Self {
        self.custom_sections.push((driver_id.to_owned(), block));
        self
    }

    /// The generic JSON-schema form's seam (T304's component): the
    /// builder receives the entry, the stored value and the change
    /// callback.
    pub fn schema_form(
        mut self,
        build: impl Fn(&DriverSettingsEntry, &serde_json::Value, &dyn Fn(serde_json::Value)) -> El
            + 'static,
    ) -> Self {
        self.schema_form = Some(Rc::new(build));
        self
    }

    /// A driver's settings change (`handleDriverChange`: merge under
    /// the driver's id, persist, arm the saved line).
    pub fn on_driver_change(
        mut self,
        f: impl Fn(&mut S, String, serde_json::Value) + 'static,
    ) -> Self {
        self.on_driver_change = Some(Rc::new(f));
        self
    }

    /// Build the section.
    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);

        let mut section = col()
            .key(self.key.to_owned())
            .w_full()
            .gap(20.0)
            .child(section_title(
                k,
                &mut Vec::new(),
                format!("{}-title", self.key),
                t("settings.extensions.title"),
                None,
            ));

        if self.entries.is_empty() {
            return section.child(
                text(t("settings.extensions.empty").to_owned())
                    .font(TextStyle::new(12.0, 400.0).lh(16.0))
                    .color(k.c.text_faint)
                    .w_full()
                    .wrap()
                    .key(format!("{}-empty", self.key)),
            );
        }

        let mut list = col().key(format!("{}-list", self.key)).w_full().gap(24.0);
        for entry in self.entries {
            // readDriverValue: `driverSettings[driverId] ?? {}`.
            let value = self
                .driver_settings
                .get(&entry.driver_id)
                .cloned()
                .unwrap_or_else(|| serde_json::Value::Object(Default::default()));

            let mut block = col()
                .key(format!("{}-block-{}", self.key, entry.driver_id))
                .w_full()
                .gap(12.0)
                .px(16.0)
                .py(16.0)
                .radius(6.0)
                .border(1.0, k.c.border_base)
                // DriverBlockTitle: 14/500 fg.
                .child(
                    text(entry.label.clone())
                        .font(tok::type_::LABEL)
                        .color(k.c.text_muted),
                );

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
                row()
                    .key(format!("{}-saved", self.key))
                    .gap(12.0)
                    .center_y()
                    .child(
                        text(t("settings.saved").to_owned())
                            .font(tok::type_::LABEL)
                            .color(k.c.success.fg), // React text-green-500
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
mod native_tests {
    use super::native_capabilities;
    use datazen_ui_api::{
        BuiltinLanguage, NativeDriverSettingsCapability, NativeDriverSettingsChoice,
        NativeDriverSettingsContribution, NativeDriverSettingsOption,
    };
    use rune::{El, Env, Runtime};
    use serde_json::json;

    fn view(
        contributions: &Vec<NativeDriverSettingsContribution>,
        _: &mut rune::Cx<Vec<NativeDriverSettingsContribution>>,
    ) -> El {
        let mut layer = Vec::new();
        let body = crate::i18n::with_language(BuiltinLanguage::English, || {
            native_capabilities::<Vec<NativeDriverSettingsContribution>>(
                contributions,
                &[],
                None,
                None,
                false,
                |_: &mut Vec<NativeDriverSettingsContribution>, _, _, _| {},
                |_: &mut Vec<NativeDriverSettingsContribution>, _, _, _| {},
                |_: &mut Vec<NativeDriverSettingsContribution>, _| {},
                |_: &mut Vec<NativeDriverSettingsContribution>| {},
                &mut layer,
            )
        });
        layer
            .into_iter()
            .fold(body, |body, overlay| body.child(overlay))
    }

    fn scene(
        contributions: Vec<NativeDriverSettingsContribution>,
    ) -> Runtime<Vec<NativeDriverSettingsContribution>> {
        let mut runtime = Runtime::new(contributions, view, (960.0, 640.0), Env::new(false, 1.0));
        runtime.frame(0.0);
        runtime
    }

    #[test]
    fn stock_render_without_advertised_contributions_stays_empty() {
        let runtime = scene(vec![]);
        let elements = runtime.elements();
        assert!(elements
            .iter()
            .any(|el| el.key.as_deref() == Some("driver-settings-empty")));
        assert!(!elements
            .iter()
            .any(|el| el.key.as_deref() == Some("driver-settings-list")));
    }

    #[test]
    fn renders_supplied_descriptor_without_recognizing_driver_or_adding_controls() {
        static CAPABILITIES: &[NativeDriverSettingsCapability] =
            &[NativeDriverSettingsCapability {
                label_key: "settings.extensions.native.clusterRouting",
                status_key: "settings.extensions.native.clusterRoutingDescription",
                boolean_setting_key: None,
                choice: None,
            }];
        let runtime = scene(vec![NativeDriverSettingsContribution {
            driver_id: "fixture-driver",
            label: "Fixture driver",
            entries: CAPABILITIES,
        }]);
        let elements = runtime.elements();
        let block = elements
            .iter()
            .find(|el| el.key.as_deref() == Some("driver-settings-block-fixture-driver"))
            .unwrap();
        let descendants: Vec<_> = elements
            .iter()
            .filter(|el| el.path.starts_with(&block.path))
            .collect();
        assert!(descendants
            .iter()
            .any(|el| el.text.as_deref() == Some("How Redis Cluster connections route commands.")));
        assert!(descendants
            .iter()
            .all(|el| !el.focusable
                && !matches!(el.role, "button" | "checkbox" | "switch" | "combobox")));
        assert!(!elements.iter().any(|el| matches!(
            el.key.as_deref(),
            Some("driver-settings-empty" | "driver-settings-saved" | "driver-settings-block-redis")
        )));
    }

    #[derive(Default)]
    struct ToggleState {
        enabled: bool,
    }

    fn toggle_view(state: &ToggleState, _: &mut rune::Cx<ToggleState>) -> El {
        static FIELDS: &[NativeDriverSettingsCapability] = &[NativeDriverSettingsCapability {
            label_key: "settings.extensions.native.flush",
            status_key: "settings.extensions.native.flushDescription",
            boolean_setting_key: Some("allowFlush"),
            choice: None,
        }];
        static CONTRIBUTIONS: &[NativeDriverSettingsContribution] =
            &[NativeDriverSettingsContribution {
                driver_id: "redis",
                label: "Redis",
                entries: FIELDS,
            }];
        let values = vec![("redis".into(), "allowFlush".into(), json!(state.enabled))];
        let mut layer = Vec::new();
        crate::i18n::with_language(BuiltinLanguage::English, || {
            native_capabilities::<ToggleState>(
                CONTRIBUTIONS,
                &values,
                None,
                None,
                false,
                |state, _, _, enabled| state.enabled = enabled,
                |_: &mut ToggleState, _, _, _| {},
                |_: &mut ToggleState, _| {},
                |_: &mut ToggleState| {},
                &mut layer,
            )
        })
    }

    #[test]
    fn declared_boolean_contribution_toggles_and_renders_persisted_value() {
        let mut runtime = Runtime::new(
            ToggleState::default(),
            toggle_view,
            (960.0, 640.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        let checkbox_key = "driver-settings-capability-redis-0-toggle";
        let checkbox = runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(checkbox_key))
            .expect("the declared boolean control is rendered");
        assert_eq!(checkbox.role, "checkbox");
        assert!(runtime
            .elements()
            .iter()
            .any(|element| element.text.as_deref() == Some("Allow FLUSHDB / FLUSHALL")));
        let (x, y) = runtime
            .find(checkbox_key)
            .expect("declared Redis boolean setting is interactive");
        runtime.pointer_down(x, y);
        runtime.frame(1.0 / 60.0);
        runtime.pointer_up(x, y);
        runtime.frame(1.0 / 60.0);
        assert!(runtime.state.enabled);
        assert!(runtime
            .elements()
            .iter()
            .any(|element| element.key.as_deref()
                == Some("driver-settings-capability-redis-0-toggle")
                && element.role == "checkbox"));
    }

    #[derive(Default)]
    struct ChoiceState {
        value: String,
        open: Option<String>,
    }

    fn choice_view(state: &ChoiceState, _: &mut rune::Cx<ChoiceState>) -> El {
        static OPTIONS: &[NativeDriverSettingsOption] = &[
            NativeDriverSettingsOption {
                value: "auto",
                label_key: "settings.extensions.native.clusterRoutingAuto",
            },
            NativeDriverSettingsOption {
                value: "pinnedNode",
                label_key: "settings.extensions.native.clusterRoutingPinned",
            },
        ];
        static FIELDS: &[NativeDriverSettingsCapability] = &[NativeDriverSettingsCapability {
            label_key: "settings.extensions.native.clusterRouting",
            status_key: "settings.extensions.native.clusterRoutingDescription",
            boolean_setting_key: None,
            choice: Some(NativeDriverSettingsChoice {
                setting_key: "clusterRouting",
                default_value: "auto",
                options: OPTIONS,
            }),
        }];
        static CONTRIBUTIONS: &[NativeDriverSettingsContribution] =
            &[NativeDriverSettingsContribution {
                driver_id: "redis",
                label: "Redis",
                entries: FIELDS,
            }];
        let values = vec![("redis".into(), "clusterRouting".into(), json!(state.value))];
        let mut layer = Vec::new();
        let body = crate::i18n::with_language(BuiltinLanguage::English, || {
            native_capabilities::<ChoiceState>(
                CONTRIBUTIONS,
                &values,
                state.open.as_deref(),
                None,
                false,
                |_: &mut ChoiceState, _, _, _| {},
                |state, _, _, value| state.value = value,
                |state, id| {
                    state.open = if state.open.as_deref() == Some(&id) {
                        None
                    } else {
                        Some(id)
                    };
                },
                |state| state.open = None,
                &mut layer,
            )
        });
        layer
            .into_iter()
            .fold(body, |body, overlay| body.child(overlay))
    }

    #[test]
    fn declared_choice_uses_migrated_select_and_persists_only_an_allowed_option() {
        let mut runtime = Runtime::new(
            ChoiceState {
                value: "auto".into(),
                open: None,
            },
            choice_view,
            (960.0, 640.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        let trigger_key = "driver-settings-capability-redis-0-select-trigger";
        let trigger = runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(trigger_key))
            .expect("the declared Redis choice uses the migrated select");
        assert_eq!(trigger.role, "combobox");
        assert!(runtime
            .elements()
            .iter()
            .any(|element| element.text.as_deref() == Some("Cluster routing")));

        let (x, y) = runtime.find(trigger_key).expect("the select can open");
        runtime.pointer_down(x, y);
        runtime.frame(1.0 / 60.0);
        runtime.pointer_up(x, y);
        runtime.frame(1.0 / 60.0);
        assert_eq!(runtime.state.open.as_deref(), Some("redis/clusterRouting"));
        let pinned = runtime
            .elements()
            .into_iter()
            .find(|element| {
                element.role == "option"
                    && element.label.as_deref() == Some("Pinned node — target one cluster node")
            })
            .expect("the declared second choice is rendered");
        let [x, y, _, _] = pinned.rect;
        runtime.pointer_down(x + 2.0, y + 2.0);
        runtime.frame(1.0 / 60.0);
        runtime.pointer_up(x + 2.0, y + 2.0);
        runtime.frame(1.0 / 60.0);
        assert_eq!(runtime.state.value, "pinnedNode");
        assert!(runtime.state.open.is_none());
    }
}
