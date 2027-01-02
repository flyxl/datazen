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
        let (database, schema) = scope.locate(self.connection.desktop_catalog.as_ref()?, name)?;
        Some(datazen_ui_api::NativeStructureTarget {
            connection: self.connection.desktop_connection.clone()?,
            session: self.connection.navigator_value_search_session_generation?,
            database: database.into(),
            schema: schema.into(),
            table: name.into(),
        })
    }

    pub fn next_structure_generation(&mut self) -> u32 {
        self.schema.table_ddl_context = None;
        self.schema.structure_generation += 1;
        self.schema.structure_generation
    }

    pub(crate) fn selected_bound_table(&self) -> Option<&datazen_ui_api::NativeStructureTarget> {
        self.table.bound_table_tabs.get(&self.tabs.selected()?.id)
    }

    pub(crate) fn selected_bound_view(&self) -> bool {
        self.selected_bound_table()
            .zip(self.connection.desktop_catalog.as_ref())
            .is_some_and(|(target, catalog)| target.is_view_in(catalog))
    }

    pub(crate) fn selected_bound_value_filter(
        &self,
    ) -> Option<&datazen_ui_api::native_navigator_objects::ValuePredicate> {
        self.table.bound_value_filters.get(&self.tabs.selected()?.id)
    }

    pub(crate) fn clear_bound_value_filter(&mut self) {
        if let Some(tab) = self.tabs.selected() {
            self.table.bound_value_filters.remove(&tab.id);
            self.table.active.table_page = 0;
            self.reload_table_page();
        }
    }

    pub(crate) fn bound_structure_is_current(
        &self,
        target: &datazen_ui_api::NativeStructureTarget,
    ) -> bool {
        self.active == Section::Workspace
            && self.connection.connect_loading.is_none()
            && self.connection.desktop_connection.as_deref() == Some(target.connection.as_str())
            && self.connection.navigator_value_search_session_generation == Some(target.session)
            && self.selected_bound_table() == Some(target)
            && self
                .connection.desktop_catalog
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
        let filter = self.table.active.filter.clone();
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
        self.table.table_read_error = None;
        self.table.table_loading = Some(generation);
        self.table.table_page_size_read = read_owner.map(|owner| (owner, generation, page_size));
        self.table.active.grid.set_editable(false);
        self.table.active.bound_table = Some((generation, target, read));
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
            self.schema.bound_structure = Some((
                generation,
                target,
                Some(Err(crate::i18n::t("common.loadTableStructureFailed").into())),
            ));
            return false;
        }
        self.schema.bound_structure = Some((generation, target, None));
        true
    }

    pub(super) fn connected_fk_request(
        &self,
        generation: u32,
        title: &str,
    ) -> Option<(datazen_ui_api::NativeForeignKeyActionsRequest, u32)> {
        if self.active != Section::Workspace
            || self.table.table_view != crate::types::TableView::ForeignKeys
            || self.connection.connect_loading.is_some()
            || self.selected_bound_table().is_some()
            || self.table.table_read_error.is_some()
            || !self.table.active.grid.has_page()
            || self.table.active.grid.table_label() != title
        {
            return None;
        }
        let tab = self
            .tabs
            .selected_table()
            .filter(|tab| tab.title == title)?;
        let attachment = self.desktop.native_navigator_objects_attachment()?;
        if self.connection.desktop_connection.as_deref() != Some(attachment.connection.as_str())
            || self.connection.navigator_value_search_session_generation != Some(attachment.generation)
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
        let entry = self.schema.structures.get(title)?;
        if entry.loading || entry.error.is_some() {
            return None;
        }
        let (current, tab) = self.connected_fk_request(entry.generation, title)?;
        let accepted = self
            .schema.connected_fk_actions
            .as_ref()
            .filter(|recent| recent.matches(&current, tab))?;
        let actions = accepted.rows.as_deref()?;
        paired_fk_actions(&entry.data.as_ref()?.foreign_keys, actions).then_some(actions)
    }

    pub fn begin_structure_read(&mut self, table: &str) {
        self.schema.connected_fk_actions = None;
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
            self.schema.connected_fk_actions = fk_request.map(|(request, tab)| ConnectedFkActions {
                request,
                tab,
                rows: None,
            });
            self.schema.structures.insert(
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
        #[cfg(not(target_arch = "wasm32"))]
        if self.connection.desktop_connection.is_some() {
            self.schema.structures.insert(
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
        self.schema.structures.insert(
            table.to_owned(),
            StructureState {
                generation,
                loading: false,
                error: None,
                data: Some(data),
            },
        );
    }

    pub fn next_widget_bars_generation(&mut self) -> u32 {
        self.dashboard.widget_bars_generation += 1;
        self.dashboard.widget_bars_generation
    }

    pub fn begin_widget_bars_read(&mut self, id: u64) {
        let generation = self.next_widget_bars_generation();
        let job = AdapterJob::WidgetBars { generation, id };
        if self.desktop.begin_job(job) {
            self.dashboard.widget_bars.insert(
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
        self.dashboard.widget_bars.insert(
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
            self.dashboard.widget_bars.insert(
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

    pub fn refresh_widget_bars(&mut self) {
        let ids: Vec<u64> = self.host_widgets().iter().map(|widget| widget.id).collect();
        for id in ids {
            self.begin_widget_bars_read(id);
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
