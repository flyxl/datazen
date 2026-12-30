//! The navigator may fall back to the demo workspace. Operations on live
//! sessions must use the saved desktop inventory and driver capabilities.
use super::{AppState, ConnectionProfile, WorkspaceApi};
use datazen_ui_api::native_navigator_objects::{EditorProfile, FileCatalog};

impl AppState {
    fn live_profiles(&self) -> impl Iterator<Item = &ConnectionProfile> {
        self.desktop_connections.iter().flatten()
    }

    /// Ordinary grid controls follow the exact, canonical driver key of the
    /// open profile. A demo row or a case-insensitive alias cannot enable them.
    pub(crate) fn has_file_table_profile(&self) -> bool {
        self.desktop_connection.as_ref().is_some_and(|id| {
            self.live_profiles()
                .any(|p| &p.id == id && self.is_canonical_file_engine(&p.engine))
        })
    }

    /// Live reads and imports require the registered key, even when the
    /// navigator can resolve a differently cased display name.
    pub(crate) fn is_canonical_file_engine(&self, engine: &str) -> bool {
        self.file_catalog(engine)
            .is_some_and(|file| file.engine == engine)
    }

    /// A file action requires exactly one saved profile for this connection.
    /// Resolve only from the rendered inventory and the immutable driver catalog.
    pub(crate) fn active_file_catalog(&self) -> Option<FileCatalog<'_>> {
        let id = self.desktop_connection.as_ref()?;
        self.file_catalog(&self.unique_desktop_profile(id)?.engine)
    }

    /// Live operations never fall back to the demo inventory.
    pub(crate) fn desktop_profile(&self, id: &str) -> Option<&ConnectionProfile> {
        self.live_profiles().find(|p| p.id == id)
    }

    pub(crate) fn current_desktop_profile(&self) -> Option<&ConnectionProfile> {
        self.desktop_profile(self.desktop_connection.as_deref()?)
    }

    /// Editing a saved connection requires an unambiguous owner.
    pub(crate) fn unique_desktop_profile(&self, id: &str) -> Option<&ConnectionProfile> {
        let mut matches = self.live_profiles().filter(|p| p.id == id);
        let profile = matches.next()?;
        matches.next().is_none().then_some(profile)
    }

    pub(crate) fn file_catalog(&self, engine: &str) -> Option<FileCatalog<'_>> {
        match self.desktop.native_editor_profile(engine)? {
            EditorProfile::File(catalog) => Some(catalog),
            EditorProfile::Sql => None,
        }
    }

    /// Desktop profiles take precedence even when the loaded list is empty.
    pub(crate) fn visible_profiles(&self) -> &[ConnectionProfile] {
        self.desktop_connections
            .as_deref()
            .unwrap_or_else(|| self.workspace.connections())
    }

    pub(crate) fn visible_profile(&self, id: &str) -> Option<&ConnectionProfile> {
        self.visible_profiles().iter().find(|p| p.id == id)
    }

    /// Owned snapshot for consumers that take ownership of the whole list.
    pub fn visible_connections(&self) -> Vec<ConnectionProfile> {
        self.visible_profiles().to_vec()
    }
}
