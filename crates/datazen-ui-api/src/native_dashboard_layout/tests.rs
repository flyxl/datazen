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
