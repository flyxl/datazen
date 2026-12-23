//! New-key jump from the overview, including the first scoped database attach.
use super::{
    foreground, open_draft, route, AppState, DatabaseToolRoute, Draft, Kind, KvWorkbench, LAUNCHER,
};
use rune::{tok::Theme, El, Tx};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PendingOverview {
    connection: String,
    generation: u32,
    db: u32,
    overview_epoch: u64,
    request_id: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct OverviewTarget {
    pub(super) route: DatabaseToolRoute,
    pub(super) db: u32,
    pub(super) overview_epoch: u64,
}

#[derive(Clone, PartialEq, Eq)]
struct AttachTarget {
    connection: String,
    generation: u32,
    db: u32,
    overview_epoch: u64,
}

#[derive(Clone, PartialEq, Eq)]
enum Target {
    Existing(OverviewTarget),
    Attach(AttachTarget),
}

pub(in super::super) fn overview_target(vm: &KvWorkbench) -> Option<OverviewTarget> {
    if !vm.overview_visible
        || !vm.lease_confirmed
        || !vm.writable
        || vm.cluster
        || !vm.pane.started
        || !vm.pane.scoped_scan_accepted
        || !vm.pane.create_typed_keys
        || vm.pane.scan_request.is_some()
        || vm.pane.scan_error.is_some()
        || vm.tools.request.is_some()
    {
        return None;
    }
    let db = vm.pane.db_index.filter(|db| vm.databases.contains(db))?;
    // Overview hides the active-tab bit. Match the retained current pane's
    // exact database/tab, never a default/first-reported or parked other DB.
    let (_, pane_id, _) = vm.database_tabs().find(|(index, _, _)| *index == db)?;
    let (connection, generation) = vm.tab_owner();
    Some(OverviewTarget {
        route: DatabaseToolRoute {
            connection: connection.into(),
            generation,
            pane_id: pane_id.into(),
            view_epoch: vm.tool_view_epoch,
        },
        db,
        overview_epoch: vm.overview_epoch,
    })
}

fn attach_target(vm: &KvWorkbench, db: u32) -> Option<AttachTarget> {
    if !vm.overview_visible
        || !vm.lease_confirmed
        || !vm.writable
        || vm.cluster
        || !vm.pane.started
        || vm.pane.db_index != Some(db)
        || !vm.databases.contains(&db)
        || vm.database_tabs().any(|(index, _, _)| index == db)
        || vm.pane.scan_request.is_some()
        || vm.tools.request.is_some()
        || vm.typed_create.pending_overview.is_some()
    {
        return None;
    }
    let (connection, generation) = vm.tab_owner();
    Some(AttachTarget {
        connection: connection.into(),
        generation,
        db,
        overview_epoch: vm.overview_epoch,
    })
}

pub(in super::super) fn overview_launcher(
    vm: &KvWorkbench,
    theme: Theme,
    dark: bool,
) -> Option<El> {
    let db = vm
        .pane
        .db_index
        .into_iter()
        .chain(vm.databases.iter().copied())
        .find(|db| (!vm.cluster || *db == 0) && vm.databases.contains(db))?;
    let target = overview_target(vm)
        .map(Target::Existing)
        .or_else(|| attach_target(vm, db).map(Target::Attach))?;
    let launch = move |s: &mut AppState, tx: &mut Tx| match &target {
        Target::Existing(expected) => {
            if !s.native_kv.as_ref().is_some_and(|vm| {
                foreground(s, vm) && overview_target(vm).as_ref() == Some(expected)
            }) {
                return;
            }
            // Reuse the exact acknowledged database and its existing tab.
            s.kv_choose_db(expected.db);
            let Some(vm) = super::current(s) else { return };
            let Some((active, db)) = route(vm) else {
                return;
            };
            if db == expected.db
                && active.connection == expected.route.connection
                && active.generation == expected.route.generation
                && active.pane_id == expected.route.pane_id
            {
                open_draft(vm, active, db, LAUNCHER, Kind::String, tx);
            }
        }
        Target::Attach(expected) => {
            if !s.native_kv.as_ref().is_some_and(|vm| {
                foreground(s, vm) && attach_target(vm, expected.db).as_ref() == Some(expected)
            }) {
                return;
            }
            let request = s
                .native_kv
                .as_mut()
                .and_then(|vm| vm.activate_database(expected.db, true));
            let Some(request) = request else { return };
            if let Some(vm) = s.native_kv.as_mut() {
                vm.typed_create.pending_overview = Some(PendingOverview {
                    connection: expected.connection.clone(),
                    generation: expected.generation,
                    db: expected.db,
                    overview_epoch: expected.overview_epoch,
                    request_id: request.request_id,
                });
            }
            s.dispatch_kv(request);
        }
    };
    let key = "native-kv-overview-create-collection";
    Some(crate::ui::dialog::focused_enter(
        super::super::overview_action::button(
            key,
            "New key",
            &crate::icons::ICON_PLUS,
            theme,
            dark,
        )
        .on_press_tx(launch.clone()),
        key.to_owned(),
        launch,
    ))
}

pub(in super::super) fn finish_overview_attach(vm: &mut KvWorkbench, request_id: u64) -> bool {
    if !vm
        .typed_create
        .pending_overview
        .as_ref()
        .is_some_and(|pending| pending.request_id == request_id)
    {
        return false;
    }
    let Some(pending) = vm.typed_create.pending_overview.take() else {
        return false;
    };
    let expected_epoch = pending.overview_epoch.wrapping_add(1);
    if vm.overview_visible
        || vm.overview_epoch != expected_epoch
        || vm.tab_owner() != (pending.connection.as_str(), pending.generation)
        || vm.pane.db_index != Some(pending.db)
        || !vm.pane.scoped_scan_accepted
        || !vm.pane.create_typed_keys
    {
        return false;
    }
    let Some((route, db)) = route(vm) else {
        return false;
    };
    if db != pending.db
        || route.connection != pending.connection
        || route.generation != pending.generation
    {
        return false;
    }
    vm.typed_create.epoch = vm.typed_create.epoch.wrapping_add(1);
    vm.typed_create.notice = None;
    vm.typed_create.draft = Some(Draft {
        kind: Kind::String,
        route,
        db,
        epoch: vm.typed_create.epoch,
        origin: LAUNCHER,
        key: super::TextEdit::new(""),
        primary: super::TextEdit::new(""),
        secondary: super::TextEdit::new(""),
        reviewed: None,
        invalid: false,
    });
    true
}

#[cfg(test)]
mod tests {
    use super::super::super::NativeKvDriver;
    use super::{attach_target, KvWorkbench};

    #[test]
    fn first_new_key_action_requires_a_writable_bootstrap_and_targets_its_exact_db() {
        let mut vm = KvWorkbench::new(NativeKvDriver::Redis, "owner".into(), 3);
        vm.lease_confirmed = true;
        vm.writable = true;
        vm.pane.db_index = Some(2);
        vm.databases = vec![0, 2];
        vm.pane.started = true;
        let target = attach_target(&vm, 2).expect("unattached default DB is eligible");
        assert_eq!(
            (target.connection.as_str(), target.generation, target.db),
            ("owner", 3, 2)
        );
        assert!(attach_target(&vm, 0).is_none());

        vm.writable = false;
        assert!(attach_target(&vm, 2).is_none());
    }
}
