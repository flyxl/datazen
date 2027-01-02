

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::{rich, Align, Shadow, Span};

use crate::icons::{ICON_CIRCLE_CHECK, ICON_DONE_CHECK};
use crate::views::onboarding::onboarding_wizard::Entry;
#[allow(unused_imports)]
pub use crate::views::onboarding::wizard_state::{
    connection_summary, imported_count, ConnectionSummary,
};

use super::import_step::ImportSummary;

type ActionFn<S> = Rc<dyn Fn(&mut S) + 'static>;

const SUBTITLE_MAX_W: f32 = 360.0;

const SUMMARY_MAX_W: f32 = 480.0;
const DONE_COLUMN_W: f32 = 412.0;

fn strip_b_tags(raw: &str) -> (String, Vec<std::ops::Range<usize>>) {
    let mut plain = String::new();
    let mut bold = Vec::new();
    let mut rest = raw;
    while let Some(open) = rest.find("<b>") {
        let after = &rest[open + 3..];
        let Some(close) = after.find("</b>") else {
            plain.push_str(rest);
            return (plain, bold);
        };
        let start = plain.len() + open;
        plain.push_str(&rest[..open]);
        plain.push_str(&after[..close]);
        bold.push(start..start + close);
        rest = &after[close + 4..];
    }
    plain.push_str(rest);
    (plain, bold)
}

pub struct DoneStep<S: 'static> {
    entry: Entry,
    import_result: Option<ImportSummary>,
    connection_name: Option<String>,
    ai_label: Option<String>,
    ai_configured: bool,
    on_open: Option<ActionFn<S>>,
}

impl<S: 'static> DoneStep<S> {
    pub fn new() -> Self {
        DoneStep {
            entry: Entry::Manual,
            import_result: None,
            connection_name: None,
            ai_label: None,
            ai_configured: false,
            on_open: None,
        }
    }

    crate::ui::setters! {
        pub entry: Entry;
        pub ai_configured: bool;
        pub import_result: ImportSummary => Some;
        pub connection_name: impl Into<String> => Into::into => Some;
        pub ai_label: impl Into<String> => Into::into => Some;
    }

    crate::ui::callbacks! {
        on_open(&mut S);
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let summary = connection_summary(
            self.entry,
            self.import_result.as_ref(),
            self.connection_name.as_deref(),
        );

        let conn_value = match &summary {
            ConnectionSummary::Imported {
                imported,
                overwritten,
                source,
            } => {
                if *imported > 0 {
                    t("onboarding.s3.importedValue")
                        .replace("{count}", &imported.to_string())
                        .replace("{source}", source)
                } else {
                    t("onboarding.s3.updatedValue")
                        .replace("{count}", &overwritten.to_string())
                        .replace("{source}", source)
                }
            }
            ConnectionSummary::Connection { name } => name.clone(),
            ConnectionSummary::None => t("onboarding.s3.notConfigured").to_owned(),
        };

        let ai_value = match (&self.ai_label, self.ai_configured) {
            (Some(label), true) => label.clone(),
            _ => t("onboarding.s3.aiNotConfigured").to_owned(),
        };

        let mut root = col()
            .key("onboarding-step-s3")
            .w_full()
            .max_w(DONE_COLUMN_W)
            .items_center()
            .gap(24.0)
            .py(32.0)
            .child(
                rune::el()
                    .key("onboarding-step-s3-check")
                    .size(64.0, 64.0)
                    .center()
                    .radius(999.0)
                    .border(1.0, k.c.success.fg.alpha(0.30))
                    .fill(k.c.success.fg.alpha(0.10))
                    .box_shadow(Shadow {
                        spread: 8.0,
                        color: k.c.success.fg.alpha(0.04),
                        inset: false,
                        ..Shadow::default()
                    })
                    .child(icon(&ICON_DONE_CHECK, 28.0).color(k.c.success.fg)),
            )
            .child(
                col()
                    .key("onboarding-step-s3-heading")
                    .items_center()
                    .child(
                        text(t("onboarding.s3.title").to_owned())
                            .key("onboarding-step-s3-title")
                            .font(TextStyle::new(25.0, 700.0).tracking(-0.625).lh(31.25))
                            .mb(10.0)
                            .color(k.c.text_base),
                    )
                    .child(
                        text(t("onboarding.s3.subtitle").to_owned())
                            .key("onboarding-step-s3-subtitle")
                            .font(TextStyle::new(13.5, 400.0).lh(22.275))
                            .min_w(0.0)
                            .max_w(SUBTITLE_MAX_W)
                            .wrap()
                            .align(Align::Center)
                            .color(k.c.text_muted),
                    ),
            )
            .child(
                crate::ui::layout::full_column("onboarding-step-s3-summary")
                    .max_w(SUMMARY_MAX_W)
                    .radius(k.radius.lg)
                    .clip_rounded(k.radius.lg)
                    .border(1.0, k.c.border_base)
                    .fill(k.c.surface_base)
                    .child(summary_row(
                        &k,
                        t("onboarding.s3.connLabel"),
                        &conn_value,
                        matches!(summary, ConnectionSummary::None),
                        false,
                        "onboarding-summary-connection",
                    ))
                    .child(summary_row(
                        &k,
                        t("onboarding.s3.aiLabel"),
                        &ai_value,
                        !self.ai_configured,
                        false,
                        "onboarding-summary-ai",
                    ))
                    .child(summary_row(
                        &k,
                        t("onboarding.s3.storageLabel"),
                        t("onboarding.s3.storageValue"),
                        false,
                        true,
                        "onboarding-summary-storage",
                    )),
            );

        root.push_if(self.entry == Entry::Sample, || next_hint(&k));

        let mut open = Button::new(t("onboarding.s3.openBtn").to_owned())
            .variant(ButtonVariant::Submit)
            .control_size(ControlSize::ExtraLarge);
        open = open.on_optional_press(&self.on_open);
        root.child(open.build_keyed(
            &crate::views::onboarding::onboarding_layout::primary_kit(k),
            "onboard-open-datazen",
        ))
    }
}

impl<S: 'static> Default for DoneStep<S> {
    fn default() -> Self {
        Self::new()
    }
}

fn summary_row(
    k: &Kit,
    label: &str,
    value: &str,
    skipped: bool,
    last: bool,
    testid: &'static str,
) -> El {
    let mut row = row()
        .key(testid)
        .w_full()
        .min_h(if last { 43.0 } else { 44.0 })
        .center_y()
        .gap(12.0)
        .px(18.0)
        .py(12.0)
        .child(
            icon(&ICON_CIRCLE_CHECK, 15.0)
                .key(format!("{testid}-check"))
                .shrink()
                .color(if skipped {
                    k.c.text_muted
                } else {
                    k.c.success.fg
                }),
        )
        .child(
            text(label.to_owned())
                .key(format!("{testid}-label"))
                .w(112.0)
                .shrink()
                .font(TextStyle::new(12.5, 400.0).lh(18.75))
                .color(k.c.text_muted),
        )
        .child(
            text(value.to_owned())
                .key(format!("{testid}-value"))
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .font(TextStyle::new(12.0, 400.0).lh(18.0).mono())
                .color(k.c.text_base),
        );
    if !last {
        row = row.border_sides(
            [0.0, 0.0, 0.75, 0.0],
            k.c.border_base.alpha(0.65),
        );
    }
    row
}

fn next_hint(k: &Kit) -> El {
    let raw = format!("💡 {}", t("onboarding.s3.nextHint"));
    let (plain, bold) = strip_b_tags(&raw);
    let spans: Vec<Span> = bold
        .into_iter()
        .map(|range| Span::new(range.start, range.end).weight(700.0))
        .collect();
    rich(plain, spans)
        .key("onboarding-step-s3-hint")
        .font(TextStyle::new(13.0, 400.0).tracking(-0.2).lh(19.5))
        .wrap()
        .align(Align::Center)
        .color(k.c.text_accent)
}
