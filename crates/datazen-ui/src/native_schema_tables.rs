use std::collections::{HashMap, HashSet, VecDeque};

use datazen_ui_api::{
    AdapterJob,
    native_schema_config::catalog_table,
    native_schema_deploy::SchemaEndpoints,
    native_transfer::{NativeSchemaDiff, TransferCatalog},
};

use crate::{
    native_transfer_state::{MigrationStep, NativeTool, NativeTransferState},
    state_def::AppState,
    views::schema_diff::schema_diff_table_names::{
        SchemaDiffTablePickVm, TableInfoVm, TablePickOriginVm, TableTypeVm,
        merge_schema_diff_table_picks,
    },
};

#[derive(Default)]
pub(crate) struct SchemaTables {
    selected: Option<HashSet<String>>,
    pub active: Option<String>,
    pub results: HashMap<String, NativeSchemaDiff>,
    pending: VecDeque<SchemaDiffTablePickVm>,
    request: Option<(u32, String, SchemaEndpoints)>,
}

impl SchemaTables {
    pub fn is_comparing(&self) -> bool {
        self.request.is_some()
    }

    pub fn clear_comparison(&mut self) {
        self.active = None;
        self.results.clear();
        self.pending.clear();
        self.request = None;
    }
}

fn catalog_inventory(catalog: &TransferCatalog) -> Vec<TableInfoVm> {
    let schema = catalog
        .sql_scope
        .as_ref()
        .and_then(|scope| scope.schema.clone());
    catalog
        .tables
        .iter()
        .map(|table| TableInfoVm {
            name: table.clone(),
            schema: schema.clone(),
            table_type: TableTypeVm::Table,
            row_count: None,
        })
        .collect()
}

impl NativeTransferState {
    pub(crate) fn schema_table_picks(&self) -> Vec<SchemaDiffTablePickVm> {
        if self.schema_endpoints().is_none() || self.schema_config.importing() {
            return Vec::new();
        }
        let Some((source, target)) = self
            .source
            .catalog
            .as_ref()
            .zip(self.target.catalog.as_ref())
        else {
            return Vec::new();
        };
        let mut picks = merge_schema_diff_table_picks(
            &catalog_inventory(source),
            &catalog_inventory(target),
            "",
            "",
        );
        for pick in &mut picks {
            if let Some(selected) = &self.schema_tables.selected {
                pick.enabled = selected.contains(&pick.name);
            }
            // The formal port receives bare relation names together with the
            // exact independently authorized source and target scopes.
            pick.source_name = pick
                .source_name
                .as_deref()
                .and_then(|name| catalog_table(source, name))
                .map(str::to_owned);
            pick.target_name = pick
                .target_name
                .as_deref()
                .and_then(|name| catalog_table(target, name))
                .map(str::to_owned);
        }
        picks
    }

    pub(crate) fn selected_schema_tables(&self) -> Vec<SchemaDiffTablePickVm> {
        self.schema_table_picks()
            .into_iter()
            .filter(|pick| pick.enabled)
            .collect()
    }

    pub(crate) fn schema_table_config_names(&self) -> (Vec<String>, Vec<String>) {
        let (source, target): (Vec<_>, Vec<_>) = self
            .selected_schema_tables()
            .into_iter()
            .partition(|pick| pick.origin != TablePickOriginVm::TargetOnly);
        let names =
            |picks: Vec<SchemaDiffTablePickVm>| picks.into_iter().map(|pick| pick.name).collect();
        (names(source), names(target))
    }

    pub(crate) fn clear_schema_selection(&mut self) {
        self.schema_tables.selected = Some(HashSet::new());
        self.schema_tables.clear_comparison();
    }

    pub(crate) fn reset_schema_selection(&mut self) {
        self.schema_tables.selected = None;
        self.schema_tables.clear_comparison();
    }

    pub(crate) fn restore_schema_tables(
        &mut self,
        tables: &[String],
        target_only: &[String],
    ) -> bool {
        let Some((source, target)) = self
            .source
            .catalog
            .as_ref()
            .zip(self.target.catalog.as_ref())
        else {
            return false;
        };
        let picks = self.schema_table_picks();
        let mut selected = HashSet::new();
        for (names, target_only) in [(tables, false), (target_only, true)] {
            for name in names {
                let table = if target_only {
                    catalog_table(target, name)
                } else {
                    catalog_table(source, name)
                };
                let pick = table.and_then(|table| {
                    picks.iter().find(|pick| {
                        if target_only {
                            pick.origin == TablePickOriginVm::TargetOnly
                                && pick.target_name.as_deref() == Some(table)
                        } else {
                            pick.source_name.as_deref() == Some(table)
                        }
                    })
                });
                if !pick.is_some_and(|pick| selected.insert(pick.name.clone())) {
                    self.clear_schema_selection();
                    return false;
                }
            }
        }
        self.schema_tables.selected = Some(selected);
        self.schema_tables.clear_comparison();
        true
    }
}

impl AppState {
    pub(crate) fn toggle_schema_table(&mut self, name: &str) {
        let state = &mut self.native_transfer;
        let mut selected: HashSet<_> = state
            .selected_schema_tables()
            .into_iter()
            .map(|pick| pick.name)
            .collect();
        if !selected.remove(name) {
            selected.insert(name.to_owned());
        }
        state.schema_tables.selected = Some(selected);
        state.schema_tables.clear_comparison();
        state.schema_error = None;
        self.invalidate_schema_plan();
    }

    pub(crate) fn select_all_schema_tables(&mut self, selected: bool) {
        let state = &mut self.native_transfer;
        state.schema_tables.selected = Some(
            state
                .schema_table_picks()
                .into_iter()
                .filter(|_| selected)
                .map(|pick| pick.name)
                .collect(),
        );
        state.schema_tables.clear_comparison();
        state.schema_error = None;
        self.invalidate_schema_plan();
    }

    pub(crate) fn compare_native_schema(&mut self) {
        let state = &mut self.native_transfer;
        if state.tool != NativeTool::SchemaDiff
            || state.busy()
            || state.source.loading
            || state.target.loading
        {
            return;
        }
        let Some(endpoints) = state.schema_endpoints() else {
            return;
        };
        let selected = state.selected_schema_tables();
        let Some(first) = selected.first() else {
            return;
        };
        let tables = &mut state.schema_tables;
        tables.clear_comparison();
        tables.active = Some(first.name.clone());
        tables.pending = selected.into();
        state.schema_error = None;
        state.comparing_schema = true;
        self.compare_next_schema_table(endpoints);
    }

    fn compare_next_schema_table(&mut self, endpoints: SchemaEndpoints) {
        let state = &mut self.native_transfer;
        let tables = &mut state.schema_tables;
        while let Some(pick) = tables.pending.pop_front() {
            let Some(source) = pick.source_name else {
                continue;
            };
            state.compare_epoch = state.compare_epoch.wrapping_add(1);
            let epoch = state.compare_epoch;
            let target_exists = pick.target_name.is_some();
            let target = pick.target_name.unwrap_or_else(|| source.clone());
            let job = AdapterJob::CompareNativeUnifiedSchemaTable {
                epoch,
                endpoints: endpoints.clone(),
                source_table: source,
                target_table: target,
                target_exists,
            };
            tables.request = Some((epoch, pick.name, endpoints));
            if !self.desktop.begin_job(job) {
                self.schema_table_compared(
                    epoch,
                    Err("Cannot start the schema comparison.".into()),
                );
            }
            return;
        }
        state.comparing_schema = false;
    }

    pub(crate) fn schema_table_compared(
        &mut self,
        epoch: u32,
        result: Result<NativeSchemaDiff, String>,
    ) {
        let state = &mut self.native_transfer;
        if !state.comparing_schema
            || state.step != MigrationStep::Compare
            || state
                .schema_tables
                .request
                .as_ref()
                .is_none_or(|(pending, _, _)| *pending != epoch)
        {
            return;
        }
        let Some((_, name, endpoints)) = state.schema_tables.request.take() else {
            return;
        };
        if state.schema_endpoints().as_ref() != Some(&endpoints) {
            state.schema_tables.clear_comparison();
            state.comparing_schema = false;
            return;
        }
        match result {
            Ok(diff) => {
                state.schema_tables.results.insert(name, diff);
                self.compare_next_schema_table(endpoints);
            }
            Err(error) => {
                state.schema_tables.clear_comparison();
                state.schema_error = Some(error);
                state.comparing_schema = false;
                state.step = MigrationStep::Objects;
                state.profiles.focus_action = Some("native-schema-compare");
            }
        }
    }
}
