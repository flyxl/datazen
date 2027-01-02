
use crate::ui::prelude::*;
use rune::Align;

use crate::ui::banner::Banner;
use crate::ui::dialog::Dialog;
use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColumnStatsStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    Error,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum StatsValue {
    #[default]
    Null,
    Text(String),
    Number(f64),
    Bool(bool),
}

impl StatsValue {
    pub fn format(&self) -> String {
        match self {
            Self::Null => "—".to_owned(),
            Self::Text(value) if value.is_empty() => "''".to_owned(),
            Self::Text(value) => value.clone(),
            Self::Number(value) => format!("{value}"),
            Self::Bool(value) => value.to_string(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColumnStats {
    pub row_count: Option<i64>,
    pub non_null_count: Option<i64>,
    pub null_count: Option<i64>,
    pub distinct_count: Option<i64>,
    pub min: StatsValue,
    pub max: StatsValue,
    pub avg: StatsValue,
    pub supports_avg: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColumnStatsState {
    pub status: ColumnStatsStatus,
    pub column: Option<String>,
    pub stats: Option<ColumnStats>,
    pub error: Option<String>,
}

type CloseHook = Box<dyn FnOnce(Dialog) -> Dialog>;

pub struct ColumnStatsDialog<'a> {
    key: &'a str,
    state: &'a ColumnStatsState,
    close: Option<CloseHook>,
}

impl<'a> ColumnStatsDialog<'a> {
    pub fn new(key: &'a str, state: &'a ColumnStatsState) -> Self {
        Self {
            key,
            state,
            close: None,
        }
    }

    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        self.close = Some(Box::new(move |dialog| dialog.on_close(f.clone())));
        self
    }

    pub(crate) fn on_close_tx<S: 'static>(
        mut self,
        epoch: u64,
        f: impl Fn(&mut S, &mut Tx) + Clone + 'static,
    ) -> Self {
        self.close = Some(Box::new(move |dialog| {
            dialog.open_epoch(epoch).on_close_tx_with_focused_enter(f)
        }));
        self
    }

    fn title(&self) -> String {
        match self.state.column.as_deref() {
            Some(column) if !column.is_empty() => {
                format!("{} — {column}", t("columnStats.title"))
            }
            _ => t("columnStats.title").to_owned(),
        }
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        let mut k = kit(dark).clone();
        k.c.bg_base = k.c.layer_02;
        let mut dialog = Dialog::new(self.key, self.title())
            .open(self.state.status != ColumnStatsStatus::Idle)
            .fit()
            .header_pad((20.0, 18.0))
            .body_max_height(448.0);
        let children = self.body(&k, dark);
        if let Some(close) = self.close {
            dialog = close(dialog);
        }
        for child in children {
            dialog = dialog.child(child);
        }
        dialog.build(&k, layer);
    }

    fn body(&self, k: &Kit, dark: bool) -> Vec<El> {
        match self.state.status {
            ColumnStatsStatus::Idle => Vec::new(),
            ColumnStatsStatus::Loading => vec![self.loading_row(dark)],
            ColumnStatsStatus::Error => self.error_banner(k).into_iter().collect(),
            ColumnStatsStatus::Ready => vec![self.stats_block(k)],
        }
    }

    fn loading_row(&self, dark: bool) -> El {
        let key = self.key;
        layout::full_row(format!("{key}-status"))
            .py(24.0)
            .items_center()
            .child(
                Spinner::new(format!("{key}-spinner"))
                    .size(SpinnerSize::Sm)
                    .tone(SpinnerTone::Muted)
                    .label(t("columnStats.loading"))
                    .build(dark),
            )
    }

    fn error_banner(&self, k: &Kit) -> Option<El> {
        let message = self
            .state
            .error
            .clone()
            .unwrap_or_else(|| t("columnStats.error").to_owned());
        Banner::new(format!("{}-error", self.key), message).build(k)
    }

    fn stats_block(&self, k: &Kit) -> El {
        let key = self.key;
        let Some(stats) = self.state.stats.as_ref() else {
            return layout::full_column(format!("{key}-empty")).min_w(288.0);
        };

        let rows = stats_rows(stats);
        let mut block = layout::full_column(format!("{key}-stats"))
            .min_w(288.0)
            .children(rows.iter().enumerate().map(|(index, (label, value))| {
                self.stat_row(k, index, label, value, index + 1 == rows.len())
            }));
        block.push_if(!stats.supports_avg, || {
            crate::ui::typography::faint_caption(k, t("columnStats.avgUnsupported"))
                .key(format!("{key}-avg-note"))
                .pt(8.0)
        });
        block
    }

    fn stat_row(&self, k: &Kit, index: usize, label: &str, value: &str, last: bool) -> El {
        let key = self.key;
        let mut line = row()
            .key(format!("{key}-row-{index}"))
            .role("row")
            .w_full()
            .gap(24.0)
            .items_center()
            .justify_between()
            .py(6.0)
            .child(
                k.faint_text(
                    label.to_owned(),
                    TextStyle {
                        size: 14.0,
                        ..k.ty.text_small
                    }
                    .lh(20.0),
                )
                .key(format!("{key}-cell-{index}-label"))
                .role("term"),
            )
            .child(
                k.base_text(
                    value.to_owned(),
                    TextStyle {
                        size: 14.0,
                        ..k.ty.mono
                    }
                    .lh(20.0),
                )
                .key(format!("{key}-cell-{index}-value"))
                .role("definition")
                .align(Align::End)
                .shrink()
                .max_w(384.0)
                .truncate()
                .help_when_truncated(value.to_owned()),
            );
        if !last {
            line = line
                .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_muted.alpha(0.6))
                .border_layout();
        }
        line
    }
}

fn stats_rows(stats: &ColumnStats) -> Vec<(String, String)> {
    let mut rows = vec![
        (
            t("columnStats.rows").to_owned(),
            count_text(stats.row_count),
        ),
        (
            t("columnStats.nonNull").to_owned(),
            count_text(stats.non_null_count),
        ),
        (
            t("columnStats.nulls").to_owned(),
            count_text(stats.null_count),
        ),
        (
            t("columnStats.distinct").to_owned(),
            count_text(stats.distinct_count),
        ),
        (t("columnStats.min").to_owned(), stats.min.format()),
        (t("columnStats.max").to_owned(), stats.max.format()),
    ];
    if stats.supports_avg {
        rows.push((t("columnStats.avg").to_owned(), stats.avg.format()));
    }
    rows
}

fn count_text(count: Option<i64>) -> String {
    count.map(format_count).unwrap_or_else(|| "—".to_owned())
}

fn format_count(count: i64) -> String {
    let digits = count.unsigned_abs().to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    if count < 0 {
        grouped.insert(0, '-');
    }
    grouped
}
