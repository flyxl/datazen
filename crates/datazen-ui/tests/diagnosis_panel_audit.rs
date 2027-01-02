
use datazen_ui_api::DiagnosisResult;
use datazen_ui_api::{
    native_query_diagnosis::NativeQueryDiagnosisRequest, BuiltinLanguage, NativeQueryDatabase,
};
use rune::{Cx, El, Env, Runtime};

use datazen_ui::components::ai::diagnosis_panel::{DiagnosisPanel, DiagnosisPanelState};
use datazen_ui::i18n::t;


struct Scene {
    panel: DiagnosisPanelState,
    dark: bool,
    context: Option<NativeQueryDiagnosisRequest>,
    diagnoses: Vec<NativeQueryDiagnosisRequest>,
    applied: Vec<String>,
    clears: u32,
    closes: u32,
    settings_opens: u32,
}

fn audit_input() -> Option<NativeQueryDiagnosisRequest> {
    NativeQueryDiagnosisRequest::for_failed_query(
        BuiltinLanguage::English,
        &NativeQueryDatabase {
            connection_id: "rpt".into(),
            database: "warehouse".into(),
        },
        "sqlserver",
        "SELECT unknown_col FROM report_lines WHERE stamp > '2026-01-01'",
        "column unknown_col does not exist",
    )
}

fn scene() -> Scene {
    Scene {
        panel: DiagnosisPanelState::new(),
        dark: false,
        context: audit_input(),
        diagnoses: Vec::new(),
        applied: Vec::new(),
        clears: 0,
        closes: 0,
        settings_opens: 0,
    }
}

fn view(s: &Scene, _cx: &mut Cx<Scene>) -> El {
    DiagnosisPanel::<Scene>::new(&s.panel, s.context.is_some())
        .on_diagnose(|s| {
            let request = s
                .context
                .clone()
                .expect("invalid contexts must not invoke the callback");
            s.diagnoses.push(request);
        })
        .on_apply_sql(|s, sql| s.applied.push(sql.to_owned()))
        .clear_diagnosis(|s| s.clears += 1)
        .on_close(|s| s.closes += 1)
        .on_open_settings(|s| s.settings_opens += 1)
        .build(s.dark)
}

fn runtime(s: Scene, size: (f32, f32)) -> Runtime<Scene> {
    let dark = s.dark;
    let mut rt = Runtime::new(
        s,
        view,
        size,
        Env {
            system_dark: dark,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

fn has<S>(rt: &Runtime<S>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn text_of<S>(rt: &Runtime<S>, key: &str) -> String {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text.clone())
        .unwrap_or_default()
}

fn rect_of<S>(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .map(|e| e.rect)
        .unwrap_or_else(|| panic!("{key} is laid out"))
}

fn element<S: 'static>(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key}: is laid out"))
}

fn land<S>(rt: &mut Runtime<S>, dt: f64) {
    rt.settle_all();
    rt.frame(dt);
}

fn click<S>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("{key} is laid out before click"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}


#[test]
fn every_rendered_state_carries_the_zh_cn_pack_verbatim() {
    let rt = runtime(scene(), (1440.0, 816.0));
    assert_eq!(text_of(&rt, "diagnosis-panel-title-text"), "AI 错误诊断");
    assert_eq!(text_of(&rt, "diagnosis-panel-idle"), "诊断");
    assert_eq!(
        element(&rt, "diagnosis-panel-diagnose").label.as_deref(),
        Some("诊断")
    );

    let mut in_flight = scene();
    in_flight.panel.is_diagnosing = true;
    let rt = runtime(in_flight, (1440.0, 816.0));
    assert_eq!(text_of(&rt, "diagnosis-panel-diagnosing-text"), "分析中…");

    let mut done = scene();
    done.panel.diagnosis = Some(DiagnosisResult {
        explanation: "别名下的列不存在".to_owned(),
        suggested_sql: Some("SELECT stamp FROM report_lines".to_owned()),
        changes: vec!["改用正确的列名".to_owned()],
    });
    let rt = runtime(done, (1440.0, 816.0));
    assert_eq!(
        text_of(&rt, "diagnosis-panel-explanation-label"),
        "错误原因"
    );
    assert_eq!(text_of(&rt, "diagnosis-panel-changes-label"), "修改说明");
    assert_eq!(
        text_of(&rt, "diagnosis-panel-suggested-label"),
        "修正后的 SQL"
    );
    assert_eq!(
        element(&rt, "diagnosis-panel-apply").label.as_deref(),
        Some("应用修正")
    );
}

#[test]
fn the_unconfigured_notice_carries_the_zh_cn_pack_verbatim() {
    let mut s = scene();
    s.panel.is_configured = false;
    let rt = runtime(s, (1440.0, 816.0));
    assert_eq!(
        text_of(&rt, "diagnosis-panel-unconfigured-text"),
        "请先在设置中配置 AI 服务"
    );
    assert_eq!(
        element(&rt, "diagnosis-panel-unconfigured-settings")
            .label
            .as_deref(),
        Some("前往配置")
    );
    assert_eq!(t("settings.ai.goToConfigure"), "前往配置");
}


#[test]
fn the_panel_walks_react_full_journey_in_one_runtime() {
    let mut rt = runtime(scene(), (1440.0, 816.0));

    assert!(rt.state.panel.should_auto_diagnose());
    assert!(has(&rt, "diagnosis-panel-diagnose"));

    rt.state.panel.is_diagnosing = true;
    land(&mut rt, 1.0 / 60.0);
    assert!(has(&rt, "diagnosis-panel-diagnosing"));
    assert!(!has(&rt, "diagnosis-panel-diagnose"));

    rt.state.panel.is_diagnosing = false;
    rt.state.panel.diagnosis_error = Some("网关超时".to_owned());
    land(&mut rt, 1.0 / 60.0);
    assert_eq!(text_of(&rt, "diagnosis-panel-error"), "网关超时");
    assert!(has(&rt, "diagnosis-panel-diagnose"));
    assert!(
        !rt.state.panel.should_auto_diagnose(),
        "the effect stays off after a failure"
    );

    click(&mut rt, "diagnosis-panel-diagnose");
    assert_eq!(rt.state.diagnoses.len(), 1);
    assert_eq!(rt.state.diagnoses[0].target.connection_id, "rpt");
    assert_eq!(rt.state.diagnoses[0].target.database, "warehouse");

    rt.state.panel.diagnosis_error = None;
    rt.state.panel.diagnosis = Some(DiagnosisResult {
        explanation: "别名下的列不存在".to_owned(),
        suggested_sql: Some("SELECT stamp FROM report_lines".to_owned()),
        changes: vec!["改用正确的列名".to_owned()],
    });
    land(&mut rt, 1.0 / 60.0);
    assert!(has(&rt, "diagnosis-panel-apply"));

    click(&mut rt, "diagnosis-panel-apply");
    assert_eq!(
        rt.state.applied,
        vec!["SELECT stamp FROM report_lines".to_owned()]
    );
    assert_eq!(rt.state.clears, 1);
    assert_eq!(rt.state.closes, 1);
    assert_eq!(
        rt.state.settings_opens, 0,
        "the journey never opens settings"
    );
}


#[test]
fn the_strip_is_full_width_with_react_paddings_in_both_palettes() {
    for dark in [false, true] {
        let mut s = scene();
        s.dark = dark;
        let size = (1200.0, 700.0);
        let rt = runtime(s, size);
        let root = rect_of(&rt, "diagnosis-panel");
        assert!((root[2] - size.0).abs() < 0.5, "w_full at dark={dark}");
        let header = rect_of(&rt, "diagnosis-panel-header");
        assert_eq!(
            header[3], 32.0,
            "py-1.5 + the 20pt small controls, dark={dark}"
        );

        let mut s = scene();
        s.dark = dark;
        s.panel.is_configured = false;
        let rt = runtime(s, size);
        let notice = rect_of(&rt, "diagnosis-panel-unconfigured");
        assert!((notice[2] - size.0).abs() < 0.5, "w_full at dark={dark}");
    }
}

#[test]
fn the_body_caps_at_200pt_under_a_long_result() {
    for dark in [false, true] {
        let mut s = scene();
        s.dark = dark;
        s.panel.diagnosis = Some(DiagnosisResult {
            explanation: "别名下的列不存在，且该报表行的筛选窗口跨过整年，返回的行数远超预期上限，数据库在解析阶段就放弃了该计划。".repeat(6),
            suggested_sql: Some("SELECT stamp, ledger_id, amount, currency, book FROM report_lines WHERE stamp > '2026-01-01' ORDER BY stamp".to_owned()),
            changes: vec![
                "改用正确的列名".to_owned(),
                "去掉重复的别名".to_owned(),
                "收窄筛选窗口".to_owned(),
                "在 stamp 上建索引".to_owned(),
            ],
        });
        let rt = runtime(s, (1200.0, 700.0));
        let body = rect_of(&rt, "diagnosis-panel-body");
        assert!(
            body[3] <= datazen_ui::components::ai::diagnosis_panel::BODY_MAX_HEIGHT,
            "max-h-[200px] caps the long result at {} (got {}), dark={dark}",
            datazen_ui::components::ai::diagnosis_panel::BODY_MAX_HEIGHT,
            body[3]
        );
        for index in 0..4 {
            assert!(has(&rt, &format!("diagnosis-panel-change-{index}")));
        }
    }
}

#[test]
fn the_error_card_wraps_within_the_strip() {
    for dark in [false, true] {
        let mut s = scene();
        s.dark = dark;
        s.panel.diagnosis_error = Some(
            "连接在执行期间被重置：上游网关在读取结果集的第 4096 行时关闭了通道，事务已回滚，请检查网络策略与空闲超时配置后再重试一次。".repeat(8),
        );
        let size = (640.0, 480.0);
        let rt = runtime(s, size);
        let card = rect_of(&rt, "diagnosis-panel-error");
        assert!(
            card[0] >= 0.0 && card[2] <= size.0,
            "the card stays inside the strip, dark={dark}"
        );
        let body = rect_of(&rt, "diagnosis-panel-body");
        assert!(
            body[3] <= datazen_ui::components::ai::diagnosis_panel::BODY_MAX_HEIGHT,
            "the cap holds, dark={dark}"
        );
    }
}


#[test]
fn a_request_is_its_own_clone_and_never_the_original_sql() {
    let request = NativeQueryDiagnosisRequest::for_failed_query(
        BuiltinLanguage::English,
        &NativeQueryDatabase {
            connection_id: "sec".into(),
            database: "prod".into(),
        },
        "postgresql",
        "SELECT ledger FROM secrets WHERE password = 'k-live-9f27'",
        "query failed: {\"apiKey\":\"k-live-9f27\"}",
    )
    .expect("the failed-query context is valid");
    assert!(
        request.clone() == request,
        "the request round-trips its own clone"
    );

    assert!(!request.sql.contains("k-live-9f27"));
    assert!(!request.error_message.contains("k-live-9f27"));
    assert!(request.sql.contains("[REDACTED]") || request.sql.contains("SELECT token"));
    assert!(
        request.error_message.contains("[REDACTED]")
            || request.error_message.contains("permission denied")
    );
}
