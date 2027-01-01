//! Source guard only: the obsolete unowned dialog shell must not return.
//! Mounted behavior is covered in the actual dialog suites and in
//! e2e/rune, not inferred from these source strings.

#[test]
fn real_connection_dialog_owners_remain_in_the_root_and_workspace() {
    let root = include_str!("../src/views/modals.rs");
    for mount in [
        "native_create_user::mount(",
        "native_admin_create::mount(",
        "native_batch_export::single::mount(",
        "native_batch_export::mount(",
        "native_export::mount(",
        "native_table_import::mount(",
    ] {
        assert!(root.contains(mount), "missing root owner {mount}");
    }
    let connection = include_str!("../src/views/connection_page.rs");
    assert!(connection.contains("native_workspace_sql_file::mount("));
    let workspace = include_str!("../src/views/workspace.rs");
    assert!(workspace.contains("native_query_export::dialog("));
}

#[test]
fn content_view_never_reintroduces_unowned_dialog_flags_or_callbacks() {
    let content = include_str!("../src/views/content_view.rs");
    let modules = include_str!("../src/views/mod.rs");
    for source in [content, modules] {
        assert!(!source.contains("content_view_dialogs"));
        assert!(!source.contains("dialogs_vm"));
        assert!(!source.contains("content-view-dialogs"));
    }
}
