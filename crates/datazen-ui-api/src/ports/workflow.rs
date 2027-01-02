use super::*;

pub trait WorkflowPort {
    fn begin_workflow_inventory(&mut self, _generation: u64) -> bool {
        false
    }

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

    fn workflow_driver_command_definitions(
        &self,
        _driver_type: &str,
    ) -> Result<Vec<DriverCommandDefinition>, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.to_string())
    }

    desktop_fallback! {
        false;
        fn supports_workflow_csv(&self) -> bool;
        fn supports_native_workflow_history_clear(&self) -> bool;
        fn supports_native_workflow_retention(&self) -> bool;
    }

    desktop_fallback! {
        None;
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
        fn preview_native_workflow_create(
            &self,
            _input: native_workflow_edit::CreateInput,
        ) -> Result<native_workflow_edit::Document, native_workflow_edit::Error>;
        fn create_native_workflow(
            &mut self,
            _input: native_workflow_edit::CreateInput,
        ) -> Result<(), native_workflow_edit::Error>;
    }

    desktop_fallback! {
        Err(DESKTOP_NOT_IMPLEMENTED.into());
        fn native_workflow_list(&self) -> Result<Vec<WorkflowListItem>, String>;
        fn list_native_workflow_history(&self) -> Result<Vec<WorkflowRunListItem>, String>;
        fn get_native_workflow_history(&self, _id: &str) -> Result<Option<WorkflowRunRecord>, String>;
        fn clear_native_workflow_history(&mut self) -> Result<(), String>;
        fn retain_native_workflow_history_before(&mut self, _cutoff: &str) -> Result<usize, String>;
        fn workflows(&self) -> Result<Vec<Workflow>, String>;
        fn save_workflow(&mut self, _name: &str, _steps: &[String]) -> Result<(), String>;
        fn run_workflow(&mut self, _name: &str) -> Result<Vec<WorkflowStepResult>, String>;
    }

    desktop_fallback! {
        Err("workflow delete needs the live host".into());
        fn delete_visible_workflow(&mut self, _name: &str) -> Result<(), String>;
        fn delete_visible_workflow_by_id(&mut self, _id: &str) -> Result<(), String>;
    }
}
