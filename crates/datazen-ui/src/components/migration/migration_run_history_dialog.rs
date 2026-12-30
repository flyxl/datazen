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

use crate::ui::button;
use crate::ui::typography;
use crate::ui::typography::{styled_text, KitText};
use std::rc::Rc;

use rune::{col, row, text, El, Span};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::i18n::t;
use crate::icons;
use crate::support::formatters::format_last_connected;
use crate::ui::banner::{Banner, BannerElement, BannerVariant};
use crate::ui::dialog::{focused_enter, Dialog};
use crate::ui::kit::{kit, KitBorder};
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
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for MigrationRunHistoryDialog<S> {
        on_open(&mut S);
        on_close(&mut S);
        on_select(&mut S, String);
        /// Only meaningful for a Data Sync dialog; the host decides whether to
        /// accept. A refused reconciliation keeps the dialog open (React closes it
        /// only when `onReconcile` resolves true).
        on_reconcile(&mut S, String);
    }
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
            callbacks: Default::default(),
        }
    }

    crate::ui::setters! {
        pub open: bool;
        pub open_epoch: u64;
        pub loading: bool;
        pub error: Option<String>;
        pub items: Vec<MigrationRunRecord>;
        pub(crate) viewport_height: f32;
        pub(crate) reconciling: bool;
    }

    pub fn selected(mut self, id: Option<String>) -> Self {
        self.selected_id = id;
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
            .label_with(move |_, ink| styled_text(label, typography::SMALL_SEMIBOLD, ink))
            .build(k)
            .h(24.0)
            .px(9.0)
            .key(TRIGGER_KEY);
        if let Some(on_open) = &self.callbacks.on_open {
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
            .callbacks
            .on_close
            .clone()
            .unwrap_or_else(|| Rc::new(|_state: &mut S| {}));
        let close_action = close;
        let dialog = Dialog::new("migration-run-history-dialog", t("migrationHistory.title"))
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
        let mut body = crate::ui::layout::flexible_column("migration-run-history");

        if self.loading || self.reconciling {
            body = body.child(
                crate::ui::layout::aligned_row("migration-run-loading", 8.0)
                    .padding(16.0)
                    .child(
                        Spinner::new("migration-run-loading-spinner")
                            .size(SpinnerSize::Lg)
                            .variant(SpinnerVariant::Ring)
                            .build(dark),
                    )
                    .child(
                        typography::secondary(k, t("common.loading"))
                            .key("migration-run-loading-label"),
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
                typography::secondary(k, t("migrationHistory.empty"))
                    .key("migration-run-empty")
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
        let mut row_el = crate::ui::layout::flexible_row(row_key.clone())
            .gap(12.0)
            .padding(12.0)
            .items_start()
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .hover(k.c.hover);
        if let Some(on_select) = &self.callbacks.on_select {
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
                    k.base_text(
                        format!("{} · {}", run.status, run.phase),
                        k.ty.text_small.lh(16.0),
                    )
                    .key(format!("migration-run-status-{}", run.id))
                    .spans(vec![Span::new(0, run.status.len()).weight(700.0)])
                    .wrap(),
                )
                .child(
                    k.muted_text(
                        format_last_connected(Some(&run.started_at)),
                        k.ty.text_small.lh(16.0),
                    )
                    .key(format!("migration-run-time-{}", run.id)),
                ),
        );
        row_el.child(
            typography::body(k, format!("{}/{}", run.committed_count, run.selected_count))
                .key(format!("migration-run-count-{}", run.id)),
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
            .framed(k, 4.0, k.c.layer_02)
            .padding(12.0)
            .child(
                k.base_text(
                    format!("{}: {}", t("migrationHistory.outcome"), run.outcome),
                    k.ty.text_small.lh(16.0),
                )
                .key("migration-run-detail-outcome")
                .wrap(),
            )
            .child(
                k.base_text(
                    format!(
                        "{}: {} / {} / {}",
                        t("migrationHistory.counts"),
                        run.committed_count,
                        run.failed_count,
                        run.conflict_count
                    ),
                    k.ty.text_small.lh(16.0),
                )
                .key("migration-run-detail-counts")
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
                typography::body(
                    k,
                    format!(
                        "{}: {} @ {}",
                        t("migrationHistory.profile"),
                        profile,
                        run.profile_revision.as_deref().unwrap_or("")
                    ),
                )
                .key("migration-run-detail-profile")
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
            && self.callbacks.on_reconcile.is_some();
        if can_reconcile {
            detail = detail.child(
                col()
                    .gap(8.0)
                    .mt(12.0)
                    .pt(12.0)
                    .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
                    .child(
                        k.muted_text(
                            t("migrationHistory.syncUnknownHint"),
                            k.ty.text_small.lh(16.0),
                        )
                        .key("migration-run-detail-sync-unknown-hint")
                        .wrap(),
                    )
                    .child(row().child(self.reconcile_button(k, run))),
            );
        }
        detail
    }

    fn rollback(&self, k: &'static Kit, run: &MigrationRunRecord, display: &RollbackDisplay) -> El {
        let mut wrap =
            crate::ui::layout::flexible_aligned_row("migration-history-rollback-outcome", 0.0)
                // Rune has no data-* API; `label` mirrors data-outcome.
                .label(run.rollback_outcome.clone());
        wrap = wrap.child(k.base_text(
            format!("{}: ", t("migrationHistory.rollback")),
            k.ty.text_small.lh(16.0),
        ));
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
        let primary = crate::ui::kit::accent_submit(k);
        let label = t("migrationHistory.syncReconcile");
        let mut button = button::small(label, ButtonVariant::Submit)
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
            .key("migration-run-reconcile");
        if let Some(on_reconcile) = self
            .callbacks
            .on_reconcile
            .as_ref()
            .filter(|_| !self.reconciling)
        {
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
