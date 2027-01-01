mod common;
use common::*;
use datazen_ui::test_support::*;
#[allow(unused_imports)]
use datazen_ui::{
    query_selected, sql_editor, type_, view, AppState, Section, Setting, APP_FONTS,
    APP_FONT_FAMILIES, NAVIGATOR_WIDTH_DEFAULT, NAVIGATOR_WIDTH_KEY, NAVIGATOR_WIDTH_MAX,
    NAVIGATOR_WIDTH_MIN, RAIL_WIDTH_COLLAPSED, RAIL_WIDTH_EXPANDED, SIDEBAR_RAIL_WIDTH_KEY,
    TABLE_PAGE_SIZE,
};
#[allow(unused_imports)]
use rune::{Env, Runtime};

    #[test]
    fn a_workflow_run_lands_through_the_job_channel() {
        use datazen_ui::app_poll;

        let mut runtime = runtime();
        runtime.poll = Some(app_poll);
        runtime.state.desktop = Box::new(JobAdapter::new());
        runtime.frame(0.0);
        let (x, y) = runtime.find("rail-workflows").expect("workflows navigation");
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(1.0);
        // T145: a workflow to run comes from the registry the page's list
        // read (the JobAdapter answers no sync workflows, so the memory
        // port's audit workflow is the row); the row's press opens the run
        // panel and the execute press sends the engine job.
        let (x, y) = runtime.find("workflow-audit").expect("the workflow row");
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(1.0);
        runtime.settle_all();
        runtime.frame(0.0);

        let (x, y) = runtime
            .find("workflow-execute-button")
            .expect("the run panel's execute button");
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(0.0);
        assert!(
            runtime.state.workflow_run_is_pending(),
            "the engine job is in flight"
        );
        assert!(runtime.state.latest_workflow_summaries().is_empty(), "no results yet");

        runtime.settle_all();
        runtime.frame(0.0);
        runtime.frame(0.0);
        assert!(!runtime.state.workflow_run_is_pending(), "the delivery landed");
        assert_eq!(runtime.state.latest_workflow_summaries().len(), 1, "the step report is up");
        assert_eq!(runtime.state.latest_workflow_summaries()[0].step, "SELECT 1");
        assert!(runtime.state.latest_workflow_summaries()[0].ok);
    }

    #[test]
    fn unsupported_migration_host_has_no_memory_tool_actions() {
        let mut runtime = runtime();
        runtime.frame(0.0);
        runtime.state.select(datazen_ui::types::Section::Tools);
        runtime.frame(0.0);
        runtime.settle_all();
        runtime.frame(0.0);
        assert!(runtime.find("tools-page").is_some());
        assert!(runtime.find("migration-host-unavailable").is_some());
        for key in ["sync-tool", "tool-sync", "tool-compare", "tool-transfer",
                    "sync-run", "transfer-review", "compare-apply", "value-search-tool"] {
            assert!(runtime.find(key).is_none(), "unexpected migration/demo action {key}");
        }
    }

    #[test]
    fn an_empty_dashboard_has_its_own_empty_state() {
        let mut runtime = runtime();
        runtime.frame(0.0);
        let (x, y) = runtime.find("rail-dashboards").expect("dashboards navigation");
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(0.0);

        assert!(runtime.find("dashboards-page").is_some());
        assert!(runtime.find("dashboard-empty").is_some(), "the empty list has its own state");
        assert!(runtime.find("widget-1").is_none());
    }

    #[test]
    fn a_bar_chart_shows_the_zero_and_the_maximum() {
        use datazen_ui_api::WorkspaceApi;

        let mut runtime = runtime();
        runtime.frame(0.0);
        runtime
            .state
            .workspace
            .save_dashboard_widget("Weekly", "select 1")
            .unwrap();
        let (x, y) = runtime.find("rail-dashboards").unwrap();
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.settle_all();
        runtime.frame(1.0);

        assert!(runtime.find("widget-1").is_some());
        assert!(runtime.find("widget-chart-1").is_some());
        let generation = runtime.state.widget_bars[&1].generation;
        let zero = runtime.presented(&format!("widget-block-1-manual-{generation}-0"))
            .expect("the zero bar is drawn");
        let max = runtime.presented(&format!("widget-block-1-manual-{generation}-3"))
            .expect("the maximum bar is drawn");
        assert!(zero.0[3] >= 1.0, "the zero bar keeps a sliver: {:?}", zero);
        assert!(max.0[3] >= 80.0, "the maximum bar is tall: {:?}", max);
        assert!(max.0[3] > zero.0[3] + 60.0, "the chart is proportional");
    }

    #[test]
    fn a_widget_without_a_title_cannot_be_saved() {
        let mut runtime = runtime();
        runtime.frame(0.0);
        let (x, y) = runtime.find("rail-dashboards").unwrap();
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(1.0);
        assert!(runtime.find("widget-form").is_some());

        let (x, y) = runtime.find("widget-save").expect("save button");
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(0.0);
        assert!(runtime.find("dashboard-empty").is_some(), "nothing was saved");
        assert!(runtime.find("widget-form-error").is_some(), "the refusal is visible");

        runtime.state.widget_title = rune::TextEdit::new("Weekly");
        runtime.state.widget_query = rune::TextEdit::new("select 1");
        let (x, y) = runtime.find("widget-save").unwrap();
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(0.0);
        assert!(runtime.find("widget-1").is_some(), "the widget joins the dashboard");
        assert!(runtime.find("widget-chart-1").is_some(), "its chart renders");
        assert!(runtime.find("widget-form-error").is_none());
    }

    /// N13: an adapter whose registry and dashboard answer, recording what
    /// the forms save. Its lists win over the memory port's demo lists.


    #[test]
    fn a_host_registry_and_dashboard_replace_the_demo_lists() {
        let mut runtime = runtime();
        runtime.state.desktop = Box::new(AdapterServingWorkflows::default());
        runtime.frame(0.0);

        // The workflows page lists the host's workflow, not the port's demo.
        let (x, y) = runtime.find("rail-workflows").expect("workflows navigation");
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(1.0);
        assert!(
            runtime.find("workflow-host-etl").is_some(),
            "the host's workflow is listed"
        );
        assert!(
            runtime.find("workflow-audit").is_none(),
            "the memory port's demo list stepped back"
        );

        // T145: the row's edit affordance opens the edit pane over the
        // host's steps (the visual form's draft).
        let (x, y) = runtime
            .find("workflow-host-etl-edit")
            .expect("the host's row edit affordance");
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(1.0);
        assert!(runtime.find("workflow-form-root").is_some(), "the form opened");
        assert_eq!(
            datazen_ui::views::workflow_page::workflow_draft_to_steps(
                runtime.state.workflow_draft()
            ),
            vec!["SELECT count(*) FROM users".to_owned()],
            "the steps are the host's"
        );

        // The dashboards page shows the host's widget with its own bars.
        let (x, y) = runtime.find("rail-dashboards").expect("dashboards navigation");
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(1.0);
        assert!(runtime.find("widget-7").is_some(), "the host's widget is on the page");
        let generation = runtime.state.widget_bars[&7].generation;
        assert!(runtime.find(&format!("widget-bar-7-manual-{generation}-0")).is_some(),
                "its chart reads the host's bars");
        assert!(runtime.find("dashboard-empty").is_none(), "the empty state stepped back");
    }
