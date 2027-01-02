//! Read-only persisted Dashboard snapshots, never execution or Native leases.
use super::*;
use datazen_ui_api::dashboard_types::{
    Dashboard, DashboardWidget, RunIndexEntry, ViewMode, WidgetRun, WidgetRunStatus,
};
use datazen_ui_api::DashboardReadFailure;

#[derive(Clone, PartialEq, Eq)]
struct CardOwner {
    board: String,
    widget: String,
    workflow: String,
    revision: String,
}

impl CardOwner {
    fn of(board: &Dashboard, widget: &DashboardWidget) -> Self {
        Self {
            board: board.id.clone(),
            widget: widget.id.clone(),
            workflow: widget.workflow_id.clone(),
            revision: board.updated_at.clone(),
        }
    }

    fn is_current(&self, selection: &Selection) -> bool {
        selection
            .recorded
            .selected(selection.board.as_deref())
            .is_some_and(|board| {
                board.id == self.board
                    && board.updated_at == self.revision
                    && board.widgets.iter().any(|widget| {
                        widget.id == self.widget && widget.workflow_id == self.workflow
                    })
            })
    }
}

enum Request {
    Inventory,
    Board(String),
    Index(CardOwner),
    Report(CardOwner, RunIndexEntry),
}

struct Shown {
    owner: CardOwner,
    run: Option<WidgetRun>,
}

#[derive(Default)]
pub(super) struct ReadState {
    generation: u64,
    pending: Option<Request>,
    inventory: Option<Vec<Dashboard>>,
    report: Option<Shown>,
    failed: Option<DashboardReadFailure>,
}

impl ReadState {
    fn selected(&self, preference: Option<&str>) -> Option<&Dashboard> {
        let boards = self.inventory.as_ref()?;
        let id = preference.or_else(|| boards.first().map(|board| board.id.as_str()))?;
        boards.iter().find(|board| board.id == id)
    }

    fn clear(&mut self) {
        self.pending = None;
        self.inventory = None;
        self.report = None;
        self.failed = None;
    }

    fn fail(&mut self, failure: DashboardReadFailure) {
        // The fixed-login transport may have lost authorization. Never show
        // cached, unverified boards or results after a failed read.
        self.clear();
        self.failed = Some(failure);
    }

    fn begin(&mut self, requested: Request) -> Option<u64> {
        let Some(generation) = self.generation.checked_add(1) else {
            self.fail(DashboardReadFailure::Unavailable);
            return None;
        };
        self.generation = generation;
        self.pending = Some(requested);
        self.report = None;
        self.failed = None;
        Some(generation)
    }

    fn take(&mut self, generation: u64, matches: impl FnOnce(&Request) -> bool) -> Option<Request> {
        if self.generation != generation || !self.pending.as_ref().is_some_and(matches) {
            return None;
        }
        self.pending.take()
    }
}

fn valid_board(board: &Dashboard) -> bool {
    let mut ids = std::collections::BTreeSet::new();
    !board.id.is_empty()
        && !board.updated_at.is_empty()
        && board.widgets.iter().all(|widget| {
            !widget.id.is_empty()
                && !widget.workflow_id.is_empty()
                && ids.insert(widget.id.as_str())
        })
}

fn valid_inventory(boards: &[Dashboard]) -> bool {
    let mut ids = std::collections::BTreeSet::new();
    boards
        .iter()
        .all(|board| valid_board(board) && ids.insert(board.id.as_str()))
}

impl AppState {
    pub(crate) fn retire_recorded_dashboard(&mut self) {
        self.native_dashboard_selection.recorded.clear();
    }

    fn recorded_dashboard_active(&self) -> bool {
        self.active == Section::Dashboards && self.desktop.dashboard_read_only()
    }

    pub(crate) fn load_recorded_dashboards(&mut self) {
        if !self.recorded_dashboard_active() {
            return;
        }
        let read = &mut self.native_dashboard_selection.recorded;
        if matches!(read.pending, Some(Request::Inventory)) {
            return;
        }
        read.clear();
        let Some(generation) = read.begin(Request::Inventory) else {
            return;
        };
        if !self.desktop.begin_dashboard_inventory(generation) {
            read.fail(DashboardReadFailure::Unavailable);
        }
    }

    pub(crate) fn finish_dashboard_inventory(
        &mut self,
        generation: u64,
        result: Result<Vec<Dashboard>, DashboardReadFailure>,
    ) {
        if !self.recorded_dashboard_active() {
            return;
        }
        let read = &mut self.native_dashboard_selection.recorded;
        if read
            .take(generation, |request| matches!(request, Request::Inventory))
            .is_none()
        {
            return;
        }
        match result {
            Ok(boards) if valid_inventory(&boards) => {
                read.inventory = Some(boards);
            }
            Err(failure) => read.fail(failure),
            _ => read.fail(DashboardReadFailure::Unavailable),
        }
    }

    fn choose_recorded_dashboard(&mut self, id: &str) {
        if !self.recorded_dashboard_active() {
            return;
        }
        let selection = &mut self.native_dashboard_selection;
        let read = &mut selection.recorded;
        if read.pending.is_some() || read.selected(Some(id)).is_none() {
            return;
        }
        if read
            .selected(selection.board.as_deref())
            .is_some_and(|board| board.id == id)
        {
            return;
        }
        selection.board = Some(id.into());
        let Some(generation) = read.begin(Request::Board(id.into())) else {
            return;
        };
        if !self.desktop.begin_dashboard_snapshot(generation, id) {
            read.fail(DashboardReadFailure::Unavailable);
        }
    }

    pub(crate) fn finish_dashboard_snapshot(
        &mut self,
        generation: u64,
        result: Result<Dashboard, DashboardReadFailure>,
    ) {
        if !self.recorded_dashboard_active() {
            return;
        }
        let selection = &mut self.native_dashboard_selection;
        let read = &mut selection.recorded;
        let Some(Request::Board(id)) =
            read.take(generation, |request| matches!(request, Request::Board(_)))
        else {
            return;
        };
        let board = match result {
            Ok(board) => board,
            Err(failure) => {
                read.fail(failure);
                return;
            }
        };
        if board.id != id || selection.board.as_deref() != Some(id.as_str()) || !valid_board(&board)
        {
            read.fail(DashboardReadFailure::Unavailable);
            return;
        }
        let Some(current) = read
            .inventory
            .as_mut()
            .and_then(|boards| boards.iter_mut().find(|entry| entry.id == id))
        else {
            read.fail(DashboardReadFailure::Unavailable);
            return;
        };
        // Replace the one authoritative board, never maintain a parallel copy.
        *current = board;
    }

    fn show_recorded_dashboard_result(&mut self, owner: CardOwner, rendered_generation: u64) {
        if !self.recorded_dashboard_active() {
            return;
        }
        let selection = &mut self.native_dashboard_selection;
        if !owner.is_current(selection) {
            return;
        }
        let read = &mut selection.recorded;
        if read.pending.is_some() || read.generation != rendered_generation {
            return;
        }
        let Some(generation) = read.begin(Request::Index(owner.clone())) else {
            return;
        };
        if !self.desktop.begin_dashboard_run_index(
            generation,
            &owner.board,
            &owner.widget,
            &owner.workflow,
            &owner.revision,
        ) {
            read.fail(DashboardReadFailure::Unavailable);
        }
    }

    pub(crate) fn finish_dashboard_run_index(
        &mut self,
        generation: u64,
        result: Result<Vec<RunIndexEntry>, DashboardReadFailure>,
    ) {
        if !self.recorded_dashboard_active() {
            return;
        }
        let selection = &mut self.native_dashboard_selection;
        let Some(Request::Index(owner)) = selection
            .recorded
            .take(generation, |request| matches!(request, Request::Index(_)))
        else {
            return;
        };
        if !owner.is_current(selection) {
            selection.recorded.fail(DashboardReadFailure::Unavailable);
            return;
        }
        let read = &mut selection.recorded;
        let mut index = match result {
            Ok(index) => index,
            Err(failure) => {
                read.fail(failure);
                return;
            }
        };
        // The latest-index request is bounded to one result.
        if index.len() > 1 {
            read.fail(DashboardReadFailure::Unavailable);
            return;
        }
        let Some(entry) = index.pop() else {
            read.report = Some(Shown { owner, run: None });
            return;
        };
        if entry.id.is_empty() {
            read.fail(DashboardReadFailure::Unavailable);
            return;
        }
        let run = entry.id.clone();
        let Some(generation) = read.begin(Request::Report(owner.clone(), entry)) else {
            return;
        };
        if !self.desktop.begin_dashboard_recorded_run(
            generation,
            &owner.board,
            &owner.widget,
            &owner.workflow,
            &owner.revision,
            &run,
        ) {
            read.fail(DashboardReadFailure::Unavailable);
        }
    }

    pub(crate) fn finish_dashboard_recorded_run(
        &mut self,
        generation: u64,
        result: Result<WidgetRun, DashboardReadFailure>,
    ) {
        if !self.recorded_dashboard_active() {
            return;
        }
        let selection = &mut self.native_dashboard_selection;
        let Some(Request::Report(owner, entry)) = selection
            .recorded
            .take(generation, |request| matches!(request, Request::Report(..)))
        else {
            return;
        };
        if !owner.is_current(selection) {
            selection.recorded.fail(DashboardReadFailure::Unavailable);
            return;
        }
        let read = &mut selection.recorded;
        match result {
            Ok(run)
                if run.id == entry.id
                    && run.dashboard_id == owner.board
                    && run.widget_id == owner.widget
                    && run.workflow_id == owner.workflow
                    && run.started_at == entry.started_at
                    && run.status == entry.status
                    && run.alert_fired == entry.alert_fired
                    && run.rows.iter().all(|row| row.len() == run.columns.len()) =>
            {
                read.report = Some(Shown {
                    owner,
                    run: Some(run),
                });
            }
            Err(failure) => read.fail(failure),
            _ => read.fail(DashboardReadFailure::Unavailable),
        }
    }
}

pub(in crate::views) fn page(state: &AppState, k: &Kit, dark: bool) -> El {
    let selection = &state.native_dashboard_selection;
    let read = &selection.recorded;
    let mut page = crate::ui::layout::pane("dashboards-page").fill(k.c.page);
    let refresh = Button::new(t("dashboard.reloadSaved"))
        .disabled(read.pending.is_some())
        .on_press(|state: &mut AppState| state.load_recorded_dashboards())
        .build_keyed(k, "dashboard-recorded-refresh");
    let selected = read.selected(selection.board.as_deref());
    page = page
        .child(super::tabs::board_tabs(
            read.inventory
                .iter()
                .flatten()
                .map(|board| (board.id.as_str(), board.name.as_str())),
            selection
                .board
                .as_deref()
                .or_else(|| selected.map(|board| board.id.as_str())),
            Some(refresh),
            AppState::choose_recorded_dashboard,
            k,
        ))
        .child(
            notice(
                k,
                "dashboard-recorded-readonly",
                "dashboard.recordedReadOnly",
                false,
            )
            .px(12.0)
            .py(6.0),
        );
    if let Some(failure) = read.failed {
        let (key, label) = match failure {
            DashboardReadFailure::Changed => {
                ("dashboard-recorded-changed", "dashboard.recordedChanged")
            }
            DashboardReadFailure::Unavailable => (
                "dashboard-recorded-unavailable",
                "dashboard.recordedUnavailable",
            ),
        };
        return page.child(notice(k, key, label, true).px(12.0).py(6.0));
    }
    if read.inventory.is_none() || matches!(read.pending, Some(Request::Board(_))) {
        return page.child(
            notice(
                k,
                "dashboard-recorded-loading",
                "dashboard.recordedLoading",
                false,
            )
            .px(12.0)
            .py(6.0),
        );
    }
    let Some(board) = selected else {
        return page.child(notice(
            k,
            "dashboard-recorded-no-board",
            if selection.board.is_some() {
                "dashboard.nativeBoardMissing"
            } else {
                "dashboard.emptyBoards"
            },
            false,
        ));
    };
    page = page.child(crate::views::dashboards_workflows::report_toolbar_layout(
        typography::strong_caption(k, board.name.clone()).key("dashboard-report-title"),
        board.widgets.len(),
        k,
    ));
    let mut report = crate::ui::layout::pane("dashboard-exact-selected")
        .gap(12.0)
        .padding(16.0)
        .scroll(ScrollSpec::default());
    if board.widgets.is_empty() {
        return page.child(report.child(notice(
            k,
            "dashboard-exact-empty",
            "dashboard.nativeNoWidget",
            false,
        )));
    }
    report = report.child(super::super::native_widget_layout::board_grid(
        &board.widgets,
        |widget| widget.layout,
        |widget, _| card(read, board, widget, k, dark),
        None,
    ));

    page.child(report)
}

fn card(read: &ReadState, board: &Dashboard, widget: &DashboardWidget, k: &Kit, dark: bool) -> El {
    let generation = read.generation;
    let owns = |current: &CardOwner| {
        current.board == board.id
            && current.widget == widget.id
            && current.workflow == widget.workflow_id
            && current.revision == board.updated_at
    };
    let pending = matches!(&read.pending, Some(Request::Index(current) | Request::Report(current, _)) if owns(current));
    let shown = read.report.as_ref().filter(|shown| owns(&shown.owner));
    let button_owner = CardOwner::of(board, widget);
    let action = Button::new(t("dashboard.recordedView"))
        .disabled(read.pending.is_some())
        .on_press(move |state: &mut AppState| {
            state.show_recorded_dashboard_result(button_owner.clone(), generation)
        })
        .build_keyed(k, format!("dashboard-recorded-view-{}", widget.id));
    let header = super::super::chart_widget_tile::card_header_shell(
        format!("dashboard-exact-header-{}", widget.id),
        typography::strong_caption(k, widget.title.clone()),
    )
    .child(action);
    let body = if pending {
        notice(
            k,
            "dashboard-recorded-result-loading",
            "dashboard.recordedLoading",
            false,
        )
    } else if let Some(shown) = shown {
        match &shown.run {
            None => notice(
                k,
                "dashboard-recorded-no-history",
                "dashboard.noHistory",
                false,
            ),
            Some(run) => match run.status {
                WidgetRunStatus::Error => {
                    notice(k, "dashboard-recorded-error", "dashboard.runError", true)
                }
                WidgetRunStatus::Timeout => notice(
                    k,
                    "dashboard-recorded-timeout",
                    "dashboard.runTimeout",
                    true,
                ),
                WidgetRunStatus::Ok if widget.view_mode == ViewMode::Chart => {
                    super::super::query_result_chart::widget_run_chart(
                        run,
                        widget.chart_config.as_ref(),
                        dark,
                    )
                }
                WidgetRunStatus::Ok => super::super::retained_table::widget_run_table(run, k),
            },
        }
    } else {
        notice(
            k,
            "dashboard-recorded-not-loaded",
            "dashboard.recordedNotLoaded",
            false,
        )
    };
    crate::ui::layout::stack(format!("dashboard-exact-widget-{}", widget.id), 6.0)
        .padding(8.0)
        .framed(k, k.radius.md, k.c.bg_base)
        .child(header)
        .child(body)
}

#[cfg(test)]
mod tests;
