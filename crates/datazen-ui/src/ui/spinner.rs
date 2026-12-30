//! Spinner: the one loading indicator.
//!
//! Ported from `packages/ui/src/Spinner.tsx`. React uses CSS `animate-spin`;
//! this rune implementation renders a **static** indicator (no app frame clock,
//! no `Tx::wake_after`) to keep the base deterministic and dependency-light.
//! Motion parity can be layered later with a renderer-owned loop if needed.
//!
//! ## Key convention
//!
//! | part        | key               |
//! |-------------|-------------------|
//! | root        | `<key>`           |
//! | indicator   | `<key>-indicator` |
//! | label text  | `<key>-label`     |
//!
//! Without a `label`, the root is decorative (`a11y_hidden`). With a `label`,
//! the root is `role="progressbar"` and carries the accessible label/text.
// Loading views share this base; deterministic snapshots intentionally do not
// run an animation clock.

use crate::icons::{ICON_LOADER2, ICON_RING_ARC};
use rune::{el, icon, row, El};

/// Visual size. Three tiers as required by acceptance, plus the `2xl`
/// tier real call sites use (h-6 = 24px, T149's objects step).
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

/// Color tone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SpinnerTone {
    #[default]
    Current,
    Accent,
    Muted,
}

/// Glyph stroke icon or ring-like arc.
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
        /// Standalone/loading announcement label. When set, root is `role="progressbar"` with text.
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
            // Decorative: hidden from accessibility tree.
            el().key(key.clone())
                .size(px, px)
                .center()
                .a11y_hidden()
                .child(indicator.a11y_hidden())
        }
    }
}
