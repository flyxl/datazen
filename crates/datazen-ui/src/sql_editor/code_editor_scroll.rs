//! Per-draft viewport restoration and explicit caret reveals.

use std::{cell::Cell, rc::Rc};

use rune::{El, TextLine, TextStyle, Tx};

use crate::{query_editor_tabs::QueryEditorViewport, AppState};

pub(crate) const QUERY_EDITOR: &str = "query-code-editor";
const QUERY_EDITOR_LAYOUT: &str = "query-code-editor-layout";

impl QueryEditorViewport {
    fn horizontal_scroll_key(&self) -> String {
        format!(
            "{}/{QUERY_EDITOR_LAYOUT}/{QUERY_EDITOR}/body/scroll-x",
            self.anchor
        )
    }

    pub(super) fn track(&self, scroller: El, wrap: bool) -> El {
        // CodeEditor owns the horizontal scroller. Its code-pane is nested
        // inside scroll-x, so read both by key within this draft only.
        let offset = self.offset.clone();
        if !wrap {
            let left = |key| rune::memo::window_layout_in_with(&self.anchor, key, |r| r[0]);
            if let (Some(frame), Some(content)) = (left("scroll-x"), left("code-pane")) {
                offset.set([(frame - content).max(0.0), offset.get()[1]]);
            }
        }
        scroller
            .key(self.anchor.clone())
            .on_scroll_offset(move |at| {
                offset.set([offset.get()[0], at.offset[1]]);
            })
    }

    // Restoring a viewport must not reveal a caret the user scrolled away from.
    pub(crate) fn restore(self, tx: &mut Tx, wrap: bool) {
        let [x, y] = self.offset.get();
        if !wrap {
            tx.scroll_to_x(self.horizontal_scroll_key(), x);
        }
        tx.scroll_to_y(self.anchor, y);
    }
}

pub(crate) fn reveal_query_byte(state: &AppState, tx: &mut Tx, byte: usize, center: bool) {
    let Some(owner) = state
        .query_editor_viewport()
        .filter(|v| v.owns_current_query(state))
    else {
        return;
    };
    let wrap = state.native_editor_soft_wrap_policy() == Some(true);
    let horizontal = owner.horizontal_scroll_key();
    let field = if wrap {
        format!(
            "{}/{QUERY_EDITOR_LAYOUT}/{QUERY_EDITOR}/body/code-pane/input",
            owner.anchor
        )
    } else {
        format!("{horizontal}/code-pane/input")
    };
    let revision = state.sql.document_revision;
    let selection = state.sql.selection().clone();
    // The command may have just changed the text or closed a dock. Request
    // the shaped line and viewport together after that change is laid out.
    tx.read_layout(owner.anchor.clone(), move |s: &mut AppState, _, tx| {
        if !owner.owns_current_query(s) || s.sql.document_revision != revision {
            return;
        }
        let line = Rc::new(Cell::new(None::<TextLine>));
        let geometry = Rc::clone(&line);
        tx.text_line(field, byte, move |_: &mut AppState, result, _| {
            geometry.set(result)
        });
        let anchor = owner.anchor.clone();
        let horizontal_bounds = Rc::new(Cell::new(None));
        if !wrap {
            let bounds = Rc::clone(&horizontal_bounds);
            tx.read_layout(horizontal.clone(), move |_: &mut AppState, rect, _| {
                bounds.set(rect)
            });
        }
        tx.read_layout(anchor, move |s: &mut AppState, viewport, tx| {
            if !owner.owns_current_query(s)
                || s.sql.document_revision != revision
                || s.sql.selection() != &selection
            {
                return;
            }
            let (Some(line), Some([_, top, _, height])) = (line.get(), viewport) else {
                return;
            };
            let [x, y, _, line_height] = line.rect;
            let [offset_x, offset_y] = owner.offset.get();
            let delta = if center {
                y + line_height * 0.5 - (top + height * 0.5)
            } else {
                reveal_delta(y, line_height, top, height)
            };
            if delta != 0.0 {
                tx.scroll_to_y(owner.anchor, offset_y + delta);
            }
            if let (Some([left, _, width, _]), Some(prefix)) =
                (horizontal_bounds.get(), s.sql.doc().get(line.start..byte))
            {
                let preferences = s.editor_preferences();
                let style = TextStyle::new(preferences.font_size as f32, 400.0)
                    .family(super::query_font_family(preferences.font_family));
                let caret_x = x + rune::text::advance(prefix, style);
                let delta = reveal_delta(caret_x, 1.0, left, width);
                if delta != 0.0 {
                    tx.scroll_to_x(horizontal, offset_x + delta);
                }
            }
        });
    });
}

fn reveal_delta(at: f32, len: f32, start: f32, extent: f32) -> f32 {
    if at < start {
        at - start
    } else {
        (at + len - start - extent).max(0.0)
    }
}
