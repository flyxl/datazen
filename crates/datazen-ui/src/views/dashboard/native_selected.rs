//! Exact board readback, separate from the singleton hidden-SQL bar flow.
//! Entering this route or clicking a board must never execute a workflow.
use crate::ui::prelude::*;
use std::sync::Arc;

mod board_create;
use super::native_overlay::{self, notice};
use super::retained_table::{captured_table, query_view_table};
pub(in crate::views) use board_create::new_board_action;
use board_create::NewBoardNotice;

use datazen_ui_api::dashboard_types::NativeWorkflowDashboardTable;
use datazen_ui_api::{
    native_dashboard_workflow_widget::ProjectionDisplay, NativeDashboardBoard,
    NativeDashboardQueryChart, NativeDashboardQueryChartConfigOutcome,
    NativeDashboardQueryChartConfigRevision, NativeDashboardQueryChartConfigUpdate,
    NativeDashboardQueryChartConfigUpdateError, NativeDashboardQueryRunScope,
    NativeDashboardQueryViewUpdate, NativeDashboardReadback, NativeDashboardWidgetIdentity,
    NativeDashboardWidgetSource,
};
use rune::{tok, Mods, ScrollPos, ScrollSpec};

use crate::{i18n::t, state_def::AppState, types::Section, ui::kit::kit};

#[derive(Default)]
pub(crate) struct Selection {
    pub(super) board: Option<String>,
    recorded: recorded::ReadState,
    pub(super) deletion: super::native_delete::DeleteState,
    pub(super) query_refresh: super::query_refresh::RefreshState,
    pub(super) workflow_widget: super::native_workflow_widget::WorkflowWidget,
    pub(super) rename: super::native_rename::RenameState,
    expanded: Option<Expansion>,
    retained_view_notice: Option<(QueryViewOwner, ChartSaveNotice)>,
    pub(super) history: super::native_query_history::History,
    pub(super) widget_edit: super::native_widget_edit::WidgetEdit,
    pub(super) integer: super::native_integer_tile::IntegerState,
    expand_serial: u64,
    new_board_notice: Option<NewBoardNotice>,
}

mod board;
pub(in crate::views) mod recorded;
mod tabs;
pub(in crate::views) use board::DashboardRoute;
mod tile;
use tile::tile;

mod expanded_view;
mod expansion;
mod page;
mod report_actions;
mod retained_binding;
pub(in crate::views) use page::page;
pub(super) use report_actions::{basic_report_add_available, BASIC_REPORT_ADD};
use retained_binding::query_view_switch;

impl Selection {
    pub(super) fn admits_workflow_widget(&self) -> bool {
        self.expanded.is_none()
            && !self.integer.drawer.open
            && !self.history.is_open()
            && !self.deletion.has_prompt()
            && !self.rename.is_active()
            && !self.widget_edit.is_open()
    }

    pub(super) fn admits_query_history(&self) -> bool {
        self.admits_workflow_widget() && !self.workflow_widget.presentation_is_open()
    }
}

/// Presentation preference only. Life and revision checks come from the
/// retained Query store; these strings are neither connection nor SQL inputs.
#[derive(Clone, PartialEq, Eq)]
struct QueryViewOwner {
    board: String,
    widget: String,
    workflow: String,
    scope: NativeDashboardQueryRunScope,
}

impl QueryViewOwner {
    fn for_widget(
        state: &AppState,
        board: &str,
        widget: &NativeDashboardWidgetIdentity,
    ) -> Option<Self> {
        Some(Self {
            board: board.into(),
            widget: widget.id.clone(),
            workflow: widget.workflow_id.clone(),
            scope: state.desktop.native_dashboard_query_run_scope(
                board,
                &widget.id,
                &widget.workflow_id,
            )?,
        })
    }

    fn view_state(
        &self,
        state: &AppState,
        revision: &NativeDashboardQueryChartConfigRevision,
    ) -> datazen_ui_api::NativeDashboardQueryViewState {
        state.desktop.native_dashboard_query_view_state(
            &self.board,
            &self.widget,
            &self.workflow,
            &self.scope,
            revision,
        )
    }

    fn current(
        &self,
        state: &AppState,
        revision: &NativeDashboardQueryChartConfigRevision,
    ) -> bool {
        state.desktop.native_dashboard_query_view_is_current(
            &self.board,
            &self.widget,
            &self.workflow,
            &self.scope,
            revision,
        )
    }
}

enum Expansion {
    Legacy(ExpandedChart),
    Retained(RetainedExpansion),
}

#[derive(Clone, PartialEq)]
enum RetainedBody {
    Table(Arc<NativeWorkflowDashboardTable>),
    QueryChart(Arc<NativeDashboardQueryChart>),
}

#[derive(Clone)]
struct RetainedExpansion {
    board: String,
    widget: NativeDashboardWidgetIdentity,
    body: RetainedBody,
    serial: u64,
    opener_ring: bool,
    config: RetainedChartControls,
    query_owner: Option<QueryViewOwner>,
}

#[derive(Clone, Default)]
struct RetainedChartControls {
    axis_collapsed: bool,
    select_open: std::collections::HashMap<String, bool>,
    notice: Option<ChartSaveNotice>,
}

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum ChartSaveNotice {
        Invalid => "dashboard.nativeChartConfigInvalid",
        Stale => "dashboard.nativeChartConfigStale",
        Unverified => "dashboard.nativeChartConfigUnverified",
    }
    fn message;
}

impl ChartSaveNotice {
    fn locked(self) -> bool {
        matches!(self, Self::Stale | Self::Unverified)
    }
}

const RETAINED_COLLAPSE: &str = "dashboard-exact-retained-collapse";

impl RetainedExpansion {
    fn opener(&self) -> String {
        format!("dashboard-exact-retained-expand-{}", self.widget.id)
    }

    fn matches_tile(&self, board: &str, widget: &NativeDashboardWidgetIdentity) -> bool {
        self.board == board
            && &self.widget == widget
            && match &self.body {
                RetainedBody::Table(_) => {
                    widget.source == NativeDashboardWidgetSource::SavedWorkflowTable
                        && widget.captured_run_id.is_some()
                }
                RetainedBody::QueryChart(_) => {
                    widget.source == NativeDashboardWidgetSource::RetainedQueryChart
                }
            }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct ExpandedChart {
    board: String,
    widget: String,
    workflow: String,
    native_id: u64,
    generation: u32,
    serial: u64,
    opener_ring: bool,
}

const NEW_BOARD: &str = "dashboard-exact-new-panel";
const TAB_STRIP: &str = "dashboard-exact-tabs";
const CHART_COLLAPSE: &str = "dashboard-exact-chart-collapse";

impl ExpandedChart {
    fn matches_widget(&self, board: &str, widget: &NativeDashboardWidgetIdentity) -> bool {
        self.board == board
            && self.widget == widget.id
            && self.workflow == widget.workflow_id
            && widget.source
                == (NativeDashboardWidgetSource::LegacyDefaultChart {
                    native_id: self.native_id,
                })
    }

    fn has_current_bars(&self, state: &AppState) -> bool {
        ready_generation(state, self.native_id) == Some(self.generation)
    }
}

fn ready_generation(state: &AppState, id: u64) -> Option<u32> {
    let cache = state.widget_bars.get(&id)?;
    if cache.loading || cache.error.is_some() || cache.bars.is_none() {
        return None;
    }
    Some(cache.generation)
}

#[cfg(test)]
mod retained_expansion_tests;

#[cfg(test)]
mod exact_table_card_floor_test;
