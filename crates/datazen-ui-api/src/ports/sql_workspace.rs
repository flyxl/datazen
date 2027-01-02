use super::*;

pub trait SqlWorkspacePort {
    fn remote_snippets_login_current(&self) -> Option<bool> {
        None
    }

    desktop_fallback! {
        false;
        fn supports_native_legacy_snippets(&self) -> bool;
        fn supports_global_query_history(&self) -> bool;
        fn supports_history_sql_export(&self) -> bool;
        fn supports_native_sql_close(&self) -> bool;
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
        fn native_sql_close_owner(&self) -> Option<native_sql_close::Owner>;
        fn poll_native_sql_close(&mut self) -> Option<native_sql_close::Delivery>;
        fn workspace_sql_file_target(&self, _database: &str) -> Option<WorkspaceSqlFileTarget>;
        fn native_toolbar_favorites_owner(&self) -> Option<ToolbarFavoritesOwner>;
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
        fn save_favorite(
            &mut self,
            _connection: &str,
            _title: &str,
            _sql: &str,
        ) -> Result<String, String>;
        fn rename_favorite(&mut self, _id: &str, _title: &str) -> Result<(), String>;
        fn delete_favorite(&mut self, _id: &str) -> Result<(), String>;
        fn snippets(&self) -> Result<Vec<Snippet>, String>;
        fn save_snippet(&mut self, _name: &str, _sql: &str) -> Result<(), String>;
        fn update_snippet(&mut self, _name: &str, _sql: &str) -> Result<(), String>;
        fn delete_snippet(&mut self, _name: &str) -> Result<(), String>;
    }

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
