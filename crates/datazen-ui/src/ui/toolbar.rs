//! Toolbar primitives: a button and a shell row.
//!
//! `ToolbarButton` wraps `rune-kit`'s `Button`/`IconButton` (ghost/variant
//! visuals, focus, disabled opacity) instead of re-implementing button chrome.
//! `ToolbarShell` is a simple horizontal container.
//!
//! ## Key convention
//!
//! | part            | key               |
//! |-----------------|-------------------|
//! | ToolbarButton   | `<key>`           |
//! | ToolbarShell    | `<key>`           |
//! | Shell leading   | `<key>-leading`   |
//! | Shell trailing  | `<key>-trailing`  |

use crate::ui::button::KeyedButton;
use crate::ui::layout;
use crate::ui::layout::Flexible;
use rune::{row, El, Icon};
use rune_kit::{ButtonVariant, ControlSize, IconButton, IconButtonVariant};

/// Smaller controls embedded inside a form row.
pub(crate) fn small_action(key: impl Into<String>, theme: rune::tok::Theme) -> El {
    row()
        .key(key.into())
        .h(20.0)
        .px(6.0)
        .center_y()
        .radius(crate::ui::BUTTON_RADIUS)
        .fill(theme.control_off)
        .hover(theme.press)
}

pub(crate) fn form_error(key: &str, error: &str, theme: rune::tok::Theme) -> El {
    layout::full_row(key)
        .h(24.0)
        .px(8.0)
        .center_y()
        .radius(6.0)
        .fill(theme.control_off)
        .child(crate::ui::typography::secondary_label(
            theme,
            error.to_owned(),
        ))
}

/// Compact actions on the legacy raised surface need contrast with their resting fill.
pub(crate) fn compact_action(key: impl Into<String>, theme: rune::tok::Theme) -> El {
    compact_button(key)
        .fill(theme.control_off)
        .hover(theme.press)
}

/// Compact button geometry without a theme-specific background or handlers.
pub(crate) fn compact_button(key: impl Into<String>) -> El {
    row()
        .key(key.into())
        .h(24.0)
        .px(8.0)
        .center_y()
        .radius(crate::ui::BUTTON_RADIUS)
}

/// Toolbar button variants aligned to React's ToolbarButton where meaningful.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ToolbarButtonVariant {
    #[default]
    Ghost,
    Primary,
    Secondary,
    Danger,
    Run,
}

/// A toolbar action button. Icon+label or icon-only, backed by rune-kit button primitives.
pub struct ToolbarButton<S: 'static> {
    key: String,
    label: String,
    icon: Option<&'static Icon>,
    variant: ToolbarButtonVariant,
    compact: bool,
    icon_only: bool,
    disabled: bool,
    on_press: Option<Box<dyn Fn(&mut S) + 'static>>,
}

impl<S: 'static> ToolbarButton<S> {
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            icon: None,
            variant: ToolbarButtonVariant::Ghost,
            compact: false,
            icon_only: false,
            disabled: false,
            on_press: None,
        }
    }

    crate::ui::setters! {
        pub icon: &'static Icon => Some;
        pub variant: ToolbarButtonVariant;
        pub compact: bool;
        pub icon_only: bool;
        pub disabled: bool;
    }

    pub fn on_press(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_press = Some(Box::new(f));
        self
    }

    pub fn build(self, dark: bool) -> El {
        let k = crate::ui::kit::kit(dark);
        let tip = self.label.clone();
        let use_icon_button = self.icon.is_some() && (self.icon_only || self.compact);
        if use_icon_button {
            if let Some(i) = self.icon {
                let mut b = IconButton::new(i)
                    .variant(match self.variant {
                        ToolbarButtonVariant::Ghost | ToolbarButtonVariant::Secondary => {
                            IconButtonVariant::Ghost
                        }
                        ToolbarButtonVariant::Primary | ToolbarButtonVariant::Run => {
                            IconButtonVariant::Neutral
                        }
                        ToolbarButtonVariant::Danger => IconButtonVariant::Neutral,
                    })
                    .control_size(ControlSize::Regular)
                    .label(tip.clone())
                    .help(tip);
                if self.disabled {
                    b = b.disabled(true);
                }
                if let Some(f) = self.on_press {
                    b = b.on_press(f);
                }
                return b.build_keyed(k, self.key);
            }
        }
        let mut b = crate::ui::button::regular(
            self.label.clone(),
            match self.variant {
                ToolbarButtonVariant::Ghost | ToolbarButtonVariant::Secondary => {
                    ButtonVariant::Ghost
                }
                ToolbarButtonVariant::Primary | ToolbarButtonVariant::Run => {
                    ButtonVariant::Contrast
                }
                ToolbarButtonVariant::Danger => ButtonVariant::Danger,
            },
        )
        .help(tip);
        if let Some(i) = self.icon {
            b = b.icon(i);
        }
        if self.disabled {
            b = b.disabled(true);
        }
        if let Some(f) = self.on_press {
            b = b.on_press(f);
        }
        b.build_keyed(k, self.key)
    }
}

/// Horizontal toolbar container with optional leading/trailing groups.
pub struct ToolbarShell {
    key: String,
    leading: Vec<El>,
    trailing: Vec<El>,
    children: Vec<El>,
}

impl ToolbarShell {
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            leading: Vec::new(),
            trailing: Vec::new(),
            children: Vec::new(),
        }
    }

    crate::ui::setters! {
        pub leading: Vec<El>;
        pub trailing: Vec<El>;
        pub children: Vec<El>;
    }

    pub fn build(self, dark: bool) -> El {
        let k = crate::ui::kit::kit(dark);
        let mut bar = layout::flexible_row(self.key.clone())
            .items_center()
            .gap(8.0)
            .px(12.0)
            .py(4.0)
            .fill(k.c.layer_01)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .border_layout()
            .scroll(rune::ScrollSpec::default());

        if !self.leading.is_empty() {
            let mut lead = layout::control_group(format!("{}-leading", self.key), 8.0).shrink();
            for c in self.leading {
                lead = lead.child(c);
            }
            bar = bar.child(lead);
        }
        for c in self.children {
            bar = bar.child(c);
        }
        if !self.trailing.is_empty() {
            let mut trail = layout::control_group(format!("{}-trailing", self.key), 8.0)
                .flex_width()
                .justify_end();
            for c in self.trailing {
                trail = trail.child(c);
            }
            bar = bar.child(trail);
        }
        bar
    }
}
