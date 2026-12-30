//! Shared containers. Callers own the stable key, spacing and
//! children. A flexible column can shrink inside a horizontal split and a
//! pane uses the remaining height without forcing the parent to grow.
use rune::{col, row, El};

/// A column taking the remaining width of a horizontal split.
pub(crate) fn split_column(key: impl Into<String>) -> El {
    col().key(key.into()).flex_width()
}

/// A column taking the remaining height of a vertical split.
pub(crate) fn vertical_pane(key: impl Into<String>) -> El {
    col().key(key.into()).flex_height()
}

/// A group of controls aligned on the cross axis, with intrinsic width.
pub(crate) fn control_group(key: impl Into<String>, gap: f32) -> El {
    row().key(key.into()).gap(gap).center_y()
}

pub(crate) fn full_column(key: impl Into<String>) -> El {
    col().key(key.into()).w_full()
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

/// Fill the remaining height and scroll overflowing rows from the top.
#[track_caller]
pub(crate) fn scroll_pane(key: impl Into<String>) -> El {
    pane(key).scroll(rune::ScrollSpec::default())
}

pub(crate) fn full_row(key: impl Into<String>) -> El {
    row().key(key.into()).w_full()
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
    /// Fill a parent vertically without imposing an intrinsic minimum.
    fn fit_height(self) -> Self;
    /// Cover the parent without taking space in its flow.
    fn cover_parent(self) -> Self;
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

    fn fit_height(self) -> Self {
        self.h_full().min_h(0.0)
    }

    fn cover_parent(self) -> Self {
        self.absolute(0.0, 0.0).w_full().h_full()
    }
}

/// Append optional views in place. Hidden rows must not allocate controls,
/// register handlers or add overlays to the current layer.
pub(crate) trait OptionalChildren {
    fn push_if(&mut self, visible: bool, child: impl FnOnce() -> El);
    fn push_some<T>(&mut self, value: Option<T>, child: impl FnOnce(T) -> El);
}

impl OptionalChildren for El {
    fn push_if(&mut self, visible: bool, child: impl FnOnce() -> El) {
        if visible {
            self.push_child(child());
        }
    }

    fn push_some<T>(&mut self, value: Option<T>, child: impl FnOnce(T) -> El) {
        if let Some(value) = value {
            self.push_child(child(value));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{text, Cx, Env, Runtime};

    #[test]
    fn optional_children_are_lazy_and_keep_their_order_across_frames() {
        type State = (bool, Option<&'static str>);
        let view = |s: &State, _: &mut Cx<State>| {
            let mut root = col();
            root.push_if(s.0, || {
                assert!(s.0, "hidden branch evaluated");
                text("first").key("first")
            });
            root.push_some(s.1, |label| text(label).key("second"));
            root.push_child(text("last").key("last"));
            root
        };
        let mut rt = Runtime::new((false, None), view, (320.0, 200.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.find("first").is_none() && rt.find("second").is_none());
        let initial = rt.find("last").unwrap();
        rt.update(|state, _| *state = (true, Some("second")));
        rt.frame(0.0);
        rt.settle_all();
        assert!(rt.find("first").unwrap().1 < rt.find("second").unwrap().1);
        assert!(rt.find("second").unwrap().1 < rt.find("last").unwrap().1);
        rt.update(|state, _| *state = (false, None));
        rt.frame(0.0);
        rt.settle_all();
        assert_eq!(rt.find("last"), Some(initial));
    }
}
