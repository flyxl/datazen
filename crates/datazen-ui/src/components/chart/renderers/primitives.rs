use crate::ui::prelude::*;
use std::rc::Rc;
use rune::{canvas, el, Shape};

use super::super::chart_canvas::ChartRenderContext;

pub(super) fn layer(key: impl Into<String>, shape: Shape) -> El {
    canvas(shape).key(key.into()).cover_parent()
}

pub(super) const TOOLTIP_DX: f32 = 2.0;
pub(super) const TOOLTIP_DY: f32 = 8.0;

pub(super) fn plain_tooltip_box(
    key: &'static str,
    lines: impl Iterator<Item = String>,
    k: &Kit,
) -> El {
    col()
        .key(key)
        .framed(k, k.radius.md, k.c.layer_01)
        .children(lines.enumerate().map(|(i, line)| {
            styled_text(line, k.ty.text_xsmall, k.c.text_strong)
                .key(format!("{key}-item-{i}"))
        }))
}

pub(super) fn grid_center<const N: usize>(r: usize, c: usize) -> [f32; 2] {
    [(c as f32 + 0.5) / N as f32, (r as f32 + 0.5) / N as f32]
}

pub(super) fn hit_target<S: 'static>(
    ctx: &ChartRenderContext<'_, S>,
    key: String,
    owner: Option<usize>,
    hover: impl Fn(&mut S) + 'static,
) -> El {
    let mut cell = el().key(key).a11y_hidden().on_hover(hover);
    if let (Some(on_click), Some(row)) = (ctx.on_data_point_click.as_ref(), owner) {
        let on_click = Rc::clone(on_click);
        cell = cell.on_press(move |s: &mut S| on_click(s, row));
    }
    cell
}

pub(super) fn hit_raster<const N: usize>(
    mut zone: El,
    key: &str,
    mut cell: impl FnMut(usize, usize) -> El,
) -> El {
    for r in 0..N {
        let mut grid_row = row().key(format!("{key}-hit-row-{r}")).flex_height();
        for c in 0..N {
            grid_row = grid_row.child(cell(r, c).w_frac(1.0 / N as f32).h_full());
        }
        zone = zone.child(grid_row);
    }
    zone
}

#[cfg(test)]
mod tests;
