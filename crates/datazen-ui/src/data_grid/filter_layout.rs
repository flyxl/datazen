//! Stable two-lane placement for the table filter controls.
//!
//! The native FK and field-filter controls stay on their own line at every
//! viewport width, matching the React Data Table's separate action row.

use rune::{col, Color, El};

pub(super) fn append_secondary_controls(
    main: El,
    secondary: Option<El>,
    surface: Color,
    border: Color,
) -> El {
    let Some(secondary) = secondary else {
        return main;
    };

    let secondary = col()
        .key("grid-filter-secondary")
        .w_full()
        .min_w(0.0)
        .px(8.0)
        .py(2.0)
        .fill(surface)
        .border_sides([0.0, 0.0, 1.0, 0.0], border)
        .border_layout()
        .child(secondary);

    col()
        .key("grid-filter-stack")
        .w_full()
        .min_w(0.0)
        .gap(0.0)
        .child(main)
        .child(secondary)
}
