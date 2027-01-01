use super::types::{TrendAxisOptions, TrendTimeAxis};

pub const HISTORY_WINDOW_MS: i64 = 3_600_000;
pub const HISTORY_MAX: usize = 720;
pub const DEFAULT_MIN_WINDOW_MS: i64 = 60_000;
pub const DEFAULT_REFRESH_PERIOD_MS: i64 = 5_000;
pub const TICK_STEP_CANDIDATES_MS: [i64; 11] = [
    1_000, 5_000, 10_000, 30_000, 60_000, 120_000, 300_000, 600_000, 900_000, 1_800_000, 3_600_000,
];

pub fn desired_tick_count(window_ms: i64) -> i64 {
    let w = window_ms.max(0);
    let min_window = DEFAULT_MIN_WINDOW_MS as f64;
    let max_window = HISTORY_WINDOW_MS as f64;
    let dense = 10.0;
    let sparse = 4.0;
    let t = ((w as f64 - min_window) / (max_window - min_window)).clamp(0.0, 1.0);
    (dense + (sparse - dense) * t).round() as i64
}

pub fn pick_tick_step(window_ms: i64) -> i64 {
    let target = (window_ms.max(0) as f64) / (desired_tick_count(window_ms) as f64);
    for step in TICK_STEP_CANDIDATES_MS {
        if (step as f64) >= target {
            return step;
        }
    }
    TICK_STEP_CANDIDATES_MS
        .last()
        .copied()
        .unwrap_or(HISTORY_WINDOW_MS)
}

pub fn compute_trend_time_axis(
    data_earliest: i64,
    last_sample: i64,
    opts: &TrendAxisOptions,
) -> TrendTimeAxis {
    let min_window = opts.min_window_ms.unwrap_or(DEFAULT_MIN_WINDOW_MS);
    let max_window = opts.max_window_ms.unwrap_or(HISTORY_WINDOW_MS);
    let span = last_sample - data_earliest;
    let window = span.clamp(min_window, max_window);
    let left = last_sample - window;
    let right = last_sample;

    let step = pick_tick_step(window);
    let first = ((left as f64) / (step as f64)).ceil() as i64 * step;
    let mut ticks = Vec::new();
    let mut t = first;
    while t <= right {
        ticks.push(t);
        t += step;
    }
    TrendTimeAxis {
        domain: (left, right),
        ticks,
    }
}

pub fn align_timestamp(now: i64, period_ms: i64) -> i64 {
    if period_ms <= 0 {
        return now;
    }
    ((now as f64) / (period_ms as f64)).round() as i64 * period_ms
}

#[cfg(test)]
mod tests;
