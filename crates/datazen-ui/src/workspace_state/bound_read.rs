//! Exact accepted request provenance for a bound table's read-only SQL preview.
use crate::AppState;
use datazen_ui_api::{ColumnFilter, ColumnSort, FilterCondition, NativeStructureTarget, TablePage};

pub(crate) struct BoundReadPlan {
    pub(crate) page: u32,
    pub(crate) page_size: u32,
    pub(crate) sort: Option<ColumnSort>,
    pub(crate) filter: Option<ColumnFilter>,
    pub(crate) structured: Vec<FilterCondition>,
}

impl BoundReadPlan {
    fn matches_page(&self, target: &NativeStructureTarget, page: &TablePage) -> bool {
        page.table == target.table
            && page.page == self.page
            && page.page_size == self.page_size
            && page.sort == self.sort
            && page.filter == self.filter
    }
}

pub(crate) struct BoundRead {
    pub(crate) completed: bool,
    plan: Option<BoundReadPlan>,
}

impl BoundRead {
    pub(super) fn pending(plan: Option<BoundReadPlan>) -> Self {
        Self {
            completed: false,
            plan,
        }
    }

    pub(super) fn complete(&mut self, target: &NativeStructureTarget, page: Option<&TablePage>) {
        self.completed = true;
        if !self
            .plan
            .as_ref()
            .is_some_and(|plan| page.is_some_and(|page| plan.matches_page(target, page)))
        {
            self.plan = None;
        }
    }
}

impl AppState {
    pub(crate) fn bound_preview_plan(&self) -> Option<(&NativeStructureTarget, &BoundReadPlan)> {
        let (generation, target, read) = self.bound_table.as_ref()?;
        let plan = read.plan.as_ref()?;
        // A successful empty-next probe does not publish that page, and a
        // same-name tab in another namespace cannot use its receipt.
        (read.completed
            && *generation == self.read_generation
            && self.bound_structure_is_current(target)
            && self.table_loading.is_none()
            && self.table_read_error.is_none()
            && self.grid.has_page()
            && self.grid.table_label() == target.table
            && self.grid.page() == plan.page
            && self.table_page == plan.page
            && self.grid.page_size() == plan.page_size
            && self.effective_table_page_size(&target.table) == plan.page_size
            && self.manual_sort_for_table(&target.table) == plan.sort.as_ref()
            && self.filter == plan.filter
            && self.structured_filter.len() == plan.structured.len()
            && self.effective_structured_rows().zip(&plan.structured).all(
                |((draft, connector), applied)| {
                    draft.column == applied.column
                        && draft.operator == applied.operator
                        && draft.value == applied.value
                        && connector == applied.connector
                },
            )
            && self.selected_bound_value_filter().is_none())
        .then_some((target, plan))
    }
}
