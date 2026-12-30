//! Text roles shared by the native and web views. These constructors only
//! choose the font and ink. The view still owns layout, keys and interaction.
use rune::{text, tok, Color, El, TextStyle};
use rune_kit::Kit;

/// An explicit text style for views that supply their own palette.
pub(crate) fn styled_text(content: impl Into<String>, font: TextStyle, ink: Color) -> El {
    text(content.into()).font(font).color(ink)
}

// The compact 12/16 and regular 14/20 scales have explicit line heights.
// Kit roles below still take their metrics from the active theme.
pub(crate) const SMALL: TextStyle = TextStyle::new(12.0, 400.0).lh(16.0);
pub(crate) const SMALL_MEDIUM: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0);
pub(crate) const SMALL_SEMIBOLD: TextStyle = TextStyle::new(12.0, 600.0).lh(16.0);
pub(crate) const BODY: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0);
pub(crate) const BODY_MEDIUM: TextStyle = TextStyle::new(14.0, 500.0).lh(20.0);
pub(crate) const BODY_SEMIBOLD: TextStyle = TextStyle::new(14.0, 600.0).lh(20.0);

pub(crate) fn caption(kit: &Kit, content: impl Into<String>) -> El {
    kit.muted_text(content, kit.ty.text_xsmall)
}

pub(crate) fn secondary(kit: &Kit, content: impl Into<String>) -> El {
    kit.muted_text(content, kit.ty.text_small)
}

pub(crate) fn body(kit: &Kit, content: impl Into<String>) -> El {
    kit.base_text(content, kit.ty.text_small)
}

pub(crate) fn compact(kit: &Kit, content: impl Into<String>) -> El {
    kit.base_text(content, kit.ty.text_xsmall)
}

// Shell labels follow Rune's theme.
pub(crate) fn label(theme: tok::Theme, content: impl Into<String>) -> El {
    styled_text(content, tok::type_::LABEL, theme.text)
}

pub(crate) fn secondary_label(theme: tok::Theme, content: impl Into<String>) -> El {
    styled_text(content, tok::type_::LABEL, theme.text_secondary)
}

pub(crate) fn faint_caption(kit: &Kit, content: impl Into<String>) -> El {
    kit.faint_text(content, kit.ty.text_xsmall)
}

pub(crate) fn accent_caption(kit: &Kit, content: impl Into<String>) -> El {
    kit.accent_text(content, kit.ty.text_xsmall)
}

pub(crate) fn error_caption(kit: &Kit, content: impl Into<String>) -> El {
    kit.error_text(content, kit.ty.text_xsmall)
}

pub(crate) fn warning_caption(kit: &Kit, content: impl Into<String>) -> El {
    kit.warning_text(content, kit.ty.text_xsmall)
}

pub(crate) fn strong_caption(kit: &Kit, content: impl Into<String>) -> El {
    kit.base_text(content, kit.ty.text_xsmall_medium)
}

pub(crate) fn code(kit: &Kit, content: impl Into<String>) -> El {
    kit.base_text(content, kit.ty.mono)
}

pub(crate) fn muted_code(kit: &Kit, content: impl Into<String>) -> El {
    kit.muted_text(content, kit.ty.mono)
}

pub(crate) fn title(theme: tok::Theme, content: impl Into<String>) -> El {
    styled_text(content, tok::type_::TITLE, theme.text)
}

/// Use a themed ink with a caller-selected font. A keyed label can still be
/// identified independently of its content or the active palette.
pub(crate) trait KitText {
    fn base_text(&self, content: impl Into<String>, font: TextStyle) -> El;
    fn muted_text(&self, content: impl Into<String>, font: TextStyle) -> El;
    fn faint_text(&self, content: impl Into<String>, font: TextStyle) -> El;
    fn accent_text(&self, content: impl Into<String>, font: TextStyle) -> El;
    fn error_text(&self, content: impl Into<String>, font: TextStyle) -> El;
    fn warning_text(&self, content: impl Into<String>, font: TextStyle) -> El;
    fn success_text(&self, content: impl Into<String>, font: TextStyle) -> El;
}

impl KitText for Kit {
    fn base_text(&self, content: impl Into<String>, font: TextStyle) -> El {
        styled_text(content, font, self.c.text_base)
    }

    fn muted_text(&self, content: impl Into<String>, font: TextStyle) -> El {
        styled_text(content, font, self.c.text_muted)
    }

    fn faint_text(&self, content: impl Into<String>, font: TextStyle) -> El {
        styled_text(content, font, self.c.text_faint)
    }

    fn accent_text(&self, content: impl Into<String>, font: TextStyle) -> El {
        styled_text(content, font, self.c.text_accent)
    }

    fn error_text(&self, content: impl Into<String>, font: TextStyle) -> El {
        styled_text(content, font, self.c.danger.fg)
    }

    fn warning_text(&self, content: impl Into<String>, font: TextStyle) -> El {
        styled_text(content, font, self.c.warning.fg)
    }

    fn success_text(&self, content: impl Into<String>, font: TextStyle) -> El {
        styled_text(content, font, self.c.success.fg)
    }
}
