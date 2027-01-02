
use crate::icons::{ICON_LOADER2, ICON_RING_ARC};
use rune::{el, icon, row, El};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SpinnerSize {
    Sm,
    #[default]
    Md,
    Lg,
    Xxl,
}

impl SpinnerSize {
    fn px(self) -> f32 {
        match self {
            Self::Sm => 12.0,
            Self::Md => 16.0,
            Self::Lg => 20.0,
            Self::Xxl => 24.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SpinnerTone {
    #[default]
    Current,
    Accent,
    Muted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SpinnerVariant {
    #[default]
    Icon,
    Ring,
}

pub struct Spinner {
    key: String,
    size: SpinnerSize,
    tone: SpinnerTone,
    variant: SpinnerVariant,
    label: Option<String>,
}

impl Spinner {
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            size: SpinnerSize::Md,
            tone: SpinnerTone::Current,
            variant: SpinnerVariant::Icon,
            label: None,
        }
    }

    crate::ui::setters! {
        pub size: SpinnerSize;
        pub tone: SpinnerTone;
        pub variant: SpinnerVariant;
        pub label: impl Into<String> => Into::into => Some;
    }

    pub fn build(self, dark: bool) -> El {
        let k = crate::ui::kit::kit(dark);
        let px = self.size.px();
        let color = match self.tone {
            SpinnerTone::Current => k.c.text_base,
            SpinnerTone::Accent => k.c.bg_accent,
            SpinnerTone::Muted => k.c.text_muted,
        };
        let key = self.key;

        let indicator = match self.variant {
            SpinnerVariant::Icon => icon(&ICON_LOADER2, px)
                .key(format!("{key}-indicator"))
                .color(color),
            SpinnerVariant::Ring => icon(&ICON_RING_ARC, px)
                .key(format!("{key}-indicator"))
                .color(color),
        };

        if let Some(label) = self.label {
            row()
                .key(key.clone())
                .role("progressbar")
                .label(label.clone())
                .center()
                .gap(6.0)
                .child(indicator.a11y_hidden())
                .child(crate::ui::typography::caption(k, label).key(format!("{key}-label")))
        } else {
            el().key(key.clone())
                .size(px, px)
                .center()
                .a11y_hidden()
                .child(indicator.a11y_hidden())
        }
    }
}
