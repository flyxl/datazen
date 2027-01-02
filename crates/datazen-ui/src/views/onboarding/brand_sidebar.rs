
use crate::ui::prelude::*;
use rune::Color;

use crate::icons::{ICON_CONNECTIONS, ICON_DASHBOARDS, ICON_DOWNLOAD, ICON_SPARKLES};
use crate::ui::palette;

use super::onboarding_layout::chrome_text;
pub use super::onboarding_layout::{
    WIZARD_ASIDE_PX as ASIDE_PAD_X, WIZARD_FOOTER_HEIGHT as FOOTER_HEIGHT,
};

pub const ASIDE_WIDTH: f32 = 352.0;

pub fn version_label(version: &str) -> String {
    format!("v{version}")
}

pub struct BrandSidebar {
    version: String,
    width: Option<f32>,
}

impl Default for BrandSidebar {
    fn default() -> Self {
        Self::new()
    }
}

impl BrandSidebar {
    pub fn new() -> Self {
        Self {
            version: "…".to_owned(),
            width: None,
        }
    }

    crate::ui::setters! {
        pub version: impl Into<String> => Into::into;
        pub(crate) width: f32 => Some;
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let width = self.width.unwrap_or(ASIDE_WIDTH);
        let padding = if width < 240.0 { 16.0 } else { ASIDE_PAD_X };

        let features = [
            (
                &ICON_DOWNLOAD,
                "onboarding.sidebar.importTitle",
                "onboarding.sidebar.importDesc",
            ),
            (
                &ICON_SPARKLES,
                "onboarding.sidebar.aiTitle",
                "onboarding.sidebar.aiDesc",
            ),
            (
                &ICON_DASHBOARDS,
                "onboarding.sidebar.dashboardTitle",
                "onboarding.sidebar.dashboardDesc",
            ),
        ];

        col()
            .key("onboarding-sidebar")
            .w(width)
            .shrink()
            .h_full()
            .fill(k.c.surface_base)
            .radial_gradient(
                [0.0, 0.0],
                [width * 1.2, 504.0],
                &[
                    (0.0, palette::brand_sidebar_radial_tint()),
                    (0.55, Color::TRANSPARENT),
                ],
            )
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
            .px(padding)
            .pt(40.0)
            .child(
                crate::ui::layout::control_group("onboarding-sidebar-brand", 10.0)
                    .mb(38.0)
                    .child(icon(&ICON_CONNECTIONS, 21.0).color(k.c.text_accent))
                    .child(
                        text("DataZen".to_owned())
                            .key("onboarding-sidebar-brand-name")
                            .font(TextStyle::new(16.0, 700.0).tracking(-0.4).lh(24.0))
                            .color(k.c.text_base),
                    ),
            )
            .child(
                k.base_text(
                    t("onboarding.sidebar.heading").to_owned(),
                    TextStyle::new(26.0, 700.0).tracking(-0.65).lh(32.5),
                )
                .key("onboarding-sidebar-heading")
                .w_full()
                .wrap()
                .mb(12.0),
            )
            .child(
                text(t("onboarding.sidebar.desc").to_owned())
                    .key("onboarding-sidebar-desc")
                    .w_full()
                    .wrap()
                    .font(TextStyle::new(13.5, 400.0).lh(22.275))
                    .max_w(266.0)
                    .mb(34.0)
                    .color(k.c.text_muted),
            )
            .child(feature_list(&k, &features))
            .child(rune::el().key("onboarding-sidebar-spacer").grow(1.0))
            .child(
                row()
                    .key("onboarding-sidebar-foot")
                    .h(FOOTER_HEIGHT)
                    .shrink()
                    .center_y()
                    .child(
                        k.faint_text(version_label(&self.version), chrome_text())
                            .key("onboarding-version-label"),
                    ),
            )
    }
}

fn feature_list(k: &Kit, features: &[(&'static rune::Icon, &'static str, &'static str)]) -> El {
    let mut list = crate::ui::layout::full_column("onboarding-sidebar-features");
    for (index, (icon_id, title_key, desc_key)) in features.iter().enumerate() {
        list = list.child(feature_item(k, index, icon_id, title_key, desc_key));
    }
    list
}

fn feature_item(
    k: &Kit,
    index: usize,
    icon_id: &'static rune::Icon,
    title_key: &str,
    desc_key: &str,
) -> El {
    let first = index == 0;
    let mut item = row()
        .key(format!("onboarding-sidebar-feature-{index}"))
        .gap(12.0)
        .center_y()
        .py(12.0)
        .border_sides(
            [if first { 0.0 } else { 1.0 }, 0.0, 0.0, 0.0],
            k.c.border_base.alpha(0.7),
        );
    if first {
        item = item.pt(0.0);
    }
    item.child(
        rune::el()
            .key(format!("onboarding-sidebar-feature-{index}-icon"))
            .size(30.0, 30.0)
            .center()
            .radius(8.0)
            .fill(k.c.bg_accent.alpha(0.12))
            .border(1.0, k.c.bg_accent.alpha(0.16))
            .child(icon(icon_id, 15.0).color(k.c.text_accent)),
    )
    .child(
        col()
            .key(format!("onboarding-sidebar-feature-{index}-text"))
            .shrink()
            .min_w(0.0)
            .child(
                text(t(title_key).to_owned())
                    .key(format!("onboarding-sidebar-feature-{index}-title"))
                    .font(TextStyle::new(13.0, 600.0).tracking(-0.325).lh(19.5))
                    .color(k.c.text_base),
            )
            .child(
                text(t(desc_key).to_owned())
                    .key(format!("onboarding-sidebar-feature-{index}-desc"))
                    .font(TextStyle::new(12.0, 400.0).lh(19.5))
                    .mt(1.0)
                    .wrap()
                    .color(k.c.text_faint),
            ),
    )
}
