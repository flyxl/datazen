use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WidgetLayout {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub widget_id: String,
    pub layout: WidgetLayout,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub board_id: String,
    /// Full board snapshot used for compare-and-set persistence.
    pub expected: Vec<Placement>,
    /// Complete new board layout. Partial writes are rejected.
    pub placements: Vec<Placement>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    Unavailable,
    InvalidCatalog,
    BoardNotFound,
    InvalidLayout,
    Stale,
    PersistFailed,
}

pub fn validate(placements: &[Placement], columns: u32) -> bool {
    if columns == 0 {
        return false;
    }
    let mut ids = HashSet::with_capacity(placements.len());
    for placement in placements {
        let layout = placement.layout;
        if placement.widget_id.trim().is_empty()
            || !ids.insert(placement.widget_id.as_str())
            || layout.w == 0
            || layout.w > columns
            || layout.h == 0
            || layout.h > 12
            || layout
                .x
                .checked_add(layout.w)
                .is_none_or(|right| right > columns)
            || layout.y > 100_000
        {
            return false;
        }
    }

    for (index, left) in placements.iter().enumerate() {
        for right in placements.iter().skip(index + 1) {
            let a = left.layout;
            let b = right.layout;
            let a_right = a.x + a.w;
            let b_right = b.x + b.w;
            let a_bottom = a.y + a.h;
            let b_bottom = b.y + b.h;
            if a.x < b_right && b.x < a_right && a.y < b_bottom && b.y < a_bottom {
                return false;
            }
        }
    }
    true
}

pub fn repack(mut placements: Vec<Placement>, columns: u32) -> Option<Vec<Placement>> {
    if columns == 0 {
        return None;
    }
    let mut x = 0_u32;
    let mut y = 0_u32;
    let mut row_height = 0_u32;
    for placement in &mut placements {
        let w = placement.layout.w.clamp(3.min(columns), columns);
        let h = placement.layout.h.clamp(1, 12);
        if x + w > columns {
            y = y.checked_add(row_height)?;
            x = 0;
            row_height = 0;
        }
        placement.layout = WidgetLayout { x, y, w, h };
        x += w;
        row_height = row_height.max(h);
        if x == columns {
            y = y.checked_add(row_height)?;
            x = 0;
            row_height = 0;
        }
    }
    validate(&placements, columns).then_some(placements)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placement(id: &str, x: u32, y: u32, w: u32, h: u32) -> Placement {
        Placement {
            widget_id: id.to_owned(),
            layout: WidgetLayout { x, y, w, h },
        }
    }

    #[test]
    fn reflow_keeps_width_and_height_and_uses_display_order() {
        let actual = repack(
            vec![placement("a", 7, 8, 6, 4), placement("b", 1, 0, 6, 6)],
            12,
        )
        .expect("valid layout");
        assert_eq!(actual[0], placement("a", 0, 0, 6, 4));
        assert_eq!(actual[1], placement("b", 6, 0, 6, 6));
    }

    #[test]
    fn overlapping_or_out_of_bounds_layouts_are_rejected() {
        assert!(!validate(
            &[placement("a", 0, 0, 7, 4), placement("b", 6, 0, 6, 4)],
            12
        ));
        assert!(!validate(&[placement("a", 7, 0, 6, 4)], 12));
    }
}
