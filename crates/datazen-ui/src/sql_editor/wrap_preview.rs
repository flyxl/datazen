//! Local native Rune wrapped Query renderer. The same editor/SQL model
//! remains in use; unsupported documents and active preedit keep the
//! existing editor surface.
use std::rc::Rc;

use rune::{
    col, row, text,
    runtime::{DrawnWrappedViewportLine, WrappedViewportGeometry},
    Color, El, Phase, Span, TextHighlight, TextStyle,
};

use crate::{query_editor_tabs::QueryEditorViewport, ui::palette, AppState};
use super::{Selection, SqlEditor, view::{caret, clip_span, split_lines}};

#[derive(Debug, Default)]
pub(crate) struct WrapPreview {
    geometry: Option<Geometry>,
    drag: Option<PointerDrag>,
    pointer_caret: Option<PointerCaret>,
    vertical_goal: Option<VerticalGoal>,
    pending_vertical: Option<(u64, VerticalSnapshot)>,
}

#[derive(Debug, PartialEq)]
struct Geometry {
    key: String,
    rect: [f32; 4],
    lines: Vec<(usize, WrappedViewportGeometry)>,
    selection: Selection,
    draw_caret: bool,
}

#[derive(Debug)]
struct PointerDrag {
    origin_line: usize,
    nonce: u64,
    sequence: u64,
    anchor: usize,
}

#[derive(Clone, Debug)]
struct VerticalSnapshot {
    owner: QueryEditorViewport,
    identity: Rc<()>,
    revision: u64,
    focus_epoch: u64,
    key: String,
    rect: [f32; 4],
    anchor: usize,
    head: usize,
    index: usize,
    extend: bool,
}

impl VerticalSnapshot {
    fn current(&self, state: &AppState) -> bool {
        admits_vertical(state, &self.owner)
            && state.query_editor_viewport().is_some_and(|live|
                Rc::ptr_eq(&self.owner.wrap_activation, &live.wrap_activation))
            && Rc::ptr_eq(&self.identity, &state.sql.identity)
            && state.sql.document_revision == self.revision
            && (state.sql.selection().main().anchor, state.sql.main_head()) == (self.anchor, self.head)
            && state.sql.wrap_preview.geometry.as_ref().is_some_and(|g| g.key == self.key && g.rect == self.rect)
    }

    fn apply(&self, state: &mut AppState, index: usize, byte: usize, upstream: bool,
        x: f32, caret: [f32; 4], owner_rect: [f32; 4],
    ) -> bool {
        let Some((start, source)) = split_lines(state.sql.doc()).get(index).copied() else { return false; };
        if !source.is_char_boundary(byte) { return false; }
        let Some(next) = start.checked_add(byte) else { return false; };
        let anchor = if self.extend { self.anchor } else { next };
        state.sql.set_main_selection(anchor, next);
        state.sql.wrap_preview.vertical_goal = Some(VerticalGoal {
            key: self.key.clone(), focus_epoch: self.focus_epoch, rect: owner_rect, anchor, head: next, x,
        });
        state.sql.wrap_preview.pointer_caret = Some(PointerCaret {
            key: self.key.clone(), owner_rect, anchor, head: next, _upstream: upstream, rect: caret,
        });
        true
    }
}

#[derive(Debug)]
struct VerticalGoal {
    key: String,
    focus_epoch: u64,
    rect: [f32; 4],
    anchor: usize,
    head: usize,
    x: f32,
}

#[derive(Debug)]
struct PointerCaret {
    key: String,
    owner_rect: [f32; 4],
    anchor: usize,
    head: usize,
    // Keep the exact shaped affinity, not just the raw byte. Keyboard
    // vertical navigation will use this in a later, separate scope.
    _upstream: bool,
    rect: [f32; 4],
}

#[allow(clippy::too_many_arguments)]
pub(super) fn mounted_sheet(
    editor: &SqlEditor, viewport: &QueryEditorViewport, spans: &[Span],
    font: TextStyle, ink: Color, gutter_width: f32, gutter_bg: Color,
    gutter_ink: Color, dark: bool,
) -> Option<El> {
    // Keep unsupported editing modes on the unchanged stock surface. Never
    // substitute placeholder bytes for real lines or trim the editable SQL.
    if editor.composition().is_some() || editor.find_open || editor.goto_lease.is_some()
        || !editor.completion_items().is_empty() || editor.doc().len() > 8_192
        || editor.selection().ranges().len() != 1 || editor.doc().contains('\r')
    {
        return None;
    }
    let lines = split_lines(editor.doc());
    if lines.len() > 64 || lines.iter().any(|(_, line)| line.is_empty()) {
        return None;
    }
    let selection = editor.selection().clone();
    let main = selection.main();
    let revision = editor.document_revision;
    let identity = Rc::clone(&editor.identity);
    let scope = viewport.clone();
    let active = Rc::clone(&viewport.wrap_activation);
    let draw_caret = editor.focused();
    // Keep the live pointer capture's authored label mounted across focus
    // and selection changes. Only source/activation/shape can retire it.
    let key = format!("query-wrap-preview-{:p}-{revision}-{font:?}-{ink:?}-{dark}",
        Rc::as_ptr(&active));
    let mut sheet = col().key(key.clone()).w_full().min_w(0.0).py(12.0);
    let mut requests = Vec::with_capacity(lines.len());
    for (index, (start, line)) in lines.into_iter().enumerate() {
        let label = format!("query-wrap-authored-{index}");
        let local = spans.iter().filter_map(|s| clip_span(s, start, start + line.len(), 0)).collect::<Vec<_>>();
        let end = start + line.len();
        let from = main.from().max(start);
        let to = main.to().min(end);
        let ranges = if from < to { vec![(from - start, to - start)] } else { Vec::new() };
        let care = (draw_caret && main.head >= start && main.head <= end)
            .then(|| (main.head - start, false));
        requests.push(DrawnWrappedViewportLine { label: label.clone(), caret: care, ranges });
        let mark = (from < to).then(|| TextHighlight::new(
            from - start..to - start, palette::editor_selection_bg(dark),
        ).pad(0.0).key(format!("query-wrap-selection-{index}")));
        let owner_key = key.clone();
        let drag_scope = scope.clone();
        let drag_active = Rc::clone(&active);
        let drag_identity = Rc::clone(&identity);
        sheet = sheet.child(row().w_full().min_w(0.0)
            .child(row().w(gutter_width).px(6.0).justify_end().fill(gutter_bg)
                .child(text((index + 1).to_string()).key(format!("sql-gutter-number-{index}"))
                    .font(font).color(gutter_ink)))
            .child(text(line.to_owned()).key(label).grow(1.0).min_w(0.0)
                .wrap_anywhere().font(font).color(ink).spans(local).text_highlights(mark)
                .on_wrapped_pointer_move(key.clone(), |_: &mut AppState, _, _| {})
                .on_primary_drag_provenance(move |s: &mut AppState, drag, tx| {
                    let down = drag.phase == Phase::Down;
                    let Some((nonce, sequence)) = drag.primary_provenance() else { return };
                    if drag.phase == Phase::Up {
                        if s.sql.wrap_preview.drag.as_ref().is_some_and(|live| live.nonce == nonce) {
                            s.sql.wrap_preview.drag = None;
                        }
                        return;
                    }
                    if drag.cancelled() || !matches!(drag.phase, Phase::Down | Phase::Move) {
                        return;
                    }
                    let scope = drag_scope.clone();
                    let active = Rc::clone(&drag_active);
                    let identity = Rc::clone(&drag_identity);
                    let key = owner_key.clone();
                    let owner_bounds = s.sql.wrap_preview.geometry.as_ref()
                        .filter(|geometry| geometry.key == key).map(|geometry| geometry.rect);
                    let queued = tx.read_presented_held_wrap_labeled_caret::<AppState>(move |s| {
                        scope.owns_current_query(s)
                            && s.native_editor_soft_wrap_policy() == Some(true)
                            && s.query_editor_viewport().is_some_and(|live| Rc::ptr_eq(&active, &live.wrap_activation))
                            && Rc::ptr_eq(&identity, &s.sql.identity)
                            && s.sql.document_revision == revision && s.sql.composition().is_none()
                            && !s.sql.find_open && s.sql.goto_lease.is_none()
                            && !s.connection_dialog_open && !s.import_dialog_open
                            && s.sql.selection().ranges().len() == 1
                            && (down || (s.sql.focused() && s.sql.wrap_preview.drag.as_ref().is_some_and(|live| {
                                live.origin_line == index && live.nonce == nonce && live.sequence < sequence
                            })))
                    }, move |s, path, (byte, upstream), _, rect| {
                        let Some(line) = path.rsplit('/').next()
                            .and_then(|leaf| leaf.strip_prefix("query-wrap-authored-"))
                            .and_then(|number| number.parse::<usize>().ok())
                        else { return; };
                        if down && line != index { return; }
                        let Some((line_start, source)) = split_lines(s.sql.doc()).get(line).copied()
                            else { return; };
                        if !source.is_char_boundary(byte) { return; }
                        let Some(head) = line_start.checked_add(byte) else { return; };
                        let anchor = if down { head } else {
                            let Some(live) = s.sql.wrap_preview.drag.as_ref() else { return };
                            live.anchor
                        };
                        s.sql.wrap_preview.vertical_goal = None;
                        s.sql.wrap_preview.pending_vertical = None;
                        s.result_focused = false;
                        s.sql.focus();
                        s.sql.set_main_selection(anchor, head);
                        s.sql.wrap_preview.drag = Some(PointerDrag { origin_line: index, nonce, sequence, anchor });
                        s.sql.wrap_preview.pointer_caret = owner_bounds.map(|owner_rect| PointerCaret {
                            key, owner_rect, anchor, head, _upstream: upstream, rect,
                        });
                    });
                    if down && queued {
                        tx.focus("sql-editor-scroll", false);
                    }
                }).wrapped_primary_siblings()));
    }

    if let Some(painted) = &editor.wrap_preview.geometry {
        if painted.key == key && draw_caret {
            let [ox, oy, _, _] = painted.rect;
            let pointer = editor.wrap_preview.pointer_caret.as_ref().filter(|point| {
                point.key == key && point.owner_rect == painted.rect
                    && (point.anchor, point.head) == (main.anchor, main.head)
            }).map(|point| point.rect);
            let cached = (painted.draw_caret && painted.selection == selection)
                .then(|| painted.lines.iter().find_map(|(_, g)| g.caret.map(|(_, rect)| rect)))
                .flatten();
            if let Some([x, y, _, h]) = pointer.or(cached) {
                sheet = sheet.child(caret(true, dark, h).pin(Some(x - ox), Some(y - oy), None, None));
            }
        }
    }

    // Only this actual Query sheet's post-draw callback can ask Rune to
    // derive tokens, never app_poll or a prediction from old width.
    Some(sheet.on_drawn_wrapped_layout_tx(move |s: &mut AppState, rect, tx| {
        tx.live_only();
        let scope = scope.clone();
        let active = Rc::clone(&active);
        let identity = Rc::clone(&identity);
        let selection = Selection::clone(&selection);
        let painted_selection = selection.clone();
        let key = key.clone();
        let lines = requests.iter().map(|line| DrawnWrappedViewportLine {
            label: line.label.clone(), caret: line.caret, ranges: line.ranges.clone(),
        }).collect();
        let focus_epoch = tx.wrapped_focus_epoch();
        let reveal_serial = s.sql.wrap_preview.pending_vertical.as_ref()
            .filter(|(_, request)| request.key == key && request.focus_epoch == focus_epoch && request.current(s))
            .map(|(serial, _)| *serial);
        tx.read_drawn_wrapped_viewport_with_reveal::<AppState>(lines, reveal_serial, move |s| {
            scope.owns_current_query(s)
                && s.native_editor_soft_wrap_policy() == Some(true)
                && s.query_editor_viewport().is_some_and(|live| Rc::ptr_eq(&active, &live.wrap_activation))
                && Rc::ptr_eq(&identity, &s.sql.identity)
                && s.sql.document_revision == revision && s.sql.selection() == &selection
                && s.sql.focused() == draw_caret && s.sql.composition().is_none()
                && !s.sql.find_open && s.sql.goto_lease.is_none()
        }, move |s, lines, reveal| {
            // A normal draw can run while a reveal has not landed yet. Only
            // a matching, painted receipt may take the application lease.
            let mut moved = false;
            if let (Some(serial), Some((byte, upstream, x, caret))) = (reveal_serial, reveal) {
                if s.sql.wrap_preview.pending_vertical.as_ref().is_some_and(|(live, _)| *live == serial) {
                    if let Some((_, request)) = s.sql.wrap_preview.pending_vertical.take() {
                        if request.key == key && request.focus_epoch == focus_epoch && request.current(s)
                            && request.rect[2..] == rect[2..]
                        {
                            moved = request.apply(s, request.index, byte, upstream, x, caret, rect);
                        }
                    }
                }
            }
            let geometry = Geometry { key, rect, lines, selection: painted_selection, draw_caret };
            if s.sql.wrap_preview.geometry.as_ref() == Some(&geometry) { return moved; }
            s.sql.wrap_preview.geometry = Some(geometry);
            true
        });
    }))
}

/// Read the geometry actually accepted from the mounted Rune sheet. This
/// function and its public test-support forwarder are absent from stock.
#[cfg(datazen_native_query_soft_wrap_test_witness)]
pub(crate) fn observation(state: &AppState) -> Option<(&str, [f32; 4], Vec<(usize, usize)>)> {
    let geometry = state.sql.wrap_preview.geometry.as_ref()?;
    Some((&geometry.key, geometry.rect, geometry.lines.iter()
        .map(|(line, geometry)| (*line, geometry.rows.len())).collect()))
}

pub(super) fn reset_vertical_goal(editor: &mut SqlEditor) {
    editor.wrap_preview.vertical_goal = None;
    editor.wrap_preview.pending_vertical = None;
    editor.wrap_preview.pointer_caret = None;
}

fn admits_vertical(state: &AppState, owner: &QueryEditorViewport) -> bool {
    owner.owns_current_query(state) && state.native_editor_soft_wrap_policy() == Some(true)
        && state.sql.focused() && !state.result_focused
        && state.connect_loading.is_none() && state.sql.composition().is_none()
        && !state.sql.find_open && state.sql.goto_lease.is_none()
        && state.sql.completion_items().is_empty() && state.query_snippet_menu_owner().is_none()
        && !state.connection_dialog_open && !state.import_dialog_open
        && state.sql.wrap_preview.drag.is_none() && state.sql.selection().ranges().len() == 1
}

/// The real Query scroll canvas admits only bare and Shift Up/Down. A
/// rejected committed read must not move logically or consume a stale row.
pub(super) fn vertical_key(s: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    use rune::Key;
    let mods = ev.mods;
    s.sql.wrap_preview.pending_vertical = None;
    if !matches!(ev.key, Key::Up | Key::Down)
        || mods.cmd || mods.ctrl || mods.alt || mods.logo
        || tx.focused() != Some("sql-editor-scroll")
    {
        reset_vertical_goal(&mut s.sql);
        return false;
    }
    let Some(owner) = s.query_editor_viewport() else { return false; };
    if !admits_vertical(s, &owner) { reset_vertical_goal(&mut s.sql); return false; }
    let lines = split_lines(s.sql.doc());
    if s.sql.doc().len() > 8_192 || s.sql.doc().contains('\r') || lines.len() > 64
        || lines.iter().any(|(_, line)| line.is_empty())
    {
        return false;
    }
    // A compatible preview awaiting its first live draw owns this key;
    // a stale/absent painted row must not become a logical-line fallback.
    let Some(geometry) = s.sql.wrap_preview.geometry.as_ref() else { return true; };
    let down = ev.key == Key::Down;
    let extend = mods.shift;
    let sel = s.sql.selection().main();
    let (anchor, head) = (sel.anchor, sel.head);
    let Some(index) = lines.iter().rposition(|(start, _)| *start <= head) else { return false; };
    let start = lines[index].0;
    let index_next = (if down { index.checked_add(1) } else { index.checked_sub(1) })
        .filter(|&n| n < lines.len());
    let key = geometry.key.clone();
    let owner_rect = geometry.rect;
    let focus_epoch = tx.wrapped_focus_epoch();
    let goal = s.sql.wrap_preview.vertical_goal.as_ref().filter(|g| {
        g.key == key && g.focus_epoch == focus_epoch && g.rect == owner_rect && (g.anchor, g.head) == (anchor, head)
    }).map(|g| g.x);
    let upstream = s.sql.wrap_preview.pointer_caret.as_ref().is_some_and(|p| {
        p.key == key && p.owner_rect == owner_rect && (p.anchor, p.head) == (anchor, head) && p._upstream
    });
    let snapshot = VerticalSnapshot {
        identity: Rc::clone(&s.sql.identity), revision: s.sql.document_revision,
        owner, focus_epoch, key: key.clone(), rect: owner_rect, anchor, head, index, extend,
    };
    let lease = snapshot.clone();
    let source = format!("query-wrap-authored-{index}");
    let adjacent = index_next.map(|i| format!("query-wrap-authored-{i}"));
    tx.read_focused_wrapped_vertical_with_reveal::<AppState>(
        "sql-editor-scroll", key, source, adjacent, head - start, upstream, down, goal,
        move |s, serial| {
            if !lease.current(s) { return false; }
            s.sql.wrap_preview.pending_vertical = Some((serial, lease));
            true
        },
        move |s, (crossed, byte, upstream, x, rect)| {
            if !snapshot.current(s) { return false; }
            let Some(index) = (if crossed { index_next } else { Some(index) }) else { return false; };
            snapshot.apply(s, index, byte, upstream, x, rect, owner_rect)
        })
}
