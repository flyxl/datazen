//! Port of
//! `packages/frontend/src/components/migration/MigrationRunHistoryDialog.tsx`.
//!
//! The presentation builder receives the active tool's scoped history and
//! callbacks for opening, closing, selecting and, when supported, reconciliation.
//! # Key convention
//!
//! React `data-testid` becomes the element key:
//!
//! | React testid                       | key                                          |
//! |------------------------------------|----------------------------------------------|
//! | `migration-history-open`           | `migration-history-open`                     |
//! | `migration-run-history`            | `migration-run-history`                      |
//! | `migration-run-${id}`              | `migration-run-${id}`                        |
//! | `migration-run-detail`             | `migration-run-detail`                       |
//! | `migration-history-rollback-outcome` | `migration-history-rollback-outcome`       |
//! | `migration-run-reconcile`          | `migration-run-reconcile`                    |
//!
//! Rune has no `data-*` API, so `data-outcome` is mirrored as the element's
//! a11y `label` plus a hidden keyed marker for the warning class (the pattern
//! used by the neighbouring migration components).

use std::rc::Rc;

use rune::{col, row, text, El, Span};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::i18n::t;
use crate::icons;
use crate::support::formatters::format_last_connected;
use crate::ui::banner::{Banner, BannerElement, BannerVariant};
use crate::ui::dialog::{focused_enter, Dialog};
use crate::ui::kit::kit;
use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerVariant};

const DEFAULT_HISTORY_VIEWPORT_HEIGHT: f32 = 640.0;
const TRIGGER_KEY: &str = "migration-history-open";

pub use datazen_ui_api::native_transfer::MigrationOperation;

/// The subset of React `MigrationRunRecord` this dialog actually renders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationRunRecord {
    pub id: String,
    pub operation: MigrationOperation,
    pub status: String,
    pub outcome: String,
    pub phase: String,
    pub profile_id: Option<String>,
    pub profile_revision: Option<String>,
    pub started_at: String,
    pub selected_count: u64,
    pub committed_count: u64,
    pub failed_count: u64,
    pub conflict_count: u64,
    pub rollback_outcome: String,
    pub error_summary: Option<String>,
    pub confirmed_data_rows: Vec<Option<u64>>,
}

/// React `rollbackDisplay(run)`: only a known Transfer outcome is localized
/// and only `unknown` / `partiallyApplied` are warned; every other case keeps
/// the raw historical string verbatim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RollbackDisplay {
    pub label: String,
    pub uncertain: bool,
    pub localized: bool,
}

/// Port of React's `rollbackDisplay` closure.
pub fn rollback_display(run: &MigrationRunRecord) -> RollbackDisplay {
    if run.operation != MigrationOperation::DataTransfer {
        return RollbackDisplay {
            label: run.rollback_outcome.clone(),
            uncertain: false,
            localized: false,
        };
    }
    let known = [
        "notRequired",
        "notStarted",
        "rolledBack",
        "unknown",
        "partiallyApplied",
    ];
    if !known.contains(&run.rollback_outcome.as_str()) {
        return RollbackDisplay {
            label: run.rollback_outcome.clone(),
            uncertain: false,
            localized: false,
        };
    }
    let uncertain = matches!(
        run.rollback_outcome.as_str(),
        "unknown" | "partiallyApplied"
    );
    RollbackDisplay {
        label: t(&format!("transfer.historyOutcome.{}", run.rollback_outcome)).to_owned(),
        uncertain,
        localized: true,
    }
}

type Action<S> = Rc<dyn Fn(&mut S)>;
type SelectAction<S> = Rc<dyn Fn(&mut S, String)>;

/// Builder for the run-history trigger plus its dialog layer.
pub struct MigrationRunHistoryDialog<S: 'static> {
    operation: MigrationOperation,
    open: bool,
    open_epoch: u64,
    viewport_height: f32,
    loading: bool,
    reconciling: bool,
    error: Option<String>,
    items: Vec<MigrationRunRecord>,
    selected_id: Option<String>,
    on_open: Option<Action<S>>,
    on_close: Option<Action<S>>,
    on_select: Option<SelectAction<S>>,
    on_reconcile: Option<SelectAction<S>>,
}

impl<S: 'static> MigrationRunHistoryDialog<S> {
    pub fn new(operation: MigrationOperation) -> Self {
        Self {
            operation,
            open: false,
            open_epoch: 0,
            viewport_height: DEFAULT_HISTORY_VIEWPORT_HEIGHT,
            loading: false,
            reconciling: false,
            error: None,
            items: Vec::new(),
            selected_id: None,
            on_open: None,
            on_close: None,
            on_select: None,
            on_reconcile: None,
        }
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn open_epoch(mut self, epoch: u64) -> Self {
        self.open_epoch = epoch;
        self
    }

    pub(crate) fn viewport_height(mut self, height: f32) -> Self {
        self.viewport_height = height;
        self
    }

    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    pub(crate) fn reconciling(mut self, reconciling: bool) -> Self {
        self.reconciling = reconciling;
        self
    }

    pub fn error(mut self, error: Option<String>) -> Self {
        self.error = error;
        self
    }

    pub fn items(mut self, items: Vec<MigrationRunRecord>) -> Self {
        self.items = items;
        self
    }

    pub fn selected(mut self, id: Option<String>) -> Self {
        self.selected_id = id;
        self
    }

    pub fn on_open(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_open = Some(Rc::new(f));
        self
    }

    pub fn on_close(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_close = Some(Rc::new(f));
        self
    }

    pub fn on_select(mut self, f: impl Fn(&mut S, String) + 'static) -> Self {
        self.on_select = Some(Rc::new(f));
        self
    }

    /// Only meaningful for a Data Sync dialog; the host decides whether to
    /// accept. A refused reconciliation keeps the dialog open (React closes it
    /// only when `onReconcile` resolves true).
    pub fn on_reconcile(mut self, f: impl Fn(&mut S, String) + 'static) -> Self {
        self.on_reconcile = Some(Rc::new(f));
        self
    }

    /// Return the trigger followed by the dialog's layer elements. Callers push
    /// the layer to the root view as siblings (the same shape as `modal_layer`).
    pub fn build(self, dark: bool) -> Vec<El> {
        let k: &'static Kit = kit(dark);
        let mut out = Vec::new();

        // React: outlined secondary, h-6, px-2 with a Clock3 glyph.
        let label = t("migrationHistory.open");
        let mut trigger = Button::new(label)
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::Mini)
            .icon(&icons::ICON_CLOCK)
            .label_with(move |_, ink| {
                text(label)
                    .font(rune::TextStyle::new(12.0, 600.0).lh(16.0))
                    .color(ink)
            })
            .build(k)
            .h(24.0)
            .px(9.0)
            .radius(9.0)
            .key(TRIGGER_KEY);
        if let Some(on_open) = &self.on_open {
            let activated = Rc::clone(on_open);
            let clicked = Rc::clone(on_open);
            trigger = trigger.on_press_tx(move |state: &mut S, tx| {
                tx.focus(TRIGGER_KEY, tx.by_keys());
                clicked(state);
            });
            trigger = focused_enter(trigger, TRIGGER_KEY.into(), move |state, _| {
                activated(state)
            });
        }
        out.push(trigger);

        if !self.open {
            return out;
        }
        // Dialog::build mounts nothing without a dismissal policy; install a
        // no-op when the caller did not wire one.
        let close: Action<S> = self
            .on_close
            .clone()
            .unwrap_or_else(|| Rc::new(|_state: &mut S| {}));
        let close_action = close;
        let mut dialog = Dialog::new("migration-run-history-dialog", t("migrationHistory.title"))
            .open(true)
            .open_epoch(self.open_epoch)
            .fit()
            .body_max_height((self.viewport_height * 0.65 + 32.0).min(self.viewport_height * 0.70))
            .body_scrollbar::<S>("migration-run-history")
            .on_close_tx_with_focused_enter(move |state: &mut S, _| close_action(state))
            .child(self.body(k, dark));
        let mut panel_kit = k.clone();
        panel_kit.c.bg_base = crate::ui::theme::colors(dark).surface_alt;
        dialog.build(&panel_kit, &mut out);
        out
    }

    /// The scrollable list, mutual loading/error/empty states and the selected
    /// run's detail panel.
    fn body(&self, k: &'static Kit, dark: bool) -> El {
        let mut body = col().key("migration-run-history").w_full().min_w(0.0);

        if self.loading || self.reconciling {
            body = body.child(
                row()
                    .key("migration-run-loading")
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .padding(16.0)
                    .child(
                        Spinner::new("migration-run-loading-spinner")
                            .size(SpinnerSize::Lg)
                            .variant(SpinnerVariant::Ring)
                            .build(dark),
                    )
                    .child(
                        text(t("common.loading"))
                            .key("migration-run-loading-label")
                            .font(k.ty.text_small)
                            .color(k.c.text_muted),
                    ),
            );
        }

        if let Some(error) = &self.error {
            if let Some(banner) = Banner::new("migration-run-error", error.clone())
                .as_element(BannerElement::P)
                .build(k)
            {
                body = body.child(banner.padding(16.0));
            }
        }

        if !self.loading && self.error.is_none() && self.items.is_empty() {
            body = body.child(
                text(t("migrationHistory.empty"))
                    .key("migration-run-empty")
                    .font(k.ty.text_small)
                    .color(k.c.text_muted)
                    .padding(16.0)
                    .wrap(),
            );
        }

        let selected = self.items.iter().find(|run| {
            self.selected_id
                .as_deref()
                .is_some_and(|id| id == run.id.as_str())
        });
        for run in &self.items {
            body = body.child(self.row(run, k));
        }
        if let Some(run) = selected {
            body = body.child(self.detail(run, k));
        }
        body
    }

    /// One `migration-run-${id}` button: status/phase, locale timestamp and the
    /// committed/selected counts.
    fn row(&self, run: &MigrationRunRecord, k: &'static Kit) -> El {
        let row_key = format!("migration-run-{}", run.id);
        let mut row_el = row()
            .key(row_key.clone())
            .w_full()
            .min_w(0.0)
            .gap(12.0)
            .padding(12.0)
            .items_start()
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .hover(k.c.hover);
        if let Some(on_select) = &self.on_select {
            let id = run.id.clone();
            let action = on_select.clone();
            let clicked_id = id.clone();
            let clicked = Rc::clone(on_select);
            row_el = row_el
                .role("button")
                .focusable(true)
                .focus_highlight(k.c.hover)
                .on_press(move |state: &mut S| clicked(state, clicked_id.clone()));
            row_el = focused_enter(row_el, row_key, move |state, _| action(state, id.clone()));
        }
        row_el = row_el.child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(0.0)
                .child(
                    text(format!("{} · {}", run.status, run.phase))
                        .key(format!("migration-run-status-{}", run.id))
                        .font(k.ty.text_small.lh(16.0))
                        .color(k.c.text_base)
                        .spans(vec![Span::new(0, run.status.len()).weight(700.0)])
                        .wrap(),
                )
                .child(
                    text(format_last_connected(Some(&run.started_at)))
                        .key(format!("migration-run-time-{}", run.id))
                        .font(k.ty.text_small.lh(16.0))
                        .color(k.c.text_muted),
                ),
        );
        row_el.child(
            text(format!("{}/{}", run.committed_count, run.selected_count))
                .key(format!("migration-run-count-{}", run.id))
                .font(k.ty.text_small)
                .color(k.c.text_base),
        )
    }

    /// The selected run's detail card, including the Transfer rollback display
    /// and the Data Sync "unknown" reconciliation affordance.
    fn detail(&self, run: &MigrationRunRecord, k: &'static Kit) -> El {
        let display = rollback_display(run);
        let mut detail = col()
            .key("migration-run-detail")
            .min_w(0.0)
            .gap(0.0)
            .mx(12.0)
            .my(12.0)
            .radius(4.0)
            .border(1.0, k.c.border_base)
            .fill(k.c.layer_02)
            .padding(12.0)
            .child(
                text(format!(
                    "{}: {}",
                    t("migrationHistory.outcome"),
                    run.outcome
                ))
                .key("migration-run-detail-outcome")
                .font(k.ty.text_small.lh(16.0))
                .color(k.c.text_base)
                .wrap(),
            )
            .child(
                text(format!(
                    "{}: {} / {} / {}",
                    t("migrationHistory.counts"),
                    run.committed_count,
                    run.failed_count,
                    run.conflict_count
                ))
                .key("migration-run-detail-counts")
                .font(k.ty.text_small.lh(16.0))
                .color(k.c.text_base)
                .wrap(),
            );

        detail = detail.children(run.confirmed_data_rows.iter().enumerate().filter_map(
            |(index, rows)| {
                rows.map(|rows| {
                    text(format!(
                        "#{} · {}: {rows}",
                        index + 1,
                        t("migration.verdict.committedRows")
                    ))
                    .key(format!("migration-run-data-boundary-{}", index + 1))
                    .font(k.ty.text_small.lh(16.0))
                    .color(k.c.text_base)
                    .wrap()
                })
            },
        ));
        detail = detail.child(self.rollback(k, run, &display));

        if let Some(profile) = &run.profile_id {
            detail = detail.child(
                text(format!(
                    "{}: {} @ {}",
                    t("migrationHistory.profile"),
                    profile,
                    run.profile_revision.as_deref().unwrap_or("")
                ))
                .key("migration-run-detail-profile")
                .font(k.ty.text_small)
                .color(k.c.text_base)
                .wrap(),
            );
        }
        if let Some(summary) = &run.error_summary {
            if let Some(banner) = Banner::new("migration-run-detail-error", summary.clone())
                .variant(BannerVariant::Plain)
                .build(k)
            {
                detail = detail.child(banner.mt(8.0));
            }
        }

        let can_reconcile = self.operation == MigrationOperation::DataSync
            && run.outcome == "unknown"
            && self.on_reconcile.is_some();
        if can_reconcile {
            detail = detail.child(
                col()
                    .gap(8.0)
                    .mt(12.0)
                    .pt(12.0)
                    .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
                    .child(
                        text(t("migrationHistory.syncUnknownHint"))
                            .key("migration-run-detail-sync-unknown-hint")
                            .font(k.ty.text_small.lh(16.0))
                            .color(k.c.text_muted)
                            .wrap(),
                    )
                    .child(row().child(self.reconcile_button(k, run))),
            );
        }
        detail
    }

    fn rollback(&self, k: &'static Kit, run: &MigrationRunRecord, display: &RollbackDisplay) -> El {
        let mut wrap = row()
            .key("migration-history-rollback-outcome")
            .w_full()
            .min_w(0.0)
            .gap(0.0)
            .center_y()
            // Rune has no data-* API; `label` mirrors data-outcome.
            .label(run.rollback_outcome.clone());
        wrap = wrap.child(
            text(format!("{}: ", t("migrationHistory.rollback")))
                .font(k.ty.text_small.lh(16.0))
                .color(k.c.text_base),
        );
        wrap = wrap.child(
            text(display.label.clone())
                .key("migration-history-rollback-label")
                .font(k.ty.text_small.lh(16.0))
                .color(if display.uncertain {
                    k.c.warning.fg
                } else {
                    k.c.text_base
                })
                .wrap(),
        );
        // Hidden marker carries the React warning-class branch observably.
        wrap.child(
            row()
                .key(format!(
                    "migration-history-rollback-attrs-{}-{}",
                    run.rollback_outcome, display.uncertain
                ))
                .size(0.0, 0.0)
                .absolute(0.0, 0.0)
                .a11y_hidden(),
        )
    }

    fn reconcile_button(&self, k: &'static Kit, run: &MigrationRunRecord) -> El {
        let mut primary = k.clone();
        primary.c.bg_icon_button_contrast = k.c.bg_accent;
        primary.c.submit_highlight = k.c.bg_accent.alpha(0.0);
        let label = t("migrationHistory.syncReconcile");
        let mut button = Button::new(label)
            .variant(ButtonVariant::Submit)
            .control_size(ControlSize::Small)
            .disabled(self.reconciling)
            .label_with(move |_, ink| {
                text(label)
                    .font(k.ty.text_small.lh(16.0))
                    .spans(vec![Span::new(0, label.len()).weight(600.0)])
                    .color(ink)
            })
            .build(&primary)
            .h(28.0)
            .px(8.0)
            .radius(9.0)
            .key("migration-run-reconcile");
        if let Some(on_reconcile) = self.on_reconcile.as_ref().filter(|_| !self.reconciling) {
            let id = run.id.clone();
            let action = on_reconcile.clone();
            let clicked_id = id.clone();
            let clicked = Rc::clone(on_reconcile);
            button = button.on_press(move |state: &mut S| clicked(state, clicked_id.clone()));
            button = focused_enter(button, "migration-run-reconcile".into(), move |state, _| {
                action(state, id.clone());
            });
        }
        button
    }
}
