//! Requests for the selected catalog, table structure and dashboard widgets.
use super::{paired_fk_actions, ConnectedFkActions};
use crate::state_def::{StructureState, WidgetBarsState};
use crate::support::catalog::TableMatch;
use crate::types::Section;
use datazen_ui_api::AdapterJob;

use crate::state_def::AppState;

impl AppState {
    pub(crate) fn catalog_table_target(
        &self,
        name: &str,
        scope: TableMatch,
    ) -> Option<datazen_ui_api::NativeStructureTarget> {
        let (database, schema) = scope.locate(self.desktop_catalog.as_ref()?, name)?;
        Some(datazen_ui_api::NativeStructureTarget {
            connection: self.desktop_connection.clone()?,
            session: self.navigator_value_search_session_generation?,
            database: database.into(),
            schema: schema.into(),
            table: name.into(),
        })
    }

    /// Bump and return the next structure generation (E1). Every structure
    /// request — a table open, a view switch, an ER open — starts one, so a
    /// delivery from a read the table's entry has moved past is dropped.
    pub fn next_structure_generation(&mut self) -> u32 {
        self.table_ddl_context = None;
        self.structure_generation += 1;
        self.structure_generation
    }

    pub(crate) fn selected_bound_table(&self) -> Option<&datazen_ui_api::NativeStructureTarget> {
        self.bound_table_tabs.get(&self.tabs.selected()?.id)
    }

    pub(crate) fn selected_bound_view(&self) -> bool {
        self.selected_bound_table()
            .zip(self.desktop_catalog.as_ref())
            .is_some_and(|(target, catalog)| target.is_view_in(catalog))
    }

    pub(crate) fn selected_bound_value_filter(
        &self,
    ) -> Option<&datazen_ui_api::native_navigator_objects::ValuePredicate> {
        self.bound_value_filters.get(&self.tabs.selected()?.id)
    }

    pub(crate) fn clear_bound_value_filter(&mut self) {
        if let Some(tab) = self.tabs.selected() {
            self.bound_value_filters.remove(&tab.id);
            self.table_page = 0;
            self.reload_table_page();
        }
    }

    pub(crate) fn bound_structure_is_current(
        &self,
        target: &datazen_ui_api::NativeStructureTarget,
    ) -> bool {
        self.active == Section::Workspace
            && self.connect_loading.is_none()
            && self.desktop_connection.as_deref() == Some(target.connection.as_str())
            && self.navigator_value_search_session_generation == Some(target.session)
            && self.selected_bound_table() == Some(target)
            && self
                .desktop_catalog
                .as_ref()
                .is_some_and(|catalog| target.is_present_in(catalog))
    }

    pub(crate) fn request_bound_table(
        &mut self,
        target: datazen_ui_api::NativeStructureTarget,
        page: u32,
    ) -> bool {
        if !self.bound_structure_is_current(&target) {
            return false;
        }
        let page_size = self.effective_table_page_size(&target.table);
        let read_owner = self.table_page_size_owner(&target.table);
        let generation = self.next_read_generation();
        let sort = self.manual_sort_for_table(&target.table).cloned();
        let filter = self.filter.clone();
        let structured = self.effective_structured_filter();
        let value_search = self.selected_bound_value_filter().cloned();
        let preview =
            value_search.is_none() && self.desktop.supports_bound_table_read_preview(&target);
        let read = super::bound_read::BoundRead::pending(preview.then(|| {
            super::bound_read::BoundReadPlan {
                page,
                page_size,
                sort: sort.clone(),
                filter: filter.clone(),
                structured: structured.clone(),
            }
        }));
        if !self.desktop.begin_job(AdapterJob::ReadBoundTable {
            generation,
            target: target.clone(),
            page,
            page_size,
            sort,
            filter,
            structured,
            value_search,
        }) {
            return false;
        }
        self.table_read_error = None;
        self.table_loading = Some(generation);
        self.table_page_size_read = read_owner.map(|owner| (owner, generation, page_size));
        self.grid.set_editable(false);
        self.bound_table = Some((generation, target, read));
        true
    }

    pub(crate) fn request_bound_structure(
        &mut self,
        target: datazen_ui_api::NativeStructureTarget,
    ) -> bool {
        if !self.bound_structure_is_current(&target) {
            return false;
        }
        let generation = self.next_structure_generation();
        if !self.desktop.begin_job(AdapterJob::ReadBoundStructure {
            generation,
            target: target.clone(),
        }) {
            self.bound_structure = Some((
                generation,
                target,
                Some(Err(crate::i18n::t("common.loadTableStructureFailed").into())),
            ));
            return false;
        }
        self.bound_structure = Some((generation, target, None));
        true
    }

    pub(super) fn connected_fk_request(
        &self,
        generation: u32,
        title: &str,
    ) -> Option<(datazen_ui_api::NativeForeignKeyActionsRequest, u32)> {
        if self.active != Section::Workspace
            || self.table_view != crate::types::TableView::ForeignKeys
            || self.connect_loading.is_some()
            || self.selected_bound_table().is_some()
            || self.table_read_error.is_some()
            || !self.grid.has_page()
            || self.grid.table_label() != title
        {
            return None;
        }
        let tab = self
            .tabs
            .selected_table()
            .filter(|tab| tab.title == title)?;
        let attachment = self.desktop.native_navigator_objects_attachment()?;
        if self.desktop_connection.as_deref() != Some(attachment.connection.as_str())
            || self.navigator_value_search_session_generation != Some(attachment.generation)
        {
            return None;
        }
        let target = self.catalog_table_target(title, TableMatch::OnlyRelation)?;
        Some((
            datazen_ui_api::NativeForeignKeyActionsRequest {
                generation,
                attachment,
                target,
            },
            tab.id,
        ))
    }

    pub(crate) fn connected_fk_actions_for(
        &self,
        title: &str,
    ) -> Option<&[datazen_ui_api::NativeForeignKeyActions]> {
        let entry = self.structures.get(title)?;
        if entry.loading || entry.error.is_some() {
            return None;
        }
        let (current, tab) = self.connected_fk_request(entry.generation, title)?;
        let accepted = self
            .connected_fk_actions
            .as_ref()
            .filter(|recent| recent.matches(&current, tab))?;
        let actions = accepted.rows.as_deref()?;
        paired_fk_actions(&entry.data.as_ref()?.foreign_keys, actions).then_some(actions)
    }

    /// E1: ask for one table's structure as a job — the four reads (DDL,
    /// columns, indexes, foreign keys) travel together and land as one
    /// delivery. A live Native attachment owns its structure even if the
    /// worker refuses the job. The demo alone can synthesize an answer from
    /// its own memory tables; the real attachment must not display those.
    pub fn begin_structure_read(&mut self, table: &str) {
        self.connected_fk_actions = None;
        if let Some(owner) = self.selected_bound_table().cloned() {
            if table == owner.table {
                self.request_bound_structure(owner);
            }
            return;
        }

        let generation = self.next_structure_generation();
        let job = AdapterJob::ReadStructure {
            generation,
            table: table.to_owned(),
        };
        let fk_request = self.connected_fk_request(generation, table);
        if self.desktop.begin_job(job) {
            self.connected_fk_actions = fk_request.map(|(request, tab)| ConnectedFkActions {
                request,
                tab,
                rows: None,
            });
            self.structures.insert(
                table.to_owned(),
                StructureState {
                    generation,
                    loading: true,
                    error: None,
                    data: None,
                },
            );
            return;
        }
        // The live Native host owns this table. A declined queue request
        // is not an empty structure, and a same-named demo table is unrelated.
        #[cfg(not(target_arch = "wasm32"))]
        if self.desktop_connection.is_some() {
            self.structures.insert(
                table.to_owned(),
                StructureState {
                    generation,
                    loading: false,
                    error: Some(crate::i18n::t("common.loadTableStructureFailed").into()),
                    data: None,
                },
            );
            return;
        }
        let data = datazen_ui_api::TableStructure {
            ddl: self.structure_ddl(table).unwrap_or_default(),
            columns: self.structure_columns(table).unwrap_or_default(),
            primary_keys: Vec::new(),
            indexes: self.structure_indexes(table).unwrap_or_default(),
            foreign_keys: self.structure_foreign_keys(table).unwrap_or_default(),
            ..Default::default()
        };
        self.structures.insert(
            table.to_owned(),
            StructureState {
                generation,
                loading: false,
                error: None,
                data: Some(data),
            },
        );
    }

    /// Bump and return the next widget-bars generation (E2). Every bars
    /// request — a dashboards open, a widget save, a manual refresh —
    /// starts one, so a delivery from a read the widget's entry has moved
    /// past is dropped.
    pub fn next_widget_bars_generation(&mut self) -> u32 {
        self.widget_bars_generation += 1;
        self.widget_bars_generation
    }

    /// E2: ask for one widget's bars as a job — the widget's query runs
    /// over the live session on the worker's runtime. An earlier adapter can
    /// answer synchronously; a declined/unsupported read remains an error.
    pub fn begin_widget_bars_read(&mut self, id: u64) {
        let generation = self.next_widget_bars_generation();
        let job = AdapterJob::WidgetBars { generation, id };
        if self.desktop.begin_job(job) {
            self.widget_bars.insert(
                id,
                WidgetBarsState {
                    generation,
                    loading: true,
                    error: None,
                    bars: None,
                },
            );
            return;
        }
        let (bars, error) = match self.host_widget_bars(id) {
            Ok(bars) => (Some(bars), None),
            Err(error) => (None, Some(error)),
        };
        self.widget_bars.insert(
            id,
            WidgetBarsState {
                generation,
                loading: false,
                error,
                bars,
            },
        );
    }

    pub(crate) fn refresh_saved_dashboard_sql(&mut self, id: u64) {
        let generation = self.next_widget_bars_generation();
        if self
            .desktop
            .begin_job(AdapterJob::RefreshNativeDashboardSql { generation, id })
        {
            self.widget_bars.insert(
                id,
                WidgetBarsState {
                    generation,
                    loading: true,
                    error: None,
                    bars: None,
                },
            );
        } else {
            self.begin_widget_bars_read(id);
        }
    }

    /// E2: ask for every widget's bars — the page's open, a save and the
    /// manual refresh button all restart the whole chart set.
    pub fn refresh_widget_bars(&mut self) {
        let ids: Vec<u64> = self.host_widgets().iter().map(|widget| widget.id).collect();
        for id in ids {
            self.begin_widget_bars_read(id);
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
