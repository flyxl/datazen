//! Stable two-lane placement for the table filter controls.
//!
//! The native FK and field-filter controls stay on their own line at every
//! viewport width, matching the React Data Table's separate action row.

use crate::ui::layout;
use rune::{Color, El};

pub(super) fn append_secondary_controls(
    main: El,
    secondary: Option<El>,
    surface: Color,
    border: Color,
) -> El {
    let Some(secondary) = secondary else {
        return main;
    };

    let secondary = layout::flexible_column("grid-filter-secondary")
        .px(8.0)
        .py(2.0)
        .fill(surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], border)
        .border_layout()
        .child(secondary);

    layout::flexible_stack("grid-filter-stack", 0.0)
        .child(main)
        .child(secondary)
}
