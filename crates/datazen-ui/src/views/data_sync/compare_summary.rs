

use crate::ui::prelude::*;
use std::rc::Rc;

use crate::views::data_sync::mapping_view::CompareSummaryStats;

pub struct CompareSummary<S: 'static> {
    stats: CompareSummaryStats,
    copied: bool,
    on_copy_report: Option<Rc<dyn Fn(&mut S)>>,
    on_copy_report_tx: Option<Rc<dyn Fn(&mut S, &mut Tx)>>,
    on_explain_diff: Option<Rc<dyn Fn(&mut S)>>,
    explain_loading: bool,
}

impl<S: 'static> CompareSummary<S> {
    pub fn new(stats: CompareSummaryStats) -> Self {
        Self {
            stats,
            copied: false,
            on_copy_report: None,
            on_copy_report_tx: None,
            on_explain_diff: None,
            explain_loading: false,
        }
    }

    crate::ui::setters! {
        pub copied: bool;
        pub explain_loading: bool;
    }

    crate::ui::callbacks! {
        on_copy_report(&mut S);
        on_copy_report_tx(&mut S, &mut Tx);
        on_explain_diff(&mut S);
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let stats = &self.stats;

        let mut strip = crate::ui::layout::full_row("data-sync-summary")
            .items_center()
            .flex_wrap()
            .gaps(4.0, 16.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .fill(k.alpha(k.c.surface_weak, 0.3))
            .px(24.0)
            .pt(8.0)
            .pb(9.0)
            .child(
                text(t("sync.compareSummaryTitle").to_uppercase())
                    .key("data-sync-summary-title")
                    .font(TextStyle::new(12.0, 600.0).tracking(0.6).lh(16.0))
                    .color(k.c.text_muted),
            )
            .child(
                text(count_of("sync.summaryInserts", stats.inserts))
                    .key("data-sync-summary-inserts")
                    .font(crate::ui::typography::SMALL)
                    .color(k.c.text_accent),
            )
            .child(
                text(count_of("sync.summaryUpdates", stats.updates))
                    .key("data-sync-summary-updates")
                    .font(crate::ui::typography::SMALL)
                    .color(k.c.text_accent),
            )
            .child(
                text(count_of("sync.summaryDeletes", stats.deletes))
                    .key("data-sync-summary-deletes")
                    .font(crate::ui::typography::SMALL)
                    .color(k.c.danger.fg),
            )
            .child(
                text(count_of("sync.summaryUnchanged", stats.unchanged_tables))
                    .key("data-sync-summary-unchanged")
                    .font(crate::ui::typography::SMALL)
                    .color(k.c.text_muted),
            );
        strip.push_if(stats.incompatible > 0, || {
            text(count_of("sync.summaryIncompatible", stats.incompatible))
                .key("data-sync-summary-incompatible")
                .font(crate::ui::typography::SMALL)
                .color(k.c.warning.fg)
        });
        if self.on_copy_report.is_some()
            || self.on_copy_report_tx.is_some()
            || self.on_explain_diff.is_some()
        {
            let mut actions = row()
                .key("data-sync-summary-actions")
                .grow(1.0)
                .justify_end()
                .gap(8.0);
            if let Some(callback) = self.on_copy_report_tx.clone() {
                let label = if self.copied {
                    t("common.copied")
                } else {
                    t("sync.copyReport")
                };
                actions = actions.child(
                    Button::new(label)
                        .label_with(move |_, ink| {
                            styled_text(label, crate::ui::typography::SMALL_SEMIBOLD, ink)
                        })
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut S, tx: &mut Tx| callback(s, tx))
                        .build_keyed(&k, "data-sync-copy-report")
                        .h(28.0)
                        .px(8.0),
                );
            } else if let Some(callback) = self.on_copy_report.clone() {
                let label = if self.copied {
                    t("common.copied")
                } else {
                    t("sync.copyReport")
                };
                actions = actions.child(
                    Button::new(label)
                        .label_with(move |_, ink| {
                            styled_text(label, crate::ui::typography::SMALL_SEMIBOLD, ink)
                        })
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(move |s: &mut S| callback(s))
                        .build_keyed(&k, "data-sync-copy-report")
                        .h(28.0)
                        .px(8.0),
                );
            }
            if let Some(callback) = self.on_explain_diff.clone() {
                let label = t("sync.explainDiff");
                actions = actions.child(
                    Button::new(label)
                        .label_with(move |_, ink| {
                            styled_text(label, crate::ui::typography::SMALL_SEMIBOLD, ink)
                        })
                        .variant(ButtonVariant::Outline)
                        .control_size(ControlSize::Small)
                        .disabled(self.explain_loading)
                        .on_press(move |s: &mut S| callback(s))
                        .build_keyed(&k, "data-sync-explain-diff")
                        .h(28.0)
                        .px(9.0),
                );
            }
            strip = strip.child(actions);
        }
        strip
    }
}

fn count_of(key: &str, count: usize) -> String {
    t(key).replace("{count}", &count.to_string())
}
