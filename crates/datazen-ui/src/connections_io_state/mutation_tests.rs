use super::*;
use datazen_ui_api::{
    AdapterDelivery, ColumnFilter, ColumnSort, ConnectionDraft, ConnectionProfile, DesktopAdapter,
    TablePage,
};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
struct Calls {
    save: Vec<u64>,
    probe: Vec<u64>,
    load: Vec<u64>,
    rename: Vec<u64>,
    refresh: usize,
    explicit_refresh: usize,
    sync: Option<Result<Vec<ConnectionProfile>, String>>,
    sync_reads: usize,
    catalog_scopes: Vec<Option<u64>>,
    catalog_status: Option<ConnectionDriverCatalogStatus>,
}

#[derive(Clone, Default)]
struct PendingPort(Rc<RefCell<Calls>>);

datazen_ui_api::default_desktop_ports!(PendingPort);

impl datazen_ui_api::ports::ConnectionPort for PendingPort {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        let mut calls = self.0.borrow_mut();
        calls.sync_reads += 1;
        calls
            .sync
            .take()
            .expect("Async list must not be replaced with a synchronous fallback")
    }

    fn begin_connection_list(&mut self) -> bool {
        let mut calls = self.0.borrow_mut();
        if calls.sync.is_some() {
            return false;
        }
        calls.refresh += 1;
        true
    }

    fn refresh_connection_list(&mut self) -> bool {
        self.0.borrow_mut().explicit_refresh += 1;
        self.begin_connection_list()
    }

    fn set_connection_driver_catalog_scope(&mut self, epoch: Option<u64>) {
        self.0.borrow_mut().catalog_scopes.push(epoch);
    }

    fn connection_driver_catalog_status(&self) -> ConnectionDriverCatalogStatus {
        self.0
            .borrow()
            .catalog_status
            .unwrap_or(ConnectionDriverCatalogStatus::Ready)
    }

    fn available_engines(&self) -> Vec<String> {
        vec!["postgresql".into()]
    }

    fn default_connection_port(&self, engine: &str) -> Option<u16> {
        (engine == "postgresql").then_some(5432)
    }

    fn supports_connection_rename(&self) -> bool {
        true
    }

    fn begin_connection_probe(
        &mut self,
        request_id: u64,
        draft: &ConnectionDraft,
    ) -> Result<(), datazen_ui_api::ConnectionProbeError> {
        assert_eq!(draft.network_endpoint(), Ok(("fixture", Some(5432))));
        self.0.borrow_mut().probe.push(request_id);
        Ok(())
    }

    fn start_connection_save(
        &mut self,
        request_id: u64,
        draft: &ConnectionDraft,
    ) -> ConnectionMutationStart<()> {
        assert_eq!(draft.network_endpoint(), Ok(("fixture", Some(5432))));
        assert_eq!(draft.address, "fixture:5432");
        self.0.borrow_mut().save.push(request_id);
        ConnectionMutationStart::Pending
    }

    fn start_connection_rename(
        &mut self,
        request_id: u64,
        _: &str,
    ) -> ConnectionMutationStart<(String, String)> {
        self.0.borrow_mut().load.push(request_id);
        ConnectionMutationStart::Pending
    }

    fn submit_connection_rename(
        &mut self,
        request_id: u64,
        _: &str,
        _: &str,
        _: &str,
    ) -> ConnectionMutationStart<()> {
        self.0.borrow_mut().rename.push(request_id);
        ConnectionMutationStart::Pending
    }
}

impl datazen_ui_api::ports::TablePort for PendingPort {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("Profile mutations must not query database data")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("Profile mutations must not mutate database data")
    }
}

impl DesktopAdapter for PendingPort {}

fn state() -> (AppState, PendingPort) {
    let mut state = AppState::without_demo_data();
    let port = PendingPort::default();
    state.desktop = Box::new(port.clone());
    state.connection.desktop_connections = Some(vec![ConnectionProfile {
        id: "profile".into(),
        name: "Before".into(),
        engine: "postgresql".into(),
        host: Some("fixture".into()),
    }]);
    (state, port)
}

fn fill_form(state: &mut AppState, name: &str) {
    state.open_connection_dialog();
    state.select_connection_form_engine("postgresql");
    state.connection.connection_name = TextEdit::new(name);
    state.connection.connection_address = TextEdit::new("fixture");
    state.connection.connection_port = TextEdit::new("5432");
    state.connection.connection_password = TextEdit::new("synthetic-secret");
}

#[test]
fn inventory_mount_coalesces_but_explicit_refresh_requests_latest() {
    let (mut state, port) = state();
    state.ensure_desktop_connections();
    assert_eq!(port.0.borrow().refresh, 1);
    assert_eq!(port.0.borrow().explicit_refresh, 0);
    state.sync_desktop_connections();
    assert_eq!(port.0.borrow().refresh, 2);
    assert_eq!(port.0.borrow().explicit_refresh, 1);
    state.complete_connection_save_unconfirmed(999);
    assert_eq!(port.0.borrow().refresh, 3);
    assert_eq!(port.0.borrow().explicit_refresh, 2);
}

#[test]
fn workflow_form_reuses_real_async_inventory_and_keeps_last_success_on_failure() {
    use crate::types::Section;
    let (mut state, port) = state();
    state.select(Section::Workflows);
    assert_eq!(port.0.borrow().refresh, 1);
    assert_eq!(state.workflow.workflow_form_connections[0].name, "Before");

    let profile = |name: &str| ConnectionProfile {
        id: "profile".into(),
        name: name.into(),
        engine: "postgresql".into(),
        host: Some("fixture".into()),
    };
    state.deliver_host_job(AdapterDelivery::ConnectionsListed(Ok(vec![profile(
        "Updated",
    )])));
    assert_eq!(
        state.connection.desktop_connections.as_ref().unwrap()[0].name,
        "Updated"
    );
    assert_eq!(state.workflow.workflow_form_connections[0].name, "Updated");
    assert_eq!(state.workflow.workflow_form_connections[0].id, "profile");
    state.deliver_host_job(AdapterDelivery::ConnectionsListed(
        Err("Unavailable".into()),
    ));
    assert_eq!(
        state.connection.desktop_connections.as_ref().unwrap()[0].name,
        "Updated"
    );
    assert_eq!(state.workflow.workflow_form_connections[0].name, "Updated");

    state.active = Section::Connections;
    state.deliver_host_job(AdapterDelivery::ConnectionsListed(Ok(vec![profile(
        "Later",
    )])));
    assert_eq!(state.connection.desktop_connections.as_ref().unwrap()[0].name, "Later");
    assert_eq!(state.workflow.workflow_form_connections[0].name, "Updated");
    state.select(Section::Workflows);
    assert_eq!(port.0.borrow().refresh, 2);
    assert_eq!(state.workflow.workflow_form_connections[0].name, "Later");

    state.deliver_host_job(AdapterDelivery::ConnectionsListed(Ok(Vec::new())));
    assert!(state.connection.desktop_connections.as_ref().unwrap().is_empty());
    assert!(state.workflow.workflow_form_connections.is_empty());
    assert!(state.workspace.connections().is_empty());
}

#[test]
fn workflow_sync_port_uses_fresh_native_options_and_only_explicit_demo_can_fallback() {
    let (mut state, port) = state();
    let live = ConnectionProfile {
        id: "native".into(),
        name: "Live".into(),
        engine: "adapter-defined".into(),
        host: None,
    };
    port.0.borrow_mut().sync = Some(Ok(vec![live]));
    state.reload_workflow_connections();
    assert_eq!(state.workflow.workflow_form_connections[0].name, "Live");
    assert_eq!(
        state.workflow.workflow_form_connections[0].database_type,
        "adapter-defined"
    );
    port.0.borrow_mut().sync = Some(Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into()));
    state.reload_workflow_connections();
    assert_eq!(state.workflow.workflow_form_connections[0].name, "Live");
    assert_eq!(port.0.borrow().refresh, 0);
    assert_eq!(port.0.borrow().sync_reads, 2);

    let mut demo = AppState::default();
    let expected: Vec<_> = demo
        .workspace
        .connections()
        .iter()
        .map(|p| p.id.clone())
        .collect();
    assert!(!expected.is_empty());
    demo.desktop = Box::new(port.clone());
    port.0.borrow_mut().sync = Some(Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into()));
    demo.reload_workflow_connections();
    assert_eq!(
        demo.workflow.workflow_form_connections
            .iter()
            .map(|p| p.id.clone())
            .collect::<Vec<_>>(),
        expected
    );
}

#[test]
fn async_create_finishes_only_on_matching_real_receipt_and_blocks_duplicate_save() {
    let (mut state, port) = state();
    fill_form(&mut state, "New");
    state.save_connection_form();
    let request_id = port.0.borrow().save[0];
    state.save_connection_form();
    assert_eq!(&port.0.borrow().save[..], &[request_id]);
    assert!(state.connection.connection_dialog_open);
    assert!(state.workspace.connections().is_empty());
    state.deliver_host_job(AdapterDelivery::ConnectionSaved {
        request_id,
        result: Err("Denied".into()),
    });
    assert_eq!(state.connection.connection_error.as_deref(), Some("Denied"));
    assert_eq!(state.connection.connection_password.text, "synthetic-secret");
    assert!(state.connection.connection_dialog_open);
    state.save_connection_form();
    let retry = port.0.borrow().save[1];
    assert_ne!(request_id, retry);
    state.deliver_host_job(AdapterDelivery::ConnectionSaved {
        request_id,
        result: Err("Delayed".into()),
    });
    assert_eq!(state.connection.connection_save, ConnectionSaveState::Pending(retry));
    state.deliver_host_job(AdapterDelivery::ConnectionSaved {
        request_id: retry,
        result: Ok(()),
    });
    assert!(!state.connection.connection_dialog_open);
    assert!(state.connection.connection_password.text.is_empty());
    assert!(state.connection.connection_port.text.is_empty());
    assert!(state.workspace.connections().is_empty());
    assert_eq!(port.0.borrow().refresh, 1);
}

#[test]
fn late_create_does_not_clear_reopened_draft_or_create_demo_profile() {
    let (mut state, port) = state();
    fill_form(&mut state, "Old");
    state.save_connection_form();
    let old = port.0.borrow().save[0];
    state.close_connection_dialog();
    fill_form(&mut state, "Current");
    state.save_connection_form();
    let current = port.0.borrow().save[1];
    state.deliver_host_job(AdapterDelivery::ConnectionSaved {
        request_id: old,
        result: Ok(()),
    });
    assert!(state.connection.connection_dialog_open);
    assert_eq!(state.connection.connection_name.text, "Current");
    assert_eq!(state.connection.connection_save, ConnectionSaveState::Pending(current));
    assert_eq!(port.0.borrow().refresh, 1);
    assert!(state.workspace.connections().is_empty());
}

#[test]
fn async_rename_load_and_save_are_bound_to_the_original_modal() {
    let (mut state, port) = state();
    state.start_connection_rename("profile");
    let old = port.0.borrow().load[0];
    state.cancel_connection_rename();
    state.start_connection_rename("profile");
    let current = port.0.borrow().load[1];
    let load = |request_id, name: &str| AdapterDelivery::ConnectionRenameLoaded {
        request_id,
        id: "profile".into(),
        result: Ok((name.into(), "7".into())),
    };
    state.deliver_host_job(load(old, "Old"));
    assert!(!state.connection.connection_rename.as_ref().unwrap().can_save());
    state.deliver_host_job(load(current, "Before"));
    let draft = state.connection.connection_rename.as_mut().unwrap();
    assert!(draft.can_save());
    draft.name = TextEdit::new("After");
    state.save_connection_rename();
    state.save_connection_rename();
    let rename = port.0.borrow().rename[0];
    assert_ne!(rename, current);
    assert_eq!(port.0.borrow().rename.len(), 1);
    state.cancel_connection_rename();
    state.start_connection_rename("profile");
    let latest = port.0.borrow().load[2];
    state.deliver_host_job(AdapterDelivery::ConnectionRenamed {
        request_id: rename,
        id: "profile".into(),
        name: "After".into(),
        result: Ok(()),
    });
    assert_eq!(state.connection.connection_rename.as_ref().unwrap().request_id, latest);
    assert_eq!(
        state.connection.desktop_connections.as_ref().unwrap()[0].name,
        "Before"
    );
    assert_eq!(port.0.borrow().refresh, 1);
    state.deliver_host_job(load(latest, "After"));
    state.save_connection_rename();
    let final_rename = port.0.borrow().rename[1];
    state.deliver_host_job(AdapterDelivery::ConnectionRenamed {
        request_id: final_rename,
        id: "profile".into(),
        name: "After".into(),
        result: Ok(()),
    });
    assert!(state.connection.connection_rename.is_none());
    assert_eq!(state.connection.desktop_connections.as_ref().unwrap()[0].name, "After");
}

#[test]
fn late_driver_catalog_respects_a_user_entered_port_and_uses_separate_default_fields() {
    let (mut state, _) = state();
    state.open_connection_dialog();
    state.connection.connection_engine = TextEdit::new("");
    state.connection.connection_address = TextEdit::new("");
    state.connection.connection_port = TextEdit::new("6543");
    state.deliver_host_job(AdapterDelivery::ConnectionDriverCatalogUpdated {
        epoch: state.connection.connection_dialog_epoch,
    });
    assert_eq!(state.connection.connection_port.text, "6543");
    assert!(state.connection.connection_engine.text.is_empty());
    state.connection.connection_port = TextEdit::new("");
    state.deliver_host_job(AdapterDelivery::ConnectionDriverCatalogUpdated {
        epoch: state.connection.connection_dialog_epoch,
    });
    assert_eq!(state.connection.connection_engine.text, DEFAULT_ENGINE);
    assert_eq!(state.connection.connection_address.text, LOOPBACK);
    assert_eq!(state.connection.connection_port.text, "5432");
}

#[test]
fn modal_capability_scope_does_not_follow_inventory_and_late_epochs_do_not_apply() {
    let (mut state, port) = state();
    let calls = &port.0;
    state.refresh_connections_after_mutation();
    assert!(calls.borrow().catalog_scopes.is_empty());

    state.open_connection_dialog();
    let old = state.connection.connection_dialog_epoch;
    state.close_connection_dialog();
    state.open_connection_dialog();
    let current = state.connection.connection_dialog_epoch;
    assert_eq!(
        calls.borrow().catalog_scopes,
        [Some(old), None, Some(current)]
    );
    state.connection.connection_engine = TextEdit::new("");
    state.connection.connection_address = TextEdit::new("");
    state.connection.connection_port = TextEdit::new("");
    state.deliver_host_job(AdapterDelivery::ConnectionDriverCatalogUpdated { epoch: old });
    assert!(state.connection.connection_engine.text.is_empty());
    state.deliver_host_job(AdapterDelivery::ConnectionDriverCatalogUpdated { epoch: current });
    assert_eq!(state.connection.connection_engine.text, DEFAULT_ENGINE);
}

#[test]
fn unavailable_catalog_blocks_save_and_probe_and_only_explicit_retry_requests_scope() {
    let (mut state, port) = state();
    let calls = &port.0;
    fill_form(&mut state, "Pending");
    let epoch = state.connection.connection_dialog_epoch;
    calls.borrow_mut().catalog_status = Some(ConnectionDriverCatalogStatus::Loading);
    assert!(!state.connection_form_can_submit());
    state.save_connection_form();
    state.test_connection_form();
    state.retry_connection_driver_catalog();
    assert!(calls.borrow().save.is_empty());
    assert_eq!(state.connection.connection_probe, ProbeState::Idle);
    assert_eq!(calls.borrow().catalog_scopes, [Some(epoch)]);

    calls.borrow_mut().catalog_status = Some(ConnectionDriverCatalogStatus::Failed);
    state.save_connection_form();
    state.retry_connection_driver_catalog();
    assert!(calls.borrow().save.is_empty());
    assert_eq!(calls.borrow().catalog_scopes, [Some(epoch), Some(epoch)]);
}

#[test]
fn unknown_create_response_refreshes_but_never_submits_again_from_that_dialog() {
    let (mut state, port) = state();
    fill_form(&mut state, "Maybe saved");
    state.save_connection_form();
    let request_id = port.0.borrow().save[0];
    state.deliver_host_job(AdapterDelivery::ConnectionSaveUnconfirmed { request_id });
    assert_eq!(state.connection.connection_save, ConnectionSaveState::Unconfirmed);
    assert!(state.connection.connection_error.is_some());
    assert!(state.connection.connection_password.text.is_empty());
    assert!(state.connection.connection_dialog_open);
    assert_eq!(port.0.borrow().refresh, 1);
    state.save_connection_form();
    state.save_connection_form();
    assert_eq!(&port.0.borrow().save[..], &[request_id]);
    assert!(state.workspace.connections().is_empty());

    state.close_connection_dialog();
    fill_form(&mut state, "Different draft");
    state.save_connection_form();
    let next = port.0.borrow().save[1];
    state.deliver_host_job(AdapterDelivery::ConnectionSaveUnconfirmed { request_id });
    assert_eq!(state.connection.connection_save, ConnectionSaveState::Pending(next));
    assert_eq!(state.connection.connection_name.text, "Different draft");
    assert_eq!(port.0.borrow().refresh, 2);
}

#[test]
fn shared_unsaved_probe_ignores_old_draft_and_closed_dialog_deliveries() {
    use datazen_ui_api::ConnectionProbeError;
    let (mut state, port) = state();
    fill_form(&mut state, "");
    state.test_connection_form();
    let old = port.0.borrow().probe[0];
    assert_eq!(state.connection.connection_probe, ProbeState::Pending);
    state.test_connection_form();
    assert_eq!(port.0.borrow().probe.len(), 1);

    state.invalidate_connection_probe();
    state.test_connection_form();
    let current = port.0.borrow().probe[1];
    assert_ne!(old, current);
    state.deliver_host_job(AdapterDelivery::ConnectionProbed {
        request_id: old,
        result: Ok(()),
    });
    assert_eq!(state.connection.connection_probe, ProbeState::Pending);
    state.deliver_host_job(AdapterDelivery::ConnectionProbed {
        request_id: current,
        result: Err(ConnectionProbeError::AuthenticationFailed),
    });
    assert_eq!(
        state.connection.connection_probe,
        ProbeState::Finished(Err(ConnectionProbeError::AuthenticationFailed))
    );

    state.test_connection_form();
    let closing = port.0.borrow().probe[2];
    state.close_connection_dialog();
    fill_form(&mut state, "New draft");
    state.deliver_host_job(AdapterDelivery::ConnectionProbed {
        request_id: closing,
        result: Ok(()),
    });
    assert_eq!(state.connection.connection_probe, ProbeState::Idle);
    assert!(port.0.borrow().save.is_empty());
    assert!(state.workspace.connections().is_empty());
}
