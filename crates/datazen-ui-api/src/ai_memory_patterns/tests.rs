use super::*;
use std::cell::RefCell;
use std::collections::VecDeque;

struct RecordingCommands {
    history_inputs: RefCell<Vec<QueryHistoryPageParams>>,
    extract_inputs: RefCell<Vec<AiMemoryExtractionInput>>,
    history_script: RefCell<VecDeque<Result<QueryHistoryPage, String>>>,
    extract_script: RefCell<VecDeque<Result<Vec<AiMemoryEntry>, String>>>,
    history_available: bool,
    extraction_available: bool,
}

impl RecordingCommands {
    fn new() -> Self {
        Self {
            history_inputs: RefCell::default(),
            extract_inputs: RefCell::default(),
            history_script: RefCell::default(),
            extract_script: RefCell::default(),
            history_available: true,
            extraction_available: true,
        }
    }
    fn without_history_surface() -> Self {
        Self {
            history_available: false,
            ..Self::new()
        }
    }
    fn without_extraction_surface() -> Self {
        Self {
            extraction_available: false,
            ..Self::new()
        }
    }
    fn script_history(&self, outcome: Result<QueryHistoryPage, String>) {
        self.history_script.borrow_mut().push_back(outcome);
    }
    fn script_extract(&self, outcome: Result<Vec<AiMemoryEntry>, String>) {
        self.extract_script.borrow_mut().push_back(outcome);
    }
    fn history_calls(&self) -> Vec<QueryHistoryPageParams> {
        self.history_inputs.borrow().clone()
    }
    fn extract_calls(&self) -> Vec<AiMemoryExtractionInput> {
        self.extract_inputs.borrow().clone()
    }
}

impl MemoryPatternCommands for RecordingCommands {
    fn history_available(&self) -> bool {
        self.history_available
    }
    fn extraction_available(&self) -> bool {
        self.extraction_available
    }
    fn get_query_history_page(
        &self,
        params: &QueryHistoryPageParams,
    ) -> Result<QueryHistoryPage, String> {
        self.history_inputs.borrow_mut().push(params.clone());
        self.history_script
            .borrow_mut()
            .pop_front()
            .unwrap_or_else(|| Ok(QueryHistoryPage::default()))
    }
    fn memory_extract_candidates(
        &self,
        input: &AiMemoryExtractionInput,
    ) -> Result<Vec<AiMemoryEntry>, String> {
        self.extract_inputs.borrow_mut().push(input.clone());
        self.extract_script
            .borrow_mut()
            .pop_front()
            .unwrap_or_else(|| Ok(Vec::new()))
    }
}

const NOW: f64 = 1_776_686_400_000.0;

const SINCE: &str = "2026-04-06T12:00:00.000Z";

const JOIN_SQL: &str = "SELECT * FROM orders o JOIN users u ON o.user_id = u.id";

fn entry(id: &str, sql: &str, success: bool) -> QueryHistoryEntry {
    QueryHistoryEntry {
        id: id.to_owned(),
        connection_id: "conn-1".to_owned(),
        database: "sales".to_owned(),
        schema: None,
        sql: sql.to_owned(),
        executed_at: "2026-04-19T12:00:00.000Z".to_owned(),
        execution_time_ms: 5,
        rows_affected: None,
        success,
        error_message: None,
    }
}

fn page(entries: Vec<QueryHistoryEntry>) -> QueryHistoryPage {
    QueryHistoryPage {
        total: entries.len() as u64,
        entries,
    }
}

fn input(sql: &str, auto_learn: bool) -> MemoryPatternExtractionInput {
    MemoryPatternExtractionInput {
        sql: sql.to_owned(),
        connection_id: Some("conn-1".to_owned()),
        database: Some("sales".to_owned()),
        auto_learn,
        now: Some(NOW),
    }
}


#[test]
fn does_nothing_when_the_extraction_switch_is_off() {
    let commands = RecordingCommands::new();
    let mut scheduler = MemoryPatternScheduler::default();
    extract_memory_patterns_if_needed(&commands, &mut scheduler, &input("SELECT 1", false));
    assert!(commands.history_calls().is_empty());
    assert!(commands.extract_calls().is_empty());
    extract_memory_patterns_if_needed(&commands, &mut scheduler, &input("\u{3000} \t", true));
    assert!(commands.history_calls().is_empty());
    assert!(commands.extract_calls().is_empty());
    assert!(matches!(
        scheduler.submit(input("SELECT 1", true)),
        SubmitDecision::Run { .. }
    ));
}

#[test]
fn feeds_recent_successful_history_and_the_current_sql_to_the_extractor() {
    let commands = RecordingCommands::new();
    commands.script_history(Ok(page(vec![
        entry("h1", JOIN_SQL, true),
        entry("h2", JOIN_SQL, true),
        entry("h3", JOIN_SQL, true),
        entry("failed", "SELECT broken", false),
    ])));
    commands.script_extract(Ok(Vec::new()));
    let mut scheduler = MemoryPatternScheduler::default();
    extract_memory_patterns_if_needed(&commands, &mut scheduler, &input(JOIN_SQL, true));

    assert_eq!(
        commands.history_calls(),
        vec![QueryHistoryPageParams {
            limit: 100,
            connection_id: Some("conn-1".to_owned()),
            database: Some("sales".to_owned()),
            since: Some(SINCE.to_owned()),
            order: HistorySort::Recent,
        }]
    );
    let sample = AiMemorySqlSample {
        sql: JOIN_SQL.to_owned(),
        observed_at: "2026-04-19T12:00:00.000Z".to_owned(),
    };
    assert_eq!(
        commands.extract_calls(),
        vec![AiMemoryExtractionInput {
            sql: JOIN_SQL.to_owned(),
            connection_id: Some("conn-1".to_owned()),
            database: Some("sales".to_owned()),
            history: Some(vec![sample.clone(), sample.clone(), sample]),
            window_days: Some(MEMORY_PATTERN_WINDOW_DAYS),
            min_occurrences: Some(MEMORY_PATTERN_MIN_OCCURRENCES),
            model_output_json: None,
        }]
    );
    let calls = commands.extract_calls();
    let history = calls[0]
        .history
        .as_ref()
        .expect("history rides the payload");
    assert!(
        history.len() as u64 + 1 >= MEMORY_PATTERN_MIN_OCCURRENCES,
        "the current SQL plus the samples must clear the occurrence bar"
    );
}

#[test]
fn swallows_history_and_extraction_failures() {
    let commands = RecordingCommands::new();
    let mut scheduler = MemoryPatternScheduler::default();
    commands.script_history(Err("history unavailable".to_owned()));
    extract_memory_patterns_if_needed(&commands, &mut scheduler, &input("SELECT 1", true));
    assert!(commands.extract_calls().is_empty());
    commands.script_extract(Err("extract unavailable".to_owned()));
    extract_memory_patterns_if_needed(&commands, &mut scheduler, &input("SELECT 2", true));
    assert_eq!(commands.extract_calls().len(), 1);
    assert!(matches!(
        scheduler.submit(input("SELECT 3", true)),
        SubmitDecision::Run { .. }
    ));
}

#[test]
fn coalesces_a_burst_and_reruns_once_with_the_newest_sql() {
    let commands = RecordingCommands::new();
    commands.script_history(Ok(page(Vec::new())));
    commands.script_history(Ok(page(Vec::new())));
    commands.script_extract(Ok(Vec::new()));
    commands.script_extract(Ok(Vec::new()));
    let mut scheduler = MemoryPatternScheduler::default();
    let first = scheduler.submit(input("SELECT first", true));
    let second = scheduler.submit(input("SELECT second", true));
    assert!(matches!(second, SubmitDecision::Coalesced));
    let (key, first_input) = match first {
        SubmitDecision::Run { key, input } => (key, input),
        decision => panic!("expected a started pass, got {decision:?}"),
    };
    let outcome = extract_once(&commands, &first_input);
    assert_eq!(commands.history_calls().len(), 1);
    let rerun = scheduler.finish(&key, outcome);
    assert_eq!(
        rerun.as_ref().map(|input| input.sql.as_str()),
        Some("SELECT second")
    );
    let outcome = extract_once(&commands, &rerun.expect("the rerun input"));
    assert_eq!(commands.history_calls().len(), 2);
    assert!(scheduler.finish(&key, outcome).is_none());
    assert_eq!(
        commands
            .extract_calls()
            .iter()
            .map(|input| input.sql.as_str())
            .collect::<Vec<_>>(),
        vec!["SELECT first", "SELECT second"]
    );
    assert_eq!(commands.extract_calls()[0].history, Some(Vec::new()));
}


#[test]
fn a_burst_of_three_coalesces_into_one_rerun_with_the_newest_input() {
    let commands = RecordingCommands::new();
    let mut scheduler = MemoryPatternScheduler::default();
    let first = scheduler.submit(input("SELECT first", true));
    assert!(matches!(
        scheduler.submit(input("SELECT second", true)),
        SubmitDecision::Coalesced
    ));
    assert!(matches!(
        scheduler.submit(input("SELECT third", true)),
        SubmitDecision::Coalesced
    ));
    let (key, first_input) = match first {
        SubmitDecision::Run { key, input } => (key, input),
        decision => panic!("expected a started pass, got {decision:?}"),
    };
    assert!(extract_once(&commands, &first_input).is_ok());
    let rerun = scheduler.finish(&key, Ok(())).expect("exactly one rerun");
    assert_eq!(rerun.sql, "SELECT third");
    assert!(extract_once(&commands, &rerun).is_ok());
    assert!(scheduler.finish(&key, Ok(())).is_none());
    assert_eq!(commands.history_calls().len(), 2);
}


#[test]
fn a_failed_pass_still_reruns_the_pending_input() {
    let commands = RecordingCommands::new();
    commands.script_history(Err("history unavailable".to_owned()));
    let mut scheduler = MemoryPatternScheduler::default();
    let first = scheduler.submit(input("SELECT first", true));
    assert!(matches!(
        scheduler.submit(input("SELECT second", true)),
        SubmitDecision::Coalesced
    ));
    let (key, first_input) = match first {
        SubmitDecision::Run { key, input } => (key, input),
        decision => panic!("expected a started pass, got {decision:?}"),
    };
    assert_eq!(
        extract_once(&commands, &first_input),
        Err("history unavailable".to_owned())
    );
    assert!(scheduler
        .finish(&key, Err("history unavailable".to_owned()))
        .is_some());
}


#[test]
fn missing_command_surfaces_never_reach_the_host() {
    for commands in [
        RecordingCommands::without_history_surface(),
        RecordingCommands::without_extraction_surface(),
    ] {
        let outcome = extract_once(
            &commands,
            &MemoryPatternExtractionInput {
                now: Some(f64::NAN),
                ..input("SELECT 1", true)
            },
        );
        assert_eq!(outcome, Ok(()));
        assert!(commands.history_calls().is_empty());
        assert!(commands.extract_calls().is_empty());
    }
}


#[test]
fn an_invalid_now_fails_the_pass_before_any_host_call() {
    let commands = RecordingCommands::new();
    for now in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e16, -1e16] {
        let outcome = extract_once(
            &commands,
            &MemoryPatternExtractionInput {
                now: Some(now),
                ..input("SELECT 1", true)
            },
        );
        assert_eq!(
            outcome,
            Err("invalid `now` for the pattern window".to_owned()),
            "now = {now}"
        );
        assert!(commands.history_calls().is_empty());
    }
    assert_eq!(since_iso(NOW).as_deref(), Some(SINCE));
    for now in [f64::NAN, f64::INFINITY, 1e16] {
        assert_eq!(since_iso(now), None, "now = {now}");
    }
}


#[test]
fn the_history_scope_rides_verbatim_and_the_extract_scope_rides_truthy() {
    let commands = RecordingCommands::new();
    let mut scheduler = MemoryPatternScheduler::default();
    extract_memory_patterns_if_needed(
        &commands,
        &mut scheduler,
        &MemoryPatternExtractionInput {
            sql: "  SELECT 1  ".to_owned(),
            connection_id: Some(String::new()),
            database: Some(" ".to_owned()),
            auto_learn: true,
            now: Some(NOW),
        },
    );
    assert_eq!(
        commands.history_calls(),
        vec![QueryHistoryPageParams {
            limit: 100,
            connection_id: Some(String::new()),
            database: Some(" ".to_owned()),
            since: Some(SINCE.to_owned()),
            order: HistorySort::Recent,
        }]
    );
    assert_eq!(
        commands.extract_calls(),
        vec![AiMemoryExtractionInput {
            sql: "  SELECT 1  ".to_owned(),
            connection_id: None,
            database: Some(" ".to_owned()),
            history: Some(Vec::new()),
            window_days: Some(MEMORY_PATTERN_WINDOW_DAYS),
            min_occurrences: Some(MEMORY_PATTERN_MIN_OCCURRENCES),
            model_output_json: None,
        }]
    );
    extract_memory_patterns_if_needed(
        &commands,
        &mut scheduler,
        &MemoryPatternExtractionInput {
            sql: "SELECT 2".to_owned(),
            connection_id: None,
            database: None,
            auto_learn: true,
            now: Some(NOW),
        },
    );
    assert_eq!(commands.history_calls().len(), 2);
    assert_eq!(commands.history_calls()[1].connection_id, None);
    assert_eq!(commands.history_calls()[1].database, None);
    assert_eq!(commands.extract_calls()[1].connection_id, None);
    assert_eq!(commands.extract_calls()[1].database, None);
}


#[test]
fn the_history_filter_keeps_only_successful_non_blank_statements_raw() {
    let commands = RecordingCommands::new();
    commands.script_history(Ok(page(vec![
        entry("padded", "  SELECT padded  ", true),
        entry("blank", "\t\n", true),
        entry("failed", "SELECT broken", false),
    ])));
    commands.script_extract(Ok(Vec::new()));
    let mut scheduler = MemoryPatternScheduler::default();
    extract_memory_patterns_if_needed(&commands, &mut scheduler, &input("SELECT 1", true));
    assert_eq!(
        commands.extract_calls()[0].history,
        Some(vec![AiMemorySqlSample {
            sql: "  SELECT padded  ".to_owned(),
            observed_at: "2026-04-19T12:00:00.000Z".to_owned(),
        }])
    );
}


#[test]
fn separate_scopes_do_not_share_an_in_flight_pass() {
    let commands = RecordingCommands::new();
    let mut scheduler = MemoryPatternScheduler::default();
    let first = scheduler.submit(input("SELECT first", true));
    let other = scheduler.submit(MemoryPatternExtractionInput {
        sql: "SELECT other".to_owned(),
        connection_id: Some("conn-2".to_owned()),
        database: Some("sales".to_owned()),
        auto_learn: true,
        now: Some(NOW),
    });
    assert!(matches!(other, SubmitDecision::Run { .. }));
    let (key, first_input) = match first {
        SubmitDecision::Run { key, input } => (key, input),
        decision => panic!("expected a started pass, got {decision:?}"),
    };
    assert!(extract_once(&commands, &first_input).is_ok());
    assert!(scheduler.finish(&key, Ok(())).is_none());
    assert!(matches!(
        scheduler.submit(input("SELECT third", true)),
        SubmitDecision::Run { .. }
    ));
}


#[test]
fn the_one_shot_joins_an_in_flight_scope_instead_of_duplicating_it() {
    let commands = RecordingCommands::new();
    let mut scheduler = MemoryPatternScheduler::default();
    let first = scheduler.submit(input("SELECT first", true));
    let (key, first_input) = match first {
        SubmitDecision::Run { key, input } => (key, input),
        decision => panic!("expected a started pass, got {decision:?}"),
    };
    extract_memory_patterns_if_needed(&commands, &mut scheduler, &input("SELECT joiner", true));
    assert!(commands.history_calls().is_empty());
    assert!(commands.extract_calls().is_empty());
    assert!(extract_once(&commands, &first_input).is_ok());
    let rerun = scheduler
        .finish(&key, Ok(()))
        .expect("the joined input reruns");
    assert_eq!(rerun.sql, "SELECT joiner");
}


#[test]
fn history_sort_keeps_the_react_literals() {
    let table = [
        (HistorySort::Recent, "recent"),
        (HistorySort::Oldest, "oldest"),
        (HistorySort::Slowest, "slowest"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
    }
    assert_eq!(HistorySort::default(), HistorySort::Recent);
}


#[test]
fn a_missing_now_falls_back_to_the_wall_clock() {
    let commands = RecordingCommands::new();
    let outcome = extract_once(
        &commands,
        &MemoryPatternExtractionInput {
            now: None,
            ..input("SELECT 1", true)
        },
    );
    assert_eq!(outcome, Ok(()));
    let calls = commands.history_calls();
    assert_eq!(calls.len(), 1);
    assert!(
        calls[0].since.is_some(),
        "the wall-clock fallback yields a valid window"
    );
}

#[test]
fn the_extraction_constants_are_the_react_literals() {
    assert_eq!(MEMORY_PATTERN_WINDOW_DAYS, 14);
    assert_eq!(MEMORY_PATTERN_MIN_OCCURRENCES, 3);
}
