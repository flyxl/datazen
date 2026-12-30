//! Default desktop new hidden-SQL widget: mount the existing React-port drawer,
//! bind its editable SQL surface and dispatch the selected database with the recipe.
use super::chart_widget_tile::TileViewMode;
use super::widget_editor_drawer::{
    self as drawer, WidgetEditorDrawer, WidgetEditorDrawerState, WidgetSaveVm,
};
use crate::components::chart::chart_canvas as chart;
use crate::i18n::{t, with_language};
use crate::sql_editor::{highlight_with_palette, SyntaxPalette};
use crate::state_def::AppState;
use crate::types::Section;
use crate::ui::button::KeyedButton;
use datazen_ui_api::{self as api, native_dashboard_sql_add as port};
use rune::{El, TextEdit};

pub(crate) struct Draft {
    pub owner: port::Prepared,
    drawer: WidgetEditorDrawerState,
    database: Option<String>,
    database_open: bool,
    sql: TextEdit,
    preview: Option<(String, Vec<String>)>,
    preview_failed: bool,
}

impl Draft {
    fn clear_preview(&mut self) {
        self.preview = None;
        self.preview_failed = false;
        self.drawer.open_select = None;
        if let Some(config) = self.drawer.draft.chart_config.as_mut() {
            config.x_axis = None;
            config.y_axes.clear();
            config.group_by = None;
        }
    }

    fn columns(&self) -> &[String] {
        self.preview
            .as_ref()
            .filter(|(sql, _)| {
                sql == &self.drawer.hidden_sql.sql
                    && self.drawer.hidden_sql.connection_id == self.owner.connection_id
            })
            .map_or(&[], |(_, columns)| columns.as_slice())
    }

    fn has_preview(&self) -> bool {
        self.database
            .as_ref()
            .is_some_and(|name| Some(name) == self.owner.preview_database.as_ref())
    }

    fn can_save(&self) -> bool {
        self.database.is_some()
            && (!self.has_preview()
                || self.drawer.draft.view_mode != TileViewMode::Chart
                || self.drawer.draft.chart_config.as_ref().is_some_and(|c| {
                    c.x_axis
                        .as_ref()
                        .is_some_and(|x| self.columns().contains(x))
                        && !c.y_axes.is_empty()
                        && c.y_axes.iter().all(|y| self.columns().contains(y))
                }))
    }
}

impl AppState {
    fn preview_stock_sql(&mut self, lease: &port::LeaseId) {
        if self.active != Section::Dashboards || !self.dashboard_report_open {
            return;
        }
        let Some(d) = self.dashboard_sql_add.as_mut().filter(|d| {
            &d.owner.lease == lease && d.drawer.hidden_sql.connection_id == d.owner.connection_id
        }) else {
            return;
        };
        let Some(database) = d.database.clone().filter(|_| d.has_preview()) else {
            return;
        };
        let sql = d.drawer.hidden_sql.sql.clone();
        d.clear_preview();
        match self
            .desktop
            .preview_native_dashboard_sql_add_columns(lease, &database, &sql)
        {
            Ok(columns) if !columns.is_empty() => d.preview = Some((sql, columns)),
            _ => d.preview_failed = true,
        }
    }

    pub(crate) fn open_stock_sql_drawer(&mut self, board: &str) {
        let owner = match self.desktop.prepare_native_dashboard_sql_add(board) {
            Ok(owner) => owner,
            Err(port::Error::Unsupported) => return,
            Err(_) => {
                self.stock_sql_prepare_failed = true;
                self.widget_error = Some(
                    with_language(self.builtin_language(), || {
                        t("dashboard.reportNeedsConnection")
                    })
                    .into(),
                );
                return;
            }
        };
        let profile = self.desktop_profile(&owner.connection_id);
        let mut drawer = WidgetEditorDrawerState::default();
        let mut widget = drawer::empty_draft("new-dashboard-sql");
        widget.title = with_language(self.builtin_language(), || t("dashboard.newWidget")).into();
        let mut hidden = drawer::default_hidden_sql();
        if owner.preview_database.is_none() {
            hidden.sql.clear();
        }
        drawer.begin_open(
            Some(&widget),
            Some(&hidden),
            true,
            Some(&owner.board_id),
            &widget.id,
        );
        drawer.deliver_connections(vec![drawer::ConnectionOptionVm {
            id: owner.connection_id.clone(),
            name: profile
                .map_or(owner.connection_id.as_str(), |c| c.name.as_str())
                .to_owned(),
        }]);
        let sql = TextEdit::new(hidden.sql);
        drawer.set_hidden_connection(&owner.connection_id);
        let database = owner.database_options.default.clone();
        self.stock_sql_prepare_failed = false;
        self.dashboard_sql_add = Some(Draft {
            owner,
            drawer,
            sql,
            database,
            database_open: false,
            preview: None,
            preview_failed: false,
        });
        self.dashboard_report_open = true;
    }

    fn submit_stock_sql(
        &mut self,
        mounted: &port::LeaseId,
        database: Option<&str>,
        payload: WidgetSaveVm,
    ) {
        if self.active != Section::Dashboards || !self.dashboard_report_open {
            return;
        }
        let Some(draft) = self.dashboard_sql_add.as_ref() else {
            return;
        };
        // The migrated drawer captures the rendered payload in its Save button.
        // Reject a delayed press if any field has since changed in the same lease.
        if !draft.can_save() || draft.drawer.save_payload().as_ref() != Some(&payload) {
            return;
        }
        let Some(database) = database.filter(|name| draft.database.as_deref() == Some(*name))
        else {
            return;
        };
        let Some(hidden) = payload.hidden_sql else {
            return;
        };
        if &draft.owner.lease != mounted || hidden.connection_id != draft.owner.connection_id {
            return;
        }
        let request = port::Request {
            lease: draft.owner.lease.clone(),
            board_id: draft.owner.board_id.clone(),
            connection_id: hidden.connection_id,
            database: database.to_owned(),
            sql: hidden.sql,
            title: Some(payload.widget.title),
            view_mode: match payload.widget.view_mode {
                TileViewMode::Chart => api::dashboard_types::ViewMode::Chart,
                TileViewMode::Table => api::dashboard_types::ViewMode::Table,
            },
            chart_config: payload.widget.chart_config.map(chart_config),
        };
        if self.desktop.save_native_dashboard_sql_add(request).is_ok() {
            self.cancel_native_dashboard_report();
        } else {
            self.widget_error =
                Some(with_language(self.builtin_language(), || t("common.error")).into());
        }
    }
}

pub(crate) fn overlay(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(draft) = state.dashboard_sql_add.as_ref() else {
        return;
    };
    let sql_owner = draft.owner.lease.clone();
    let edit_owner = sql_owner.clone();
    let k = crate::ui::kit::kit(dark);
    let theme = state.sql_syntax_theme();
    let palette = SyntaxPalette::live(theme, dark);
    let sql = rune_kit::CodeEditor::new(&draft.sql)
        .label(crate::i18n::t("dashboard.sql"))
        .language("sql")
        .plain()
        .height(158.0)
        .highlight_spans(move |sql| highlight_with_palette(sql, palette))
        .highlight_key((theme.id(), dark))
        .on_edit(move |s: &mut AppState| {
            s.dashboard_sql_add
                .as_mut()
                .filter(|d| d.owner.lease == edit_owner)
                .map(|d| &mut d.sql)
                .unwrap_or(&mut s.detached_input)
        })
        .on_change(move |s: &mut AppState, _| {
            if let Some(d) = s
                .dashboard_sql_add
                .as_mut()
                .filter(|d| d.owner.lease == sql_owner)
            {
                if d.drawer.hidden_sql.sql != d.sql.text {
                    d.clear_preview();
                    d.drawer.set_hidden_sql(&d.sql.text);
                }
            }
        })
        .build(k)
        .key("dashboard-stock-sql-code-editor");
    let sql = if let Some(error) = &state.widget_error {
        rune::col()
            .w_full()
            .child(rune::text(error.clone()).role("alert"))
            .child(sql)
    } else {
        sql
    };
    let close_owner = draft.owner.lease.clone();
    let save_owner = close_owner.clone();
    let save_database = draft.database.clone();
    let preview_owner = close_owner.clone();
    let form_owner = close_owner.clone();
    let mut preview = rune::col().w_full().child(
        rune_kit::Button::new(crate::i18n::t("dashboard.previewSqlColumns"))
            .disabled(draft.drawer.hidden_sql.connection_id != draft.owner.connection_id)
            .on_press(move |s: &mut AppState| s.preview_stock_sql(&preview_owner))
            .build_keyed(k, "dashboard-stock-preview-columns"),
    );
    if draft.preview_failed {
        preview = preview.child(
            rune::text(crate::i18n::t("dashboard.previewSqlColumnsUnavailable")).role("alert"),
        );
    }
    let database = database_field(draft, k, layer);
    let mut drawer = WidgetEditorDrawer::<AppState>::new(&draft.drawer, &[], 0)
        .guarded_state(move |s| {
            s.dashboard_sql_add
                .as_mut()
                .filter(|d| d.owner.lease == form_owner)
                .map(|d| &mut d.drawer)
                .ok_or(&mut s.detached_input)
        })
        .stock_save_ready(draft.can_save())
        .show_view_mode(draft.has_preview())
        .database_field(database)
        .sql_editor(sql)
        .on_close_tx(move |s, tx| {
            if s.dashboard_sql_add
                .as_ref()
                .is_some_and(|draft| draft.owner.lease == close_owner)
            {
                let opener = if s.uses_exact_dashboard_route() {
                    "dashboard-exact-add-sql"
                } else {
                    "dashboard-add-widget"
                };
                s.cancel_native_dashboard_report();
                tx.return_focus(opener, tx.by_keys() || tx.focus_visible());
            }
        })
        .on_save(move |s, p| s.submit_stock_sql(&save_owner, save_database.as_deref(), p));
    if draft.has_preview() {
        drawer = drawer.stock_axes(draft.columns(), preview);
    }
    drawer.build(dark, layer);
}

fn database_field(draft: &Draft, k: &rune_kit::Kit, layer: &mut Vec<El>) -> El {
    let owner = draft.owner.lease.clone();
    let toggle = owner.clone();
    let close = owner.clone();
    super::report_database_field::build(
        "widget-editor-database-select",
        &draft.owner.database_options.names,
        draft.database.as_deref(),
        draft.database_open,
        k,
        layer,
        move |s| {
            if let Some(d) = s
                .dashboard_sql_add
                .as_mut()
                .filter(|d| d.owner.lease == toggle)
            {
                d.database_open = !d.database_open;
            }
        },
        move |s| {
            if let Some(d) = s
                .dashboard_sql_add
                .as_mut()
                .filter(|d| d.owner.lease == close)
            {
                d.database_open = false;
            }
        },
        move |s, database| {
            if let Some(d) = s.dashboard_sql_add.as_mut().filter(|d| {
                d.owner.lease == owner
                    && d.owner
                        .database_options
                        .names
                        .iter()
                        .any(|name| name == database)
            }) {
                if d.database.as_deref() != Some(database) {
                    d.database = Some(database.to_owned());
                    d.clear_preview();
                    if !d.has_preview() {
                        d.drawer.set_view_mode(TileViewMode::Chart);
                    }
                }
                d.database_open = false;
            }
        },
    )
}

fn chart_config(c: chart::ChartConfig) -> api::ChartConfig {
    macro_rules! translate { ($v:expr,$from:ident,$to:ident,$($x:ident),+) => {{ match $v {$(chart::$from::$x=>api::$to::$x),+} }}; }
    api::ChartConfig {
        chart_type: translate!(
            c.chart_type,
            ChartType,
            ChartType,
            Bar,
            Line,
            Pie,
            Scatter,
            Area
        ),
        aggregation: translate!(
            c.aggregation,
            AggregationType,
            AggregationType,
            None,
            Sum,
            Avg,
            Count,
            Min,
            Max,
            DistinctCount
        ),
        sort_by: translate!(
            c.sort_by,
            ChartSort,
            ChartSortBy,
            None,
            XAsc,
            XDesc,
            YAsc,
            YDesc
        ),
        x_axis: c.x_axis,
        y_axes: c.y_axes,
        group_by: c.group_by,
        show_legend: c.show_legend,
        show_grid: c.show_grid,
        show_values: c.show_values,
        color_scheme: c.color_scheme,
        time_domain: c.time_domain.map(|[a, b]| (a, b)),
        time_ticks: (!c.time_ticks.is_empty()).then_some(c.time_ticks),
    }
}
