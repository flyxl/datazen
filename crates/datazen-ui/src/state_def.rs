use crate::types::Section;
use datazen_ui_api::{DesktopAdapter, MemoryWorkspace, Tabs, UnimplementedAdapter};

mod ai;
mod connection;
mod connection_store;
mod dashboard;
mod query;
mod query_results;
pub(crate) mod result_edits;
mod results;
mod schema;
mod settings;
mod shell;
mod table;
mod tools;
mod wapp;
mod workflow;

pub use ai::AiStore;
pub(crate) use connection::{KvDraft, ProbeState};
pub use connection_store::ConnectionStore;
pub use dashboard::DashboardStore;
pub use query::QueryStore;
pub use query_results::QueryResultSession;
pub(crate) use results::{
    ChartState, NativeExplainState, NativeQueryExportStatus, WorkflowChartExport,
    WorkflowStepChart, WorkflowStepSource,
};
pub use results::{FkBreadcrumb, QueryResultTab, StructureState, WidgetBarsState};
pub use schema::SchemaStore;
pub use settings::SettingsStore;
pub use shell::ShellStore;
pub use table::{ActiveTable, TableStore};
pub use tools::ToolsStore;
pub use wapp::WappStore;
pub use workflow::WorkflowStore;
pub(crate) use workflow::WorkflowOperationNotice;
pub use crate::query_editor_tabs::QueryEditorDraft;

pub struct AppState {
    pub active: Section,
    pub(crate) hub: crate::views::hub::Hub,
    pub(crate) settings_return_section: Option<Section>,
    pub workspace: MemoryWorkspace,
    pub desktop: Box<dyn DesktopAdapter>,
    pub tabs: Tabs,
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    pub(crate) native_app_handle: Option<rune::AppHandle<AppState>>,
    pub shell: ShellStore,
    pub connection: ConnectionStore,
    pub query: QueryStore,
    pub table: TableStore,
    pub schema: SchemaStore,
    pub settings: SettingsStore,
    pub dashboard: DashboardStore,
    pub workflow: WorkflowStore,
    pub ai: AiStore,
    pub wapp: WappStore,
    pub tools: ToolsStore,
}

impl Default for AppState {
    fn default() -> Self {
        Self::initialize(MemoryWorkspace::new())
    }
}

impl AppState {
    fn initialize(workspace: MemoryWorkspace) -> Self {
        Self {
            active: Section::Connections,
            hub: Default::default(),
            settings_return_section: None,
            workspace,
            desktop: Box::new(UnimplementedAdapter),
            tabs: Tabs::new(),
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            native_app_handle: None,
            shell: ShellStore::default(),
            connection: ConnectionStore::default(),
            query: QueryStore::default(),
            table: TableStore::default(),
            schema: SchemaStore::default(),
            settings: SettingsStore::default(),
            dashboard: DashboardStore::default(),
            workflow: WorkflowStore::default(),
            ai: AiStore::default(),
            wapp: WappStore::default(),
            tools: ToolsStore::default(),
        }
    }

    pub(crate) fn without_demo_data() -> Self {
        Self::initialize(MemoryWorkspace::empty())
    }

    pub(crate) fn demo_fallback_allowed(&self) -> bool {
        self.workspace.allows_demo_fallback()
    }
}
