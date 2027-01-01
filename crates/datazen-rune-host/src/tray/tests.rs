use super::*;

#[test]
fn the_menu_and_the_icon_shape_are_what_the_tray_carries() {
    // The menu's items are the public vocabulary the tray renders.
    assert_eq!(
        menu(),
        vec![
            TrayItem::action("show", "Show DataZen"),
            TrayItem::Separator,
            TrayItem::action("quit", "Quit"),
        ]
    );
    // The icon: a 32×32 RGBA sheet with drawn and transparent pixels
    // both (the tray hosts that need an alpha ground keep it).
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
    // The spec builds over both.
    let _ = spec();
}

#[test]
fn a_tray_that_cannot_start_is_an_honest_absence_not_a_crash() {
    // This sandbox runs no session bus: whatever the backend answers —
    // an icon-less Ok on a busless desktop, an Err here — the call must
    // return, never panic. The install function's contract is exactly
    // this: the outcome is logged, the window interface continues.
    let outcome = match Tray::new(spec(), |_| {}) {
        Ok(tray) => {
            // A tray that started on a busless desktop stays iconless
            // until a host appears; drop it, the probe owes no icon.
            drop(tray);
            true
        }
        Err(error) => {
            eprintln!("probe: the tray is absent here ({error})");
            false
        }
    };
    // Both outcomes are acceptable on this machine; what is pinned is
    // that the call answered.
    let _ = outcome;
}
