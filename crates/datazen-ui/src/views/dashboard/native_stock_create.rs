//! Default desktop new hidden-SQL widget: mount the existing React-port drawer,
//! bind its editable SQL surface and dispatch the six-field create contract.
use super::chart_widget_tile::TileViewMode;
use super::widget_editor_drawer::{self as drawer, WidgetEditorDrawer, WidgetEditorDrawerState, WidgetSaveVm};
use crate::components::chart::chart_canvas as chart;
use crate::components::sql_code_block::{SqlCodeBlock, SqlCodeBlockState};
use crate::state_def::AppState;
use crate::types::Section;
use datazen_ui_api::{self as api, native_dashboard_sql_add as port};
use rune::El;
use std::rc::Rc;

pub(crate) struct Draft {
    pub owner: port::Prepared,
    drawer: WidgetEditorDrawerState,
    sql: SqlCodeBlockState,
}

impl AppState {
    pub(crate) fn open_stock_sql_drawer(&mut self) {
        let Ok(Some(board)) = self.desktop.native_dashboard_board() else { return };
        let owner = match self.desktop.prepare_native_dashboard_sql_add(&board.id) {
            Ok(owner) => owner,
            Err(port::Error::Unsupported) => return,
            Err(_) => { self.stock_sql_prepare_failed = true; self.widget_error = Some(crate::i18n::t("dashboard.reportNeedsConnection").into()); return; }
        };
        let profile = self.desktop_connections.as_deref().unwrap_or_default().iter().find(|c| c.id == owner.connection_id);
        let mut drawer = WidgetEditorDrawerState::default();
        let mut widget = drawer::empty_draft("new-dashboard-sql");
        widget.title = crate::i18n::t("dashboard.newWidget").into();
        let hidden = drawer::default_hidden_sql();
        drawer.begin_open(Some(&widget), Some(&hidden), true, Some(&owner.board_id), &widget.id);
        drawer.deliver_connections(vec![drawer::ConnectionOptionVm{
            id:owner.connection_id.clone(), name:profile.map_or(owner.connection_id.as_str(),|c|c.name.as_str()).to_owned()
        }]);
        let sql = SqlCodeBlockState::new(hidden.sql,profile.map_or("sql", |c|c.engine.as_str()));
        self.dashboard_sql_add=Some(Draft{owner,drawer,sql});
    }

    fn submit_stock_sql(&mut self, mounted:&port::LeaseId, payload:WidgetSaveVm) {
        if self.active != Section::Dashboards || !self.dashboard_report_open { return }
        let Some(draft)=self.dashboard_sql_add.as_ref() else {return};
        // The migrated drawer captures the rendered payload in its Save button.
        // Reject a delayed press if any field has since changed in the same lease.
        if draft.drawer.save_payload().as_ref()!=Some(&payload) {return}
        let Some(hidden)=payload.hidden_sql else {return};
        if &draft.owner.lease != mounted || hidden.connection_id != draft.owner.connection_id { return }
        let request=port::Request{lease:draft.owner.lease.clone(),board_id:draft.owner.board_id.clone(),
          connection_id:hidden.connection_id,sql:hidden.sql,title:Some(payload.widget.title),
          view_mode:match payload.widget.view_mode {TileViewMode::Chart=>api::dashboard_types::ViewMode::Chart,TileViewMode::Table=>api::dashboard_types::ViewMode::Table},
          chart_config:payload.widget.chart_config.map(chart_config)};
        if self.desktop.save_native_dashboard_sql_add(request).is_ok() {
            self.cancel_native_dashboard_report();
        } else {
            self.widget_error=Some(crate::i18n::t("common.error").into());
        }
    }
}

pub(crate) fn overlay(state:&AppState,dark:bool,layer:&mut Vec<El>) {
    let Some(draft)=state.dashboard_sql_add.as_ref() else {return};
    let sql=SqlCodeBlock::<AppState>::new(&draft.sql)
        .state_access(|s| &mut s.dashboard_sql_add.as_mut().expect("mounted stock SQL editor").sql)
        .on_change(|s,sql| {if let Some(d)=s.dashboard_sql_add.as_mut(){d.drawer.set_hidden_sql(&sql);}})
        .build(dark);
    let sql = if let Some(error)=&state.widget_error { rune::col().w_full().child(rune::text(error.clone()).role("alert")).child(sql) } else {sql};
    let close_owner=draft.owner.lease.clone();
    let save_owner=close_owner.clone();
    WidgetEditorDrawer::<AppState>::new(&draft.drawer,&[],0)
        .state_fn(Rc::new(|s| &mut s.dashboard_sql_add.as_mut().expect("mounted stock drawer").drawer))
        .sql_editor(sql).on_close(move |s|{
            if s.dashboard_sql_add.as_ref().is_some_and(|d|d.owner.lease==close_owner){s.cancel_native_dashboard_report();}
        })
        .on_save(move |s,p|s.submit_stock_sql(&save_owner,p)).build(dark,layer);
}

fn chart_config(c:chart::ChartConfig)->api::ChartConfig {
    macro_rules! translate { ($v:expr,$from:ident,$to:ident,$($x:ident),+) => {{ match $v {$(chart::$from::$x=>api::$to::$x),+} }}; }
    api::ChartConfig{
        chart_type:translate!(c.chart_type, ChartType,ChartType,Bar,Line,Pie,Scatter,Area),
        aggregation:translate!(c.aggregation,AggregationType,AggregationType,None,Sum,Avg,Count,Min,Max,DistinctCount),
        sort_by:translate!(c.sort_by,ChartSort,ChartSortBy,None,XAsc,XDesc,YAsc,YDesc),
        x_axis:c.x_axis,y_axes:c.y_axes,group_by:c.group_by,show_legend:c.show_legend,
        show_grid:c.show_grid,show_values:c.show_values,color_scheme:c.color_scheme,
        time_domain:c.time_domain.map(|[a,b]|(a,b)),time_ticks:(!c.time_ticks.is_empty()).then_some(c.time_ticks),
    }
}
