use super::*;

#[test]
fn the_menu_and_the_icon_shape_are_what_the_tray_carries() {
    assert_eq!(
        menu(),
        vec![
            TrayItem::action("show", "Show DataZen"),
            TrayItem::Separator,
            TrayItem::action("quit", "Quit"),
        ]
    );
    let (size, rgba) = disc_icon(32);
    assert_eq!(size, 32);
    assert_eq!(rgba.len(), 32 * 32 * 4, "the icon is 32×32 RGBA");
    assert!(
        rgba.chunks_exact(4).any(|pixel| pixel[3] == 255),
        "some pixel is drawn"
    );
    assert!(
        rgba.chunks_exact(4).any(|pixel| pixel[3] == 0),
        "some pixel is transparent"
    );
    let _ = spec();
}

#[test]
fn a_tray_that_cannot_start_is_an_honest_absence_not_a_crash() {
    let outcome = match Tray::new(spec(), |_| {}) {
        Ok(tray) => {
            drop(tray);
            true
        }
        Err(error) => {
            eprintln!("probe: the tray is absent here ({error})");
            false
        }
    };
    let _ = outcome;
}
