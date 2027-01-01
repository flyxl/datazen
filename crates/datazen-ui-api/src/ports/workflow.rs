use super::*;

pub trait WorkflowPort {
    /// Asynchronous, authenticated inventory. True promises one matching
    /// delivery, including failure. Native synchronous adapters decline.
    fn begin_workflow_inventory(&mut self, _generation: u64) -> bool {
        false
    }

    /// This adapter exposes only read-only Workflow operations, never fake
    /// definition/history mutations or execution.
    fn workflow_read_only(&self) -> bool {
        false
    }

    fn supports_workflow_history_read(&self) -> bool {
        !self.workflow_read_only()
    }

    fn begin_workflow_history(&mut self, _generation: u64) -> bool {
        false
    }

    fn begin_workflow_report(
        &mut self,
        _generation: u64,
        _history_id: &str,
        _workflow_id: &str,
    ) -> bool {
        false
    }

    /// Read the static workflow-capable command catalog for a driver type.
    /// Native workflow forms use this to fill the shared React-equivalent
    /// command picker without opening a database session.
    fn workflow_driver_command_definitions(
        &self,
        _driver_type: &str,
    ) -> Result<Vec<DriverCommandDefinition>, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.to_string())
    }

    desktop_fallback! {
        false;
        /// Whether the host can save a picker-approved retained Workflow snapshot.
        fn supports_workflow_csv(&self) -> bool;
        /// Destructive history operations are only offered on live adapters.
        fn supports_native_workflow_history_clear(&self) -> bool;
        /// Capability for a finite, confirmed cutoff on local workflow run history.
        fn supports_native_workflow_retention(&self) -> bool;
    }

    desktop_fallback! {
        None;
        /// Workflow Query's configured local Format chord. This does not consult an open Query.
        fn workflow_format_shortcut(&self) -> Option<String>;
        fn poll_workflow_format(
            &mut self,
            _expected: native_sql_format::WorkflowFormatGeneration,
        ) -> Option<native_sql_format::WorkflowFormatDelivery>;
    }

    fn begin_workflow_format(
        &mut self,
        _request: native_sql_format::WorkflowFormatRequest,
    ) -> Result<(), native_sql_format::NativeSqlFormatError> {
        Err(native_sql_format::NativeSqlFormatError::Unavailable)
    }

    fn cancel_workflow_format(&mut self, _expected: native_sql_format::WorkflowFormatGeneration) {}

    desktop_fallback! {
        Err(native_workflow_edit::Error::Unsupported);
        /// The host's saved workflows through the registry use case (N13),
        /// sorted by name. The default answers the fixed error; the UI falls
        /// back to the memory port.
        /// User-visible workflow definitions projected for the native run picker.
        fn open_native_workflow_edit(
            &self,
            _id: &str,
        ) -> Result<native_workflow_edit::Document, native_workflow_edit::Error>;
        fn preview_native_workflow_edit(
            &self,
            _id: &str,
            _revision: &str,
            _input: native_workflow_edit::Input,
        ) -> Result<native_workflow_edit::Document, native_workflow_edit::Error>;
        fn save_native_workflow_edit(
            &mut self,
            _id: &str,
            _revision: &str,
            _input: native_workflow_edit::Input,
        ) -> Result<(), native_workflow_edit::Error>;
        /// Validate/project the new workflow without reading or writing the store.
        fn preview_native_workflow_create(
            &self,
            _input: native_workflow_edit::CreateInput,
        ) -> Result<native_workflow_edit::Document, native_workflow_edit::Error>;
        /// Append a new record only. The provided ID must not exist at commit.
        fn create_native_workflow(
            &mut self,
            _input: native_workflow_edit::CreateInput,
        ) -> Result<(), native_workflow_edit::Error>;
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
        fn native_workflow_list(&self) -> Result<Vec<WorkflowListItem>, String>;
        /// Completed native workflow runs, newest first, without result payloads.
        fn list_native_workflow_history(&self) -> Result<Vec<WorkflowRunListItem>, String>;
        fn get_native_workflow_history(&self, _id: &str) -> Result<Option<WorkflowRunRecord>, String>;
        fn clear_native_workflow_history(&mut self) -> Result<(), String>;
        /// Persist deletion strictly before the confirmed absolute UTC cutoff.
        /// This operation does not touch query history or workflow definitions.
        fn retain_native_workflow_history_before(&mut self, _cutoff: &str) -> Result<usize, String>;
        fn workflows(&self) -> Result<Vec<Workflow>, String>;
        /// Save a workflow through the host's registry use case (N13); an edit
        /// of a stored name replaces its steps. An empty name is refused at the
        /// port. The default answers the fixed error; the UI falls back to the
        /// memory port.
        fn save_workflow(&mut self, _name: &str, _steps: &[String]) -> Result<(), String>;
        /// Run a workflow through the host (N13); every step reports name,
        /// success and one summary line. The default answers the fixed error;
        /// the UI falls back to the memory port.
        fn run_workflow(&mut self, _name: &str) -> Result<Vec<WorkflowStepResult>, String>;
    }

    desktop_fallback! {
        Err("workflow delete needs the live host".into());
        /// Delete the uniquely selected visible workflow via the host registry.
        fn delete_visible_workflow(&mut self, _name: &str) -> Result<(), String>;
        /// Delete one exact saved, user-visible workflow after confirmation.
        /// Unlike the legacy row path, this must never match a display name.
        fn delete_visible_workflow_by_id(&mut self, _id: &str) -> Result<(), String>;
    }
}
