

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::Shadow;

use crate::icons::{ICON_ARROW_RIGHT, ICON_DOWNLOAD, ICON_FLASK_CONICAL, ICON_PLUS};
use crate::ui::palette;
use crate::views::onboarding::onboarding_wizard::{Entry, ImportApp};

type ActionFn<S> = Rc<dyn Fn(&mut S) + 'static>;

pub const STEP_MAX_W: f32 = 640.0;

const SUBTITLE_MAX_W: f32 = 440.0;

pub fn import_app_label(app: ImportApp) -> &'static str {
    match app {
        ImportApp::Dbx => "DBX",
        ImportApp::Navicat => "Navicat",
        ImportApp::Datagrip => "DataGrip",
        ImportApp::Dbeaver => "DBeaver",
        ImportApp::Tableplus => "TablePlus",
    }
}

pub struct WelcomeStep<S: 'static> {
    detected_app: Option<ImportApp>,
    selected_entry: Entry,
    on_import: Option<ActionFn<S>>,
    on_manual: Option<ActionFn<S>>,
    on_sample: Option<ActionFn<S>>,
}

impl<S: 'static> WelcomeStep<S> {
    pub fn new(selected_entry: Entry) -> Self {
        Self {
            detected_app: None,
            selected_entry,
            on_import: None,
            on_manual: None,
            on_sample: None,
        }
    }

    crate::ui::setters! {
        pub detected_app: ImportApp => Some;
        pub selected_entry: Entry;
    }

    crate::ui::callbacks! {
        on_import(&mut S);
        on_manual(&mut S);
        on_sample(&mut S);
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);

        col()
            .key("onboarding-step-s0")
            .w_full()
            .max_w(STEP_MAX_W)
            .child(
                text(t("onboarding.s0.title").to_owned())
                    .key("onboarding-step-s0-title")
                    .font(TextStyle::new(25.0, 700.0).tracking(-0.625).lh(31.25))
                    .mb(10.0)
                    .color(k.c.text_base),
            )
            .child(
                text(t("onboarding.s0.subtitle").to_owned())
                    .key("onboarding-step-s0-subtitle")
                    .font(TextStyle::new(13.5, 400.0).lh(22.275))
                    .min_w(0.0)
                    .max_w(SUBTITLE_MAX_W)
                    .wrap()
                    .mb(28.0)
                    .color(k.c.text_muted),
            )
            .child(
                crate::ui::layout::stack("onboarding-step-s0-cards", 12.0)
                    .child(entry_card(
                        &k,
                        dark,
                        CardChrome::Import {
                            selected: self.selected_entry == Entry::Import,
                        },
                        "onboarding-entry-import",
                        &ICON_DOWNLOAD,
                        "onboarding.s0.importCard",
                        "onboarding.s0.importCardDesc",
                        Some(fastest_pill(&k, dark)),
                        self.detected_app,
                        self.on_import,
                    ))
                    .child(entry_card(
                        &k,
                        dark,
                        CardChrome::Plain,
                        "onboarding-entry-manual",
                        &ICON_PLUS,
                        "onboarding.s0.manualCard",
                        "onboarding.s0.manualCardDesc",
                        None,
                        None,
                        self.on_manual,
                    ))
                    .child(entry_card(
                        &k,
                        dark,
                        CardChrome::Plain,
                        "onboarding-entry-sample",
                        &ICON_FLASK_CONICAL,
                        "onboarding.s0.sampleCard",
                        "onboarding.s0.sampleCardDesc",
                        None,
                        None,
                        self.on_sample,
                    )),
            )
    }
}

enum CardChrome {
    Import { selected: bool },
    Plain,
}

fn entry_card<S: 'static>(
    k: &Kit,
    dark: bool,
    chrome: CardChrome,
    testid: &'static str,
    icon_id: &'static rune::Icon,
    title_key: &str,
    desc_key: &str,
    badge: Option<El>,
    detected: Option<ImportApp>,
    on_press: Option<ActionFn<S>>,
) -> El {
    let (border_color, ring_alpha, hover_fill) = match chrome {
        CardChrome::Import { selected: true } => (
            k.c.bg_accent.alpha(0.55),
            0.10,
            palette::welcome_card_hover(dark),
        ),
        CardChrome::Import { selected: false } => (
            k.c.bg_accent.alpha(0.45),
            0.06,
            palette::welcome_card_hover(dark),
        ),
        CardChrome::Plain => (k.c.border_base, 0.0, k.c.surface_raised),
    };

    let mut text_col = col()
        .key(format!("{testid}-text"))
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(t(title_key).to_owned())
                .key(format!("{testid}-title"))
                .font(TextStyle::new(14.5, 600.0).tracking(-0.3625).lh(21.75))
                .color(k.c.text_base),
        )
        .child(
            text(t(desc_key).to_owned())
                .key(format!("{testid}-desc"))
                .font(TextStyle::new(12.5, 400.0).lh(20.3125))
                .mt(2.0)
                .color(k.c.text_muted),
        );
    if let Some(app) = detected {
        text_col = text_col.child(
            text(t("onboarding.s0.importDetectedApp").replace("{app}", import_app_label(app)))
                .key("onboarding-detected-app")
                .font(TextStyle::new(8.625, 400.0).mono())
                .mt(2.0)
                .color(k.c.success.fg),
        );
    }

    let mut card = row()
        .key(testid)
        .w_full()
        .center_y()
        .gap(16.0)
        .min_h(82.0)
        .radius(12.0)
        .border(1.0, border_color)
        .px(20.0)
        .py(18.0)
        .hover(hover_fill)
        .role("button")
        .focusable(true)
        .child(
            rune::el()
                .key(format!("{testid}-well"))
                .size(40.0, 40.0)
                .center()
                .radius(11.0)
                .fill(k.c.bg_accent.alpha(0.12))
                .border(1.0, k.c.bg_accent.alpha(0.18))
                .child(icon(icon_id, 19.0).color(k.c.text_accent)),
        )
        .child(text_col);
    if dark {
        let (top, bottom) = palette::welcome_card_gradient();
        card = card.gradient(top, bottom);
    } else {
        card = card.fill(k.c.surface_base);
    }
    if ring_alpha > 0.0 {
        card = card.box_shadow(Shadow {
            spread: 3.0,
            color: k.c.bg_accent.alpha(ring_alpha),
            inset: false,
            ..Shadow::default()
        });
    }
    card.extend_children(badge);
    card = card.child(
        icon(&ICON_ARROW_RIGHT, 16.0)
            .key(format!("{testid}-arrow"))
            .shrink()
            .color(k.c.text_muted),
    );
    card = card.on_optional_press(&on_press);
    card
}

fn fastest_pill(k: &Kit, dark: bool) -> El {
    row()
        .key("onboarding-entry-import-badge")
        .shrink()
        .radius(999.0)
        .fill(k.c.bg_accent)
        .px(10.0)
        .pt(4.0)
        .pb(2.0)
        .center()
        .child(
            text(t("onboarding.s0.importFastest").to_uppercase())
                .key("onboarding-entry-import-badge-label")
                .font(TextStyle::new(10.0, 700.0).tracking(0.5).lh(15.0))
                .color(if dark {
                    rune::color::hex("#04121b").unwrap_or(rune::Color::BLACK)
                } else {
                    rune::Color::WHITE
                }),
        )
}
