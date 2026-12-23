//! Key-view marks are an exact bounded in-memory snapshot, never a server-wide selection.
use std::collections::BTreeSet;

use super::{control, AppState, DatabaseToolRoute, KvWorkbench};
use datazen_ui_api::native_kv::KvKey;
use rune::{row, text, tok, El, Tx};

const MAX_MARKED: usize = 128;
const MARK: &str = "native-kv-mark-loaded";
const CLEAR: &str = "native-kv-clear-loaded-marks";
const REVIEW: &str = "native-kv-review-loaded-deletion";

#[derive(Clone, PartialEq, Eq)]
struct Scope {
    owner: DatabaseToolRoute,
    db: u32,
    scan: u64,
    mode: u64,
}

fn exact_keys(keys: &[KvKey]) -> Option<Vec<String>> {
    if !(1..=MAX_MARKED).contains(&keys.len()) {
        return None;
    }
    let mut seen = BTreeSet::new();
    for item in keys {
        if item.key.is_empty()
            || item.key.len() > 1024
            || item.key.chars().any(char::is_control)
            || !seen.insert(item.key.as_str())
        {
            return None;
        }
    }
    Some(keys.iter().map(|item| item.key.clone()).collect())
}

fn scope(vm: &KvWorkbench) -> Option<Scope> {
    let mode = vm.string_search.mark_mode_epoch()?;
    let (db, pane_id, _) = vm.database_tabs().find(|(_, _, active)| *active)?;
    if !vm.lease_confirmed
        || !vm.pane.started
        || !vm.pane.scoped_scan_accepted
        || vm.pane.scan_request.is_some()
        || vm.pane.scan_error.is_some()
        || vm.pane.server_folders.is_some()
        || vm.tools.request.is_some()
        || vm.pending_picker.is_some()
        || vm.pane.db_index != Some(db)
        || !vm.databases.contains(&db)
    {
        return None;
    }
    let (connection, generation) = vm.tab_owner();
    Some(Scope {
        owner: DatabaseToolRoute {
            connection: connection.into(),
            generation,
            pane_id: pane_id.into(),
            view_epoch: vm.tool_view_epoch,
        },
        db,
        scan: vm.pane.mark_scan_epoch,
        mode,
    })
}

fn current<'a>(s: &'a mut AppState, expected: &Scope) -> Option<&'a mut KvWorkbench> {
    if s.active != crate::types::Section::Workspace
        || s.connect_loading.is_some()
        || s.desktop_connection.as_deref() != Some(expected.owner.connection.as_str())
        || s.navigator_value_search_session_generation != Some(expected.owner.generation)
    {
        return None;
    }
    let vm = s.native_kv.as_mut()?;
    (scope(vm).as_ref() == Some(expected)).then_some(vm)
}

fn button(
    key: &'static str,
    label: &str,
    theme: tok::Theme,
    dark: bool,
    action: impl Fn(&mut AppState, &mut Tx) + Clone + 'static,
) -> El {
    let kit = crate::ui::kit::kit(dark);
    crate::ui::dialog::focused_enter(
        control(key, label, theme)
            .focus_ring(2.0, 0.0, kit.c.border_focus)
            .on_press_tx(action.clone()),
        key.into(),
        action,
    )
}

// Only paired with the actual Key-mode Refresh control by its renderer.
// No press handler: bootstrap data still cannot become marks.
pub(super) fn refresh_hint(vm: &KvWorkbench, dark: bool) -> Option<El> {
    if vm.writable
        || !vm.lease_confirmed
        || !vm.pane.started
        || vm.pane.scoped_scan_accepted
        || vm.pane.scan_error.is_some()
        || vm.pending_picker.is_some()
        || !vm.tools.marked().is_empty()
        || vm.string_search.mark_mode_epoch().is_none()
        || !vm.can_refresh_keys()
        || !vm
            .database_tabs()
            .any(|(db, _, active)| active && vm.databases.contains(&db))
    {
        return None;
    }
    exact_keys(&vm.pane.keys)?;
    let kit = crate::ui::kit::kit(dark);
    Some(
        text("Refresh keys to mark loaded keys")
            .key("native-kv-mark-loaded-refresh-hint")
            .w_full()
            .min_w(0.0)
            .color(kit.c.text_muted)
            .wrap(),
    )
}

pub(super) fn view(vm: &KvWorkbench, theme: tok::Theme, dark: bool) -> Option<El> {
    let owner = scope(vm)?;
    let root = row()
        .key("native-kv-loaded-marks")
        .w_full()
        .min_w(0.0)
        .gap(5.0)
        .center_y()
        .flex_wrap();
    let kit = crate::ui::kit::kit(dark);
    if !vm.tools.marked().is_empty() {
        let clear_snapshot = vm.tools.marked().clone();
        let clear_owner = owner.clone();
        let review_keys: Vec<_> = clear_snapshot.iter().cloned().collect();
        let mut root = root
            .child(
                text(format!("{} marked", clear_snapshot.len()))
                    .key("native-kv-loaded-mark-count")
                    .color(kit.c.text_base),
            )
            .child(button(CLEAR, "Clear marks", theme, dark, move |s, tx| {
                if let Some(vm) =
                    current(s, &clear_owner).filter(|vm| vm.tools.marked() == &clear_snapshot)
                {
                    vm.tools.clear_marked();
                    let target = if exact_keys(&vm.pane.keys).is_some() {
                        MARK
                    } else {
                        "native-kv-pattern"
                    };
                    tx.focus(target, tx.by_keys());
                }
            }));
        if vm.writable && (2..=MAX_MARKED).contains(&review_keys.len()) {
            root = root.child(button(
                REVIEW,
                &format!("Review deletion ({})", review_keys.len()),
                theme,
                dark,
                move |s, tx| {
                    if !current(s, &owner).is_some_and(|vm| {
                        vm.writable && vm.tools.marked().iter().eq(review_keys.iter())
                    }) {
                        return;
                    }
                    super::tools::open_loaded_delete_review(
                        s,
                        tx,
                        REVIEW,
                        &owner.owner,
                        owner.db,
                        owner.scan,
                        owner.mode,
                        &review_keys,
                    );
                },
            ));
        }
        return Some(root);
    }
    if vm.pane.keys.len() > MAX_MARKED {
        return Some(
            root.child(
                text("Mark loaded keys: limit 128.")
                    .key("native-kv-mark-loaded-limit")
                    .color(kit.c.text_muted)
                    .wrap(),
            ),
        );
    }
    let snapshot = exact_keys(&vm.pane.keys)?;
    Some(root.child(button(
        MARK,
        "Mark loaded keys",
        theme,
        dark,
        move |s, tx| {
            let Some(vm) = current(s, &owner).filter(|vm| vm.tools.marked().is_empty()) else {
                return;
            };
            if exact_keys(&vm.pane.keys).as_deref() == Some(snapshot.as_slice()) {
                vm.tools.mark_loaded(snapshot.clone());
                tx.focus(CLEAR, tx.by_keys());
            }
        },
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(value: impl Into<String>) -> KvKey {
        KvKey {
            key: value.into(),
            key_type: "string".into(),
            ttl: -1,
        }
    }

    #[test]
    fn bounded_exact_names_never_truncate_or_rewrite() {
        assert!(exact_keys(&[]).is_none());
        assert_eq!(
            exact_keys(&[key(" 汉 key "), key("B")]).unwrap(),
            vec![" 汉 key ", "B"]
        );
        assert!(exact_keys(&[key("same"), key("same")]).is_none());
        assert!(exact_keys(&[key("control\nname")]).is_none());
        let full: Vec<_> = (0..128).map(|n| key(format!("qa-{n}"))).collect();
        assert_eq!(exact_keys(&full).unwrap().len(), 128);
        let mut overflow = full;
        overflow.push(key("tail"));
        assert!(exact_keys(&overflow).is_none());
    }

    #[test]
    fn readonly_hint_explains_bootstrap_without_granting_mark_scope() {
        let mut vm = KvWorkbench::new(super::super::NativeKvDriver::Redis, "fixture".into(), 2);
        vm.lease_confirmed = true;
        vm.overview_visible = false;
        vm.databases = vec![0];
        vm.pane.db_index = Some(0);
        vm.pane.started = true;
        vm.pane.keys.push(key("loaded"));
        vm.database_tabs.push(super::super::DatabaseTab {
            database: 0,
            id: "db0".into(),
            incarnation: 1,
        });
        assert!(refresh_hint(&vm, false).is_some());
        assert!(scope(&vm).is_none());
        vm.pane.scoped_scan_accepted = true;
        assert!(refresh_hint(&vm, false).is_none());
        assert!(scope(&vm).is_some());
    }

    #[test]
    fn snapshot_scope_rejects_bootstrap_and_changes_on_rescan() {
        let mut vm = KvWorkbench::new(super::super::NativeKvDriver::Redis, "fixture".into(), 2);
        vm.lease_confirmed = true;
        vm.overview_visible = false;
        vm.databases = vec![0];
        vm.pane.db_index = Some(0);
        vm.pane.started = true;
        vm.pane.keys.push(key("loaded"));
        vm.database_tabs.push(super::super::DatabaseTab {
            database: 0,
            id: "db0".into(),
            incarnation: 1,
        });
        assert!(scope(&vm).is_none());
        vm.pane.scoped_scan_accepted = true;
        let old = scope(&vm).unwrap();
        let r = vm.scan_at(0);
        assert!(scope(&vm).is_none());
        vm.pane.scan_request = None;
        assert_eq!(r.db_index, Some(0));
        assert!(scope(&vm).as_ref() != Some(&old));
    }
}
