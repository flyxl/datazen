//! Shared containers. Callers own the stable key, spacing and
//! children. A flexible column can shrink inside a horizontal split and a
//! pane uses the remaining height without forcing the parent to grow.
use rune::{col, row, El};

/// A column taking the remaining width of a horizontal split.
pub(crate) fn split_column(key: impl Into<String>) -> El {
    col().key(key).flex_width()
}

/// A column taking the remaining height of a vertical split.
pub(crate) fn vertical_pane(key: impl Into<String>) -> El {
    col().key(key).flex_height()
}

/// A group of controls aligned on the cross axis, with intrinsic width.
pub(crate) fn control_group(key: impl Into<String>, gap: f32) -> El {
    row().key(key).gap(gap).center_y()
}

pub(crate) fn full_column(key: impl Into<String>) -> El {
    col().key(key).w_full()
}

pub(crate) fn stack(key: impl Into<String>, gap: f32) -> El {
    full_column(key).gap(gap)
}

pub(crate) fn flexible_column(key: impl Into<String>) -> El {
    full_column(key).min_w(0.0)
}

pub(crate) fn flexible_stack(key: impl Into<String>, gap: f32) -> El {
    flexible_column(key).gap(gap)
}

pub(crate) fn pane(key: impl Into<String>) -> El {
    full_column(key).flex_height()
}

pub(crate) fn full_row(key: impl Into<String>) -> El {
    row().key(key).w_full()
}

pub(crate) fn flexible_row(key: impl Into<String>) -> El {
    full_row(key).min_w(0.0)
}

pub(crate) fn aligned_row(key: impl Into<String>, gap: f32) -> El {
    full_row(key).gap(gap).center_y()
}

pub(crate) fn flexible_aligned_row(key: impl Into<String>, gap: f32) -> El {
    flexible_row(key).gap(gap).center_y()
}

/// Shrinkable content for split views, scroll containers and toolbars.
/// A grow factor alone leaves Rune's intrinsic minimum size in force.
pub(crate) trait Flexible {
    /// Grow in the parent and allow shrinking on both axes.
    fn flex_pane(self) -> Self;
    /// Share the remaining width even when the content is wider.
    fn flex_width(self) -> Self;
    /// Share the remaining height even when the content is taller.
    fn flex_height(self) -> Self;
    /// Use the full parent width without imposing an intrinsic minimum.
    fn fit_width(self) -> Self;
}

impl Flexible for El {
    fn flex_pane(self) -> Self {
        self.grow(1.0).min_w(0.0).min_h(0.0)
    }

    fn flex_width(self) -> Self {
        self.grow(1.0).min_w(0.0)
    }

    fn flex_height(self) -> Self {
        self.grow(1.0).min_h(0.0)
    }

    fn fit_width(self) -> Self {
        self.w_full().min_w(0.0)
    }
}
