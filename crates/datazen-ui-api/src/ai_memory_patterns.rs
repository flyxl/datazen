
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ai_types::{AiMemoryEntry, AiMemoryExtractionInput, AiMemorySqlSample};
use crate::connection_types::QueryHistoryEntry;
use crate::epoch_time::iso_from_epoch_ms;

pub const MEMORY_PATTERN_WINDOW_DAYS: u64 = 14;

pub const MEMORY_PATTERN_MIN_OCCURRENCES: u64 = 3;

const HISTORY_LIMIT: u64 = 100;

fn since_iso(now: f64) -> Option<String> {
    iso_from_epoch_ms(now - MEMORY_PATTERN_WINDOW_DAYS as f64 * 24.0 * 60.0 * 60.0 * 1000.0)
}

fn real_clock_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as f64)
        .unwrap_or(0.0)
}

pub trait MemoryPatternCommands {
    fn history_available(&self) -> bool;
    fn extraction_available(&self) -> bool;
    fn get_query_history_page(
        &self,
        params: &QueryHistoryPageParams,
    ) -> Result<QueryHistoryPage, String>;
    fn memory_extract_candidates(
        &self,
        input: &AiMemoryExtractionInput,
    ) -> Result<Vec<AiMemoryEntry>, String>;
}

wire_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum HistorySort {
        #[default]
        Recent => "recent",
        Oldest => "oldest",
        Slowest => "slowest",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryHistoryPageParams {
    pub limit: u64,
    pub connection_id: Option<String>,
    pub database: Option<String>,
    pub since: Option<String>,
    pub order: HistorySort,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueryHistoryPage {
    pub entries: Vec<QueryHistoryEntry>,
    pub total: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemoryPatternExtractionInput {
    pub sql: String,
    pub connection_id: Option<String>,
    pub database: Option<String>,
    pub auto_learn: bool,
    pub now: Option<f64>,
}

fn scope_key(input: &MemoryPatternExtractionInput) -> String {
    format!(
        "{}\u{0}{}",
        input.connection_id.as_deref().unwrap_or(""),
        input.database.as_deref().unwrap_or("")
    )
}

pub fn extract_once<B: MemoryPatternCommands>(
    commands: &B,
    input: &MemoryPatternExtractionInput,
) -> Result<(), String> {
    if !commands.history_available() || !commands.extraction_available() {
        return Ok(());
    }
    let now = input.now.unwrap_or_else(real_clock_ms);
    let since = since_iso(now).ok_or_else(|| "invalid `now` for the pattern window".to_owned())?;
    let page = commands.get_query_history_page(&QueryHistoryPageParams {
        limit: HISTORY_LIMIT,
        connection_id: input.connection_id.clone(),
        database: input.database.clone(),
        since: Some(since),
        order: HistorySort::Recent,
    })?;
    let history = page
        .entries
        .iter()
        .filter(|entry| entry.success && !entry.sql.trim().is_empty())
        .map(|entry| AiMemorySqlSample {
            sql: entry.sql.clone(),
            observed_at: entry.executed_at.clone(),
        })
        .collect::<Vec<_>>();
    commands.memory_extract_candidates(&AiMemoryExtractionInput {
        sql: input.sql.clone(),
        connection_id: input.connection_id.clone().filter(|id| !id.is_empty()),
        database: input
            .database
            .clone()
            .filter(|database| !database.is_empty()),
        history: Some(history),
        window_days: Some(MEMORY_PATTERN_WINDOW_DAYS),
        min_occurrences: Some(MEMORY_PATTERN_MIN_OCCURRENCES),
        model_output_json: None,
    })?;
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub enum SubmitDecision {
    Run {
        key: String,
        input: MemoryPatternExtractionInput,
    },
    Coalesced,
    Skipped,
}

#[derive(Debug, Default)]
pub struct MemoryPatternScheduler {
    in_flight: HashSet<String>,
    pending: HashMap<String, MemoryPatternExtractionInput>,
}

impl MemoryPatternScheduler {
    pub fn submit(&mut self, input: MemoryPatternExtractionInput) -> SubmitDecision {
        if !input.auto_learn || input.sql.trim().is_empty() {
            return SubmitDecision::Skipped;
        }
        let key = scope_key(&input);
        if self.in_flight.contains(&key) {
            self.pending.insert(key, input);
            return SubmitDecision::Coalesced;
        }
        self.in_flight.insert(key.clone());
        SubmitDecision::Run { key, input }
    }

    pub fn finish(
        &mut self,
        key: &str,
        _outcome: Result<(), String>,
    ) -> Option<MemoryPatternExtractionInput> {
        match self.pending.remove(key) {
            Some(queued) => Some(queued),
            None => {
                self.in_flight.remove(key);
                None
            }
        }
    }
}

pub fn extract_memory_patterns_if_needed<B: MemoryPatternCommands>(
    commands: &B,
    scheduler: &mut MemoryPatternScheduler,
    input: &MemoryPatternExtractionInput,
) {
    if let SubmitDecision::Run { key, input } = scheduler.submit(input.clone()) {
        let mut next = input;
        loop {
            let outcome = extract_once(commands, &next);
            match scheduler.finish(&key, outcome) {
                Some(queued) => next = queued,
                None => return,
            }
        }
    }
}

#[cfg(test)]
mod tests;
