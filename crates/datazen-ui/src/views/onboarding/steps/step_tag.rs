
use crate::ui::prelude::*;

fn tag_text_style() -> TextStyle {
    TextStyle::new(11.0, 600.0).tracking(0.55).lh(16.5)
}

pub fn step_tag(k: &Kit, label: &str) -> El {
    row()
        .key("onboarding-step-tag")
        .mb(16.0)
        .gap(8.0)
        .center_y()
        .child(
            row()
                .key("onboarding-step-tag-pill")
                .min_h(27.0)
                .shrink()
                .radius(999.0)
                .px(10.0)
                .py(4.0)
                .center_y()
                .fill(k.c.bg_accent.alpha(0.12))
                .border(1.0, k.c.bg_accent.alpha(0.20))
                .child(
                    k.accent_text(label.to_uppercase(), tag_text_style()),
                ),
        )
}
