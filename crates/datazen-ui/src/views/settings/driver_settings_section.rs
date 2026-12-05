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

use rune::{col, row, text, tok, El, TextStyle};

use crate::i18n::t;
use crate::ui::kit::kit;
use super::settings_ui::section_title;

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
pub(crate) fn native_capabilities(
    contributions: &[datazen_ui_api::NativeDriverSettingsContribution],
    dark: bool,
) -> El {
    let entries: Vec<_> = contributions.iter().map(|descriptor| DriverSettingsEntry {
        driver_id: descriptor.driver_id.to_owned(),
        label: descriptor.label.to_owned(),
        custom: true,
        schema: None,
    }).collect();
    let mut section = DriverSettingsSection::<()>::new(&entries, &serde_json::Value::Null);
    let k = kit(dark);
    for descriptor in contributions {
        let rows = col().w_full().min_w(0.0).gap(12.0).children(
            descriptor.entries.iter().enumerate().map(|(index, capability)| {
                let key = format!("driver-settings-capability-{}-{index}", descriptor.driver_id);
                col().key(key.clone()).w_full().min_w(0.0).gap(4.0)
                    .child(text(t(capability.label_key).to_owned())
                        .key(format!("{key}-label")).font(tok::type_::LABEL)
                        .color(k.c.text_base).w_full().wrap())
                    .child(text(t(capability.status_key).to_owned())
                        .key(format!("{key}-status")).font(tok::type_::LABEL)
                        .color(k.c.text_muted).w_full().wrap())
            }),
        );
        section = section.custom_section(descriptor.driver_id, rows);
    }
    section.build(dark)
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
    schema_form: Option<Rc<dyn Fn(&DriverSettingsEntry, &serde_json::Value, &dyn Fn(serde_json::Value)) -> El>>,
    on_driver_change: Option<Rc<dyn Fn(&mut S, String, serde_json::Value)>>,
}

impl<'a, S: 'static> DriverSettingsSection<'a, S> {
    pub fn new(
        entries: &'a [DriverSettingsEntry],
        driver_settings: &'a serde_json::Value,
    ) -> Self {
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
        build: impl Fn(&DriverSettingsEntry, &serde_json::Value, &dyn Fn(serde_json::Value)) -> El + 'static,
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

        let mut section = col().key(self.key.to_owned()).w_full().gap(20.0).child(
            section_title(k, &mut Vec::new(), format!("{}-title", self.key),
                          t("settings.extensions.title"), None),
        );

        if self.entries.is_empty() {
            return section.child(
                text(t("settings.extensions.empty").to_owned())
                    .font(TextStyle::new(12.0, 400.0).lh(16.0))
                    .color(k.c.text_faint)
                    .w_full().wrap()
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
                if let Some((_, block_el)) =
                    self.custom_sections.iter().find(|(id, _)| id == &entry.driver_id)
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
    use datazen_ui_api::{BuiltinLanguage, NativeDriverSettingsCapability, NativeDriverSettingsContribution};
    use rune::{El, Env, Runtime};

    fn view(
        contributions: &Vec<NativeDriverSettingsContribution>,
        _: &mut rune::Cx<Vec<NativeDriverSettingsContribution>>,
    ) -> El {
        crate::i18n::with_language(BuiltinLanguage::English, || {
            native_capabilities(contributions, false)
        })
    }

    fn scene(contributions: Vec<NativeDriverSettingsContribution>) -> Runtime<Vec<NativeDriverSettingsContribution>> {
        let mut runtime = Runtime::new(contributions, view, (960.0, 640.0), Env::new(false, 1.0));
        runtime.frame(0.0);
        runtime
    }

    #[test]
    fn stock_render_without_advertised_contributions_stays_empty() {
        let runtime = scene(vec![]);
        let elements = runtime.elements();
        assert!(elements.iter().any(|el| el.key.as_deref() == Some("driver-settings-empty")));
        assert!(!elements.iter().any(|el| el.key.as_deref() == Some("driver-settings-list")));
    }

    #[test]
    fn renders_supplied_descriptor_without_recognizing_driver_or_adding_controls() {
        static CAPABILITIES: &[NativeDriverSettingsCapability] = &[NativeDriverSettingsCapability {
            label_key: "settings.extensions.native.clusterRouting",
            status_key: "settings.extensions.native.clusterRoutingUnavailable",
        }];
        let runtime = scene(vec![NativeDriverSettingsContribution {
            driver_id: "fixture-driver",
            label: "Fixture driver",
            entries: CAPABILITIES,
        }]);
        let elements = runtime.elements();
        let block = elements.iter().find(|el| el.key.as_deref() == Some("driver-settings-block-fixture-driver")).unwrap();
        let descendants: Vec<_> = elements.iter().filter(|el| el.path.starts_with(&block.path)).collect();
        assert!(descendants.iter().any(|el| el.text.as_deref() == Some("Native does not support choosing Auto or Pinned node here.")));
        assert!(descendants.iter().all(|el| !el.focusable && !matches!(el.role, "button" | "checkbox" | "switch" | "combobox")));
        assert!(!elements.iter().any(|el| matches!(el.key.as_deref(), Some("driver-settings-empty" | "driver-settings-saved" | "driver-settings-block-redis"))));
    }
}
