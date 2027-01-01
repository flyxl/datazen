use super::*;

pub trait SqlWorkspacePort {
    desktop_fallback! {
        false;
        /// Dedicated worker port for the formal Editor legacy snippet controls.
        fn supports_native_legacy_snippets(&self) -> bool;
        /// Whether Connections Home may read persisted query history.
        fn supports_global_query_history(&self) -> bool;
        /// The native picker may save a frozen selection from global query history.
        fn supports_history_sql_export(&self) -> bool;
        /// This adapter owns the stock typed close path rather than the demo.
        fn supports_native_sql_close(&self) -> bool;
        /// The saved favorite queries (T6), newest first. The default answers
        /// the fixed error; the demo process has no favorites store.
        /// Whether toolbar Favorites use the scoped worker rather than the legacy list.
        fn supports_native_toolbar_favorites(&self) -> bool;
        fn supports_native_query_retention(&self) -> bool;
        fn supports_global_query_history_clear(&self) -> bool;
    }

    fn begin_native_legacy_snippets(
        &mut self,
        _owner: native_legacy_snippets::Owner,
        _request: native_legacy_snippets::Request,
    ) -> Result<(), native_legacy_snippets::Error> {
        Err(native_legacy_snippets::Error::Unsupported)
    }

    desktop_fallback! {
        None;
        fn poll_native_legacy_snippets(&mut self) -> Option<native_legacy_snippets::Delivery>;
        /// Only exact attachments with a real close worker are advertised.
        fn native_sql_close_owner(&self) -> Option<native_sql_close::Owner>;
        fn poll_native_sql_close(&mut self) -> Option<native_sql_close::Delivery>;
        fn workspace_sql_file_target(&self, _database: &str) -> Option<WorkspaceSqlFileTarget>;
        /// Live scoped toolbar read capability. No filesystem path or provider
        /// metadata is returned through the owner token.
        fn native_toolbar_favorites_owner(&self) -> Option<ToolbarFavoritesOwner>;
        /// Effective favorites directory shown by the query sidebar, when the
        /// host has a file-backed favorites store.
        fn favorites_root(&self) -> Option<String>;
        fn poll_native_query_retention(
            &mut self,
            _surface: native_query_retention::Surface,
        ) -> Option<native_query_retention::Delivery>;
    }

    fn begin_native_sql_close(
        &mut self,
        _request: native_sql_close::Request,
    ) -> Result<(), native_sql_close::Outcome> {
        Err(native_sql_close::Outcome::Unavailable)
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
        fn read_dropped_sql(
            &self,
            _path: std::path::PathBuf,
        ) -> Result<std::sync::mpsc::Receiver<Result<String, String>>, String>;
        fn open_workspace_sql_file_port(
            &self,
            _target: &WorkspaceSqlFileTarget,
            _connection_name: &str,
        ) -> Result<(Box<dyn DesktopAdapter>, BackupWindowSession), String>;
        fn favorites(&self) -> Result<Vec<FavoriteSpec>, String>;
        /// Save a favorite (T6): returns the id it was given. The connection is
        /// the id of the persisted connection the query belongs to, or an empty
        /// string for an unsaved editor's query.
        fn save_favorite(
            &mut self,
            _connection: &str,
            _title: &str,
            _sql: &str,
        ) -> Result<String, String>;
        /// Rename a favorite (T6): the title changes, the file does not.
        fn rename_favorite(&mut self, _id: &str, _title: &str) -> Result<(), String>;
        /// Delete a favorite (T6): the bytes move to the store's trash, the
        /// panel stops listing the entry.
        fn delete_favorite(&mut self, _id: &str) -> Result<(), String>;
        /// The saved SQL snippets (T3): the host's once its file store persists
        /// them; the fixed error means the memory port answers instead.
        fn snippets(&self) -> Result<Vec<Snippet>, String>;
        /// Create a snippet through the host (T3); an existing name is refused.
        fn save_snippet(&mut self, _name: &str, _sql: &str) -> Result<(), String>;
        /// Change a snippet's SQL through the host (T3); an unknown name is
        /// refused.
        fn update_snippet(&mut self, _name: &str, _sql: &str) -> Result<(), String>;
        /// Delete a snippet through the host (T3); an unknown name is refused.
        fn delete_snippet(&mut self, _name: &str) -> Result<(), String>;
    }

    /// Immutable current snippets, with the same authority and errors as
    /// the existing owned port. Adapters that only implement `snippets`
    /// continue to work; an owner with a shared inventory can reuse it.
    fn snippets_snapshot(&self) -> Result<std::sync::Arc<Vec<Snippet>>, String> {
        self.snippets().map(std::sync::Arc::new)
    }

    fn begin_native_query_retention(
        &mut self,
        _owner: native_query_retention::Owner,
        _request: native_query_retention::Request,
    ) -> Result<(), native_query_retention::Error> {
        Err(native_query_retention::Error::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Legacy;
    impl SqlWorkspacePort for Legacy {
        fn snippets(&self) -> Result<Vec<Snippet>, String> {
            Ok(vec![Snippet {
                name: "literal".into(),
                sql: "SELECT '中文'".into(),
                metadata: Some(crate::SnippetMetadata {
                    id: "id".into(),
                    description: "description".into(),
                }),
            }])
        }
    }
    struct Unavailable;
    impl SqlWorkspacePort for Unavailable {}

    #[test]
    fn snapshot_default_preserves_the_exact_owned_legacy_contract_and_error() {
        let old = Legacy.snippets().unwrap();
        let shared = Legacy.snippets_snapshot().unwrap();
        assert_eq!(shared.as_ref(), &old);
        assert_eq!(
            Unavailable.snippets_snapshot(),
            Err(DESKTOP_NOT_IMPLEMENTED.into())
        );
    }
}
