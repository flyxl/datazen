//! Width and owner fences for the split inside a mounted Redis database pane.
//! The ordinary Navigator and SQL splitters own separate state and settings.

use rune::{el, row, tok::Theme, Drag, El, Phase, Tx};

use crate::splitter::{drag_commit, size_after_drag, size_after_step};

use super::{AppState, KvWorkbench};

const KEY: &str = "redis-keys-width";
const PREVIEW_PREFIX: &str = "redis-keys-width:";
const AREA: &str = "native-kv-split-area";
const HANDLE: &str = "splitter:redis-keys-width";
const DEFAULT: u32 = 360;
const THICKNESS: u32 = 4;
const MAX_LEFT: u32 = 720;
const MIN_LEFT: u32 = 180;
const MIN_RIGHT: u32 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bounds {
    min: u32,
    max: u32,
}

impl Bounds {
    fn inside(width: u32) -> Self {
        let usable = width.saturating_sub(THICKNESS);
        // Prefer a useful console/detail width. In a very cramped dock both
        // panes share the squeeze rather than asking flex to overflow.
        let right = MIN_RIGHT.min(usable.saturating_mul(60) / 100);
        let max = usable.saturating_sub(right).min(MAX_LEFT);
        Self {
            min: MIN_LEFT.min(max),
            max,
        }
    }

    fn render(self, preferred: u32) -> u32 {
        preferred.clamp(self.min, self.max)
    }
}

#[derive(Clone)]
struct Owner {
    connection: String,
    generation: u32,
    pane: String,
    epoch: u64,
}

impl Owner {
    fn of(vm: &KvWorkbench) -> Option<Self> {
        let (_, pane, _) = vm.database_tabs().find(|(_, _, active)| *active)?;
        let (connection, generation) = vm.tab_owner();
        let epoch = vm.tool_view_epoch;
        Some(Self {
            connection: connection.to_owned(),
            generation,
            pane: pane.to_owned(),
            epoch,
        })
    }

    fn still_mounted(&self, state: &AppState) -> bool {
        state.active == crate::types::Section::Workspace
            && state.connect_loading.is_none()
            && state.desktop_connection.as_deref() == Some(self.connection.as_str())
            && state.navigator_value_search_session_generation == Some(self.generation)
            && state.native_kv.as_ref().is_some_and(|vm| {
                vm.tab_owner() == (self.connection.as_str(), self.generation)
                    && vm.tool_view_epoch == self.epoch
                    && vm
                        .database_tabs()
                        .any(|(_, pane, active)| active && pane == self.pane.as_str())
            })
    }

    fn preview_key(&self, width: u32) -> String {
        let Self {
            connection,
            generation,
            pane,
            epoch,
        } = self;
        format!(
            "{PREVIEW_PREFIX}{}:{connection}:{generation}:{pane}:{epoch}:{width}",
            connection.len()
        )
    }

    fn owns_preview(&self, state: &AppState, width: u32) -> bool {
        state
            .splitter_preview
            .as_ref()
            .is_some_and(|(key, _)| key == &self.preview_key(width))
    }
}

pub(super) fn view(app: &AppState, vm: &KvWorkbench, left: El, right: El, theme: Theme) -> El {
    let width = rune::memo::layout_with(AREA, |rect| rect[2].floor() as u32)
        .filter(|width| *width > 0)
        .or_else(|| {
            rune::memo::layout_with("content-view-panes", |rect| {
                (rect[2] - 32.0).max(0.0).floor() as u32
            })
        })
        .unwrap_or(640);
    let bounds = Bounds::inside(width);
    let owner = Owner::of(vm).filter(|owner| owner.still_mounted(app));
    let preview = app
        .splitter_preview
        .as_ref()
        .and_then(|(key, preview_width)| {
            owner
                .as_ref()
                .filter(|owner| key == &owner.preview_key(width))
                .map(|_| *preview_width)
        });
    let layout_owner = owner.clone();
    let rendered = bounds.render(preview.or_else(|| app.layout_size(KEY)).unwrap_or(DEFAULT));
    let handle = el()
        .key(HANDLE)
        .w(THICKNESS.min(width) as f32)
        .h_full()
        .fill(theme.separator.alpha(0.55));
    let handle = if let Some(owner) = owner {
        let drag_owner = owner.clone();
        let step_owner = owner.clone();
        handle
            .role("separator")
            .label("Resize Redis keys pane")
            .a11y_value(format!("{rendered} pt"))
            .focusable(true)
            .on_drag(move |state: &mut AppState, drag: &mut Drag, _: &mut Tx| {
                if !drag_owner.still_mounted(state) {
                    if drag_owner.owns_preview(state, width) {
                        state.splitter_preview = None;
                    }
                    return;
                }
                let start = drag.data.round().max(0.0) as u32;
                match drag.phase {
                    Phase::Down => {
                        drag.data = rendered as f32;
                        state.splitter_preview = Some((drag_owner.preview_key(width), rendered));
                    }
                    Phase::Move if drag_owner.owns_preview(state, width) => {
                        let next = size_after_drag(drag.dx, start, bounds.min, bounds.max);
                        state.splitter_preview = Some((drag_owner.preview_key(width), next));
                    }
                    Phase::Up if drag_owner.owns_preview(state, width) => {
                        state.splitter_preview = None;
                        if let Some(next) =
                            drag_commit(drag.cancelled(), drag.dx, start, bounds.min, bounds.max)
                        {
                            // A click, resize, or a drag stuck at the clamp is
                            // not a change to the user's preferred width.
                            if next != bounds.render(start) {
                                let _ = state.set_layout_size(KEY, next);
                            }
                        }
                    }
                    _ => {}
                }
            })
            .on_step(move |state: &mut AppState, step: i32, _: &mut Tx| {
                if step_owner.still_mounted(state) && !step_owner.owns_preview(state, width) {
                    let next = size_after_step(rendered, step, bounds.min, bounds.max);
                    if next != rendered {
                        let _ = state.set_layout_size(KEY, next);
                    }
                }
            })
            .on_step_limit(move |state: &mut AppState, to_max: bool, _: &mut Tx| {
                if owner.still_mounted(state) && !owner.owns_preview(state, width) {
                    let next = if to_max { bounds.max } else { bounds.min };
                    if next != rendered {
                        let _ = state.set_layout_size(KEY, next);
                    }
                }
            })
    } else {
        handle
    };

    row()
        .key(AREA)
        .w_full()
        .min_w(0.0)
        .min_h(0.0)
        .grow(1.0)
        .on_layout_tx(
            move |state: &mut AppState, [_, _, measured, _], tx: &mut Tx| {
                // A container resize retires an in-progress drag even if the
                // press/release still target the same separator element. Never
                // clear another splitter's preview or persist from layout.
                let redis_drag = state
                    .splitter_preview
                    .as_ref()
                    .is_some_and(|(key, _)| key.starts_with(PREVIEW_PREFIX));
                let width = measured.floor() as u32;
                if redis_drag
                    && !layout_owner.as_ref().is_some_and(|owner| {
                        owner.still_mounted(state) && owner.owns_preview(state, width)
                    })
                {
                    state.splitter_preview = None;
                } else {
                    tx.live_only();
                }
            },
        )
        .child(left.w(rendered as f32).min_w(0.0))
        .child(handle)
        .child(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redis_width_reserves_real_right_space_without_changing_preference() {
        let wide = Bounds::inside(1087);
        let narrow = Bounds::inside(607);
        let dock = Bounds::inside(319);
        assert_eq!(wide.render(DEFAULT), 360);
        assert_eq!(narrow.render(DEFAULT), 303);
        assert_eq!(dock.render(DEFAULT), 126);
        assert_eq!(narrow.render(680), 303);
        assert_eq!(wide.render(680), 680);
        assert_eq!(Bounds::inside(3).render(DEFAULT), 0);
    }

    #[test]
    fn dragging_at_a_narrow_clamp_cannot_commit_after_container_growth() {
        let owner = Owner {
            connection: "synthetic".into(),
            generation: 4,
            pane: "db0".into(),
            epoch: 1,
        };
        let narrow = 607;
        let wide = 1087;
        let narrow_bounds = Bounds::inside(narrow);
        let wide_bounds = Bounds::inside(wide);
        let start = narrow_bounds.render(520);
        assert_eq!(
            size_after_drag(10.0, start, narrow_bounds.min, narrow_bounds.max),
            start
        );
        assert_eq!(
            drag_commit(false, 10.0, start, wide_bounds.min, wide_bounds.max),
            Some(313)
        );
        let mut app = AppState::default();
        app.splitter_preview = Some((owner.preview_key(narrow), start));
        assert!(owner.owns_preview(&app, narrow));
        assert!(!owner.owns_preview(&app, wide));
        assert_eq!(app.layout_size(KEY), None);
    }
}
