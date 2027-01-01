//! Exercise real mounted workflow callbacks with a restricted hosted port.
//! A seeded fixture inside the hosted AppState is a decoy, not an authority.

use std::{cell::RefCell, rc::Rc};

use datazen_ui::{i18n::translate_for_view, AppState};
use datazen_ui_api::{
    ports::{ConnectionPort, TablePort, WorkflowPort},
    AdapterJob, ConnectionProfile, DesktopAdapter, Workflow, WorkflowStepResult, WorkspaceApi,
    DESKTOP_NOT_IMPLEMENTED,
};
use rune::{Env, Runtime};

const NAME: &str = "legacy-host-row";
const DECOY_STEP: &str = "anonymous-memory-decoy";
const PRIVATE_MARKER: &str = "workflow-private-diagnostic-fixture";
const ACTUAL_STEP: &str = "host-accepted-step";

#[derive(Default)]
enum Inventory {
    #[default]
    Unsupported,
    Host,
    Refused,
}

#[derive(Default)]
enum Execution {
    #[default]
    Unsupported,
    Host,
    Refused,
}

#[derive(Default)]
struct Fixture {
    inventory: Inventory,
    run: Execution,
    offered: Vec<String>,
    calls: Vec<String>,
}

struct EarlierWorkflow(Rc<RefCell<Fixture>>);

datazen_ui_api::default_desktop_ports!(EarlierWorkflow, except WorkflowPort);

impl ConnectionPort for EarlierWorkflow {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(vec![])
    }
}
impl TablePort for EarlierWorkflow {}
impl DesktopAdapter for EarlierWorkflow {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        if let AdapterJob::RunWorkflow { name, .. } = job {
            self.0.borrow_mut().offered.push(name);
        }
        false
    }
}
impl WorkflowPort for EarlierWorkflow {
    fn workflows(&self) -> Result<Vec<Workflow>, String> {
        match self.0.borrow().inventory {
            Inventory::Unsupported => Err(DESKTOP_NOT_IMPLEMENTED.into()),
            Inventory::Refused => Err(PRIVATE_MARKER.into()),
            Inventory::Host => Ok(vec![Workflow {
                name: NAME.into(),
                steps: vec![ACTUAL_STEP.into()],
            }]),
        }
    }

    fn run_workflow(&mut self, name: &str) -> Result<Vec<WorkflowStepResult>, String> {
        let mut fixture = self.0.borrow_mut();
        fixture.calls.push(name.into());
        match fixture.run {
            Execution::Unsupported => Err(DESKTOP_NOT_IMPLEMENTED.into()),
            Execution::Refused => Err(PRIVATE_MARKER.into()),
            Execution::Host => Ok(vec![WorkflowStepResult {
                step: ACTUAL_STEP.into(),
                ok: true,
                summary: "earlier-host-result-only".into(),
            }]),
        }
    }
}

fn hosted(fixture: Fixture) -> (Runtime<AppState>, Rc<RefCell<Fixture>>) {
    let fixture = Rc::new(RefCell::new(fixture));
    let state =
        datazen_ui::start_shared_app_state(Some(Box::new(EarlierWorkflow(fixture.clone()))));
    (mount_with_decoy(state), fixture)
}

fn mount_with_decoy(mut state: AppState) -> Runtime<AppState> {
    state
        .workspace
        .save_workflow(NAME, &[DECOY_STEP.to_owned()])
        .unwrap();
    let mut rt = Runtime::new(
        state,
        datazen_ui::view,
        (1220.0, 800.0),
        Env {
            system_dark: false,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    click(&mut rt, "rail-workflows");
    rt
}

fn click(rt: &mut Runtime<AppState>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.settle_all();
    rt.frame(0.0);
}

fn assert_message(rt: &Runtime<AppState>, key: &str, message: &str) {
    let elements = rt.elements();
    let expected = translate_for_view(None, rt.state.builtin_language(), message);
    let row = elements
        .iter()
        .find(|row| row.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"));
    assert_eq!(row.text.as_deref(), Some(expected));
    assert!(elements.iter().all(|row| {
        [row.text.as_deref(), row.label.as_deref()]
            .into_iter()
            .flatten()
            .all(|text| !text.contains(PRIVATE_MARKER))
    }));
}

#[test]
fn hosted_unsupported_or_failed_registry_does_not_reload_memory_as_authority() {
    let (mut rt, fixture) = hosted(Fixture::default());
    assert_eq!(rt.state.workspace.workflows()[0].name, NAME, "decoy exists");
    assert!(rt.find(&format!("workflow-{NAME}")).is_none());
    assert_message(
        &rt,
        "workflow-store-error-text",
        "workflows.backendUnavailable",
    );
    fixture.borrow_mut().inventory = Inventory::Refused;
    click(&mut rt, "workflow-reload");
    assert!(rt.find(&format!("workflow-{NAME}")).is_none());
    assert_message(
        &rt,
        "workflow-store-error-text",
        "workflows.registryLoadFailed",
    );
}

#[test]
fn declined_or_failed_hosted_runs_do_not_publish_a_memory_result() {
    let (mut rt, fixture) = hosted(Fixture {
        inventory: Inventory::Host,
        ..Fixture::default()
    });
    click(&mut rt, &format!("workflow-{NAME}"));
    click(&mut rt, "workflow-execute-button");
    assert_eq!(fixture.borrow().offered, [NAME]);
    assert_eq!(fixture.borrow().calls, [NAME]);
    assert!(!rt.state.workflow_run_is_pending());
    assert!(rt.state.latest_workflow_report().is_none());
    assert!(rt.state.latest_workflow_summaries().is_empty());
    assert!(rt.find("workflow-add-to-dashboard").is_none());
    assert_message(
        &rt,
        "workflow-operation-error-text",
        "workflows.backendUnavailable",
    );

    fixture.borrow_mut().run = Execution::Refused;
    click(&mut rt, "workflow-execute-button");
    assert_eq!(fixture.borrow().offered, [NAME, NAME]);
    assert_eq!(fixture.borrow().calls, [NAME, NAME]);
    assert!(rt.state.latest_workflow_report().is_none());
    assert_message(
        &rt,
        "workflow-operation-error-text",
        "workflows.legacyRunFailed",
    );
}

#[test]
fn a_real_earlier_adapter_keeps_its_success_without_using_the_demo_registry() {
    let (mut rt, fixture) = hosted(Fixture {
        inventory: Inventory::Host,
        run: Execution::Host,
        ..Fixture::default()
    });
    click(&mut rt, &format!("workflow-{NAME}"));
    click(&mut rt, "workflow-execute-button");
    assert_eq!(fixture.borrow().offered, [NAME]);
    assert_eq!(fixture.borrow().calls, [NAME]);
    assert_eq!(rt.state.latest_workflow_summaries()[0].step, ACTUAL_STEP);
    assert_eq!(
        rt.state.latest_workflow_summaries()[0].summary,
        "earlier-host-result-only"
    );
    assert!(rt.state.latest_workflow_report().unwrap().success);
    assert!(rt.find("workflow-add-to-dashboard").is_some());
    assert!(rt.find("workflow-operation-error-text").is_none());
}

#[test]
fn refusing_the_actual_registry_does_not_replace_a_different_open_editor_draft() {
    let (mut rt, fixture) = hosted(Fixture {
        inventory: Inventory::Host,
        ..Fixture::default()
    });
    click(&mut rt, "workflow-create");
    let owner = rt.state.workflow_active_panel.clone().unwrap();
    rt.state.workflow_draft_mut().id = rune::TextEdit::new("unsaved-draft");
    fixture.borrow_mut().inventory = Inventory::Refused;
    click(&mut rt, &format!("workflow-{NAME}-edit"));
    assert_eq!(
        rt.state.workflow_active_panel.as_deref(),
        Some(owner.as_str())
    );
    assert_eq!(rt.state.workflow_draft().id.text, "unsaved-draft");
    assert!(rt.find("workflow-edit-panel").is_some());
    assert_message(
        &rt,
        "workflow-operation-error-text",
        "workflows.registryLoadFailed",
    );
}

#[test]
fn explicit_demo_still_lists_and_runs_its_own_workflow_fixture() {
    let mut rt = mount_with_decoy(datazen_ui::start_shared_app_state(None));
    click(&mut rt, &format!("workflow-{NAME}"));
    click(&mut rt, "workflow-execute-button");
    assert_eq!(rt.state.latest_workflow_summaries()[0].step, DECOY_STEP);
    assert!(rt.state.latest_workflow_report().unwrap().success);
    assert!(rt.find("workflow-operation-error-text").is_none());
}
