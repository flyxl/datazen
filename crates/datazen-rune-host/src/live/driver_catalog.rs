//! Immutable facts from the same registry as the worker. Menu and dashboard
//! checks never need to lock a live connection or fetch an async driver.
use super::{native_driver_settings, DriverRegistry};
use datazen_driver_api::{query_editor::QueryEditor, DriverCategory};
use datazen_ui_api::NativeDriverSettingsContribution;
use std::collections::BTreeMap;

struct Profile {
    port: Option<u16>,
    file: bool,
    ssh: bool,
    editor: Option<&'static QueryEditor>,
}

#[derive(Default)]
pub(super) struct DriverCatalog {
    profiles: BTreeMap<String, Profile>,
    pub(super) settings: Vec<NativeDriverSettingsContribution>,
}

impl DriverCatalog {
    pub(super) async fn load(registry: &DriverRegistry) -> Self {
        let mut catalog = Self::default();
        for engine in registry.available_types() {
            let Some(driver) = registry.get(&engine).await else {
                continue;
            };
            catalog
                .settings
                .extend(native_driver_settings::admitted_contribution(&engine));
            let port = driver.default_port();
            catalog.profiles.insert(
                engine,
                Profile {
                    port,
                    file: driver.database_names_location(),
                    ssh: cfg!(unix)
                        && port.is_some()
                        && driver.driver_category() == DriverCategory::Sql,
                    editor: driver.query_editor(),
                },
            );
        }
        catalog
    }

    pub(super) fn editor(&self, engine: &str) -> Option<&'static QueryEditor> {
        self.profiles.get(engine)?.editor
    }

    pub(super) fn navigator(
        &self,
        engine: &str,
    ) -> Option<datazen_ui_api::native_navigator_objects::EditorProfile<'_>> {
        use datazen_ui_api::native_navigator_objects::{EditorProfile, FileCatalog};
        let (engine, profile) = self
            .profiles
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(engine))?;
        let editor = profile.editor?;
        Some(match (profile.file, editor.implicit_database) {
            (true, Some(name)) => EditorProfile::File(FileCatalog { engine, name }),
            _ => EditorProfile::Sql,
        })
    }

    pub(super) fn single_read(&self, engine: &str, sql: &str) -> bool {
        super::query_script::single_read(self.editor(engine), sql)
    }

    pub(super) fn port(&self, engine: &str) -> Option<u16> {
        self.profiles.get(engine)?.port
    }

    pub(super) fn file(&self, engine: &str) -> bool {
        self.profiles
            .get(engine)
            .is_some_and(|profile| profile.file)
    }

    pub(super) fn ssh(&self, engine: &str) -> bool {
        self.profiles.get(engine).is_some_and(|profile| profile.ssh)
    }
}
