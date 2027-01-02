use super::StructureState;
use datazen_ui_api::ColumnDraft;
use rune::TextEdit;

pub struct SchemaStore {
    pub(crate) er_metadata: crate::views::er::metadata::State,
    pub er_schema: Option<(String, String)>,
    pub(crate) er_database_tab: Option<crate::schema_workflows_state::ErDatabaseTab>,
    pub(crate) er_open_menu: crate::views::er::open_table::State,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) er_native_export: crate::views::er::native_export::State,
    pub er_selected: Option<String>,
    pub er_search: TextEdit,
    pub er_zoom: f32,
    pub(crate) er_pan: (f32, f32),
    pub(crate) er_graph_epoch: u64,
    pub(crate) er_auto_fit_pending: bool,
    pub(crate) er_layered_cache: crate::views::er::mounted_layered::LayoutCache,
    pub(crate) er_collapsed_overrides: std::collections::BTreeMap<String, bool>,
    pub er_graph_interaction: crate::graph_canvas::GraphInteraction,
    pub er_positions: std::collections::BTreeMap<String, (f32, f32)>,
    pub column_drafts: std::collections::BTreeMap<String, Vec<ColumnDraft>>,
    pub(crate) native_column_submission: crate::views::structure::ColumnSubmission,
    pub(crate) connected_column_selection: Option<(u32, u32, String)>,
    pub draft_name: TextEdit,
    pub draft_type: TextEdit,
    pub structure_generation: u32,
    pub(crate) table_ddl_context: Option<(u32, rune::PointerPress)>,
    pub(crate) bound_structure: Option<(
        u32,
        datazen_ui_api::NativeStructureTarget,
        Option<Result<datazen_ui_api::TableStructure, String>>,
    )>,
    pub structures: std::collections::BTreeMap<String, StructureState>,
    pub(crate) native_index_dialog: crate::views::native_indexes::IndexDialog,
    pub(crate) connected_fk_actions: Option<crate::workspace_state::ConnectedFkActions>,
}

impl Default for SchemaStore {
    fn default() -> Self {
        Self {
            er_metadata: Default::default(),
            er_schema: Default::default(),
            er_database_tab: Default::default(),
            er_open_menu: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            er_native_export: Default::default(),
            er_selected: Default::default(),
            er_search: TextEdit::default(),
            er_zoom: 1.0,
            er_pan: (0.0, 0.0),
            er_graph_epoch: Default::default(),
            er_auto_fit_pending: Default::default(),
            er_layered_cache: Default::default(),
            er_collapsed_overrides: Default::default(),
            er_graph_interaction: Default::default(),
            er_positions: Default::default(),
            column_drafts: Default::default(),
            native_column_submission: Default::default(),
            connected_column_selection: Default::default(),
            draft_name: TextEdit::new(String::new()),
            draft_type: TextEdit::new(String::new()),
            structure_generation: Default::default(),
            table_ddl_context: Default::default(),
            bound_structure: Default::default(),
            structures: Default::default(),
            native_index_dialog: Default::default(),
            connected_fk_actions: Default::default(),
        }
    }
}

impl SchemaStore {
    pub(crate) fn clear_er_view(&mut self) {
        self.er_layered_cache.clear();
        self.er_metadata = Default::default();
        self.er_open_menu.close();
        #[cfg(not(target_arch = "wasm32"))]
        self.er_native_export.clear();
        self.er_schema = None;
        self.er_selected = None;
        self.er_search.clear();
        self.er_zoom = 1.0;
        self.er_pan = (0.0, 0.0);
        self.er_positions.clear();
        self.er_graph_epoch = self.er_graph_epoch.wrapping_add(1);
        self.er_graph_interaction.reset();
        self.er_auto_fit_pending = false;
        self.er_collapsed_overrides.clear();
    }
}
