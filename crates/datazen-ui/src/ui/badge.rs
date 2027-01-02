
use crate::ui::layout::Flexible;
use rune::{row, text, El, TextStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BadgeTone {
    #[default]
    Neutral,
    Success,
    Warning,
    Danger,
    Accent,
}

pub struct Badge {
    key: String,
    label: String,
    tone: BadgeTone,
    pad: Option<(f32, f32)>,
    font: Option<TextStyle>,
}

impl Badge {
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            tone: BadgeTone::Neutral,
            pad: None,
            font: None,
        }
    }

    crate::ui::setters! {
        pub tone: BadgeTone;
    }

    pub fn pad(mut self, px: f32, py: f32) -> Self {
        self.pad = Some((px, py));
        self
    }

    crate::ui::setters! {
        pub font: TextStyle => Some;
    }

    pub fn build(self, dark: bool) -> El {
        let k = crate::ui::kit::kit(dark);
        let (fill, fg, border) = match self.tone {
            BadgeTone::Neutral => (k.c.layer_02, k.c.text_muted, k.c.border_base),
            BadgeTone::Success => (
                k.alpha(k.c.success.fg, 0.12),
                k.c.success.fg,
                k.alpha(k.c.success.fg, 0.25),
            ),
            BadgeTone::Warning => (
                k.alpha(k.c.warning.fg, 0.12),
                k.c.warning.fg,
                k.alpha(k.c.warning.fg, 0.25),
            ),
            BadgeTone::Danger => (
                k.alpha(k.c.danger.fg, 0.12),
                k.c.danger.fg,
                k.alpha(k.c.danger.fg, 0.25),
            ),
            BadgeTone::Accent => (
                k.alpha(k.c.bg_accent, 0.12),
                k.c.bg_accent,
                k.alpha(k.c.bg_accent, 0.25),
            ),
        };

        let key = self.key;
        let (px, py) = self.pad.unwrap_or((8.0, 2.0));
        let font = self.font.unwrap_or(k.ty.small_medium);
        row()
            .key(key.clone())
            .role("status")
            .label(self.label.clone())
            .center_y()
            .shrink()
            .min_w(0.0)
            .px(px)
            .py(py)
            .radius(9.0)
            .fill(fill)
            .border(1.0, border)
            .child(
                text(self.label)
                    .key(format!("{key}-text"))
                    .font(font)
                    .color(fg)
                    .flex_width()
                    .truncate()
                    .a11y_hidden(),
            )
    }
}
