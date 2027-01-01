use super::*;

#[test]
fn a_static_caption_uses_full_shaped_width_in_the_real_corridor() {
    let route = [
        [260.0, 240.0],
        [315.0, 240.0],
        [315.0, 228.0],
        [370.0, 228.0],
    ];
    let cards = [
        Rect(0.0, 168.0, 260.0, 110.0),
        Rect(370.0, 180.0, 260.0, 86.0),
    ];
    assert_eq!(
        place_read_only(62.0, &route, &cards, &[]),
        Some(Rect(279.0, 226.0, 72.0, 16.0))
    );
    assert!(place_read_only(104.0, &route, &cards, &[]).is_none());
}

#[test]
fn two_composite_edges_fit_wholly_between_cards_and_stack() {
    let cards = [Rect(364., 251.5, 200., 93.), Rect(616., 251.5, 200., 93.)];
    let tenant = [[564., 280.], [590., 280.], [616., 280.]];
    let customer = [[564., 299.], [590., 299.], [616., 299.]];
    let a = place("tenant_id", &tenant, &cards, &[]).unwrap();
    let b = place("customer_id", &customer, &cards, &[a]).unwrap();
    for chip in [a, b] {
        assert!(chip.0 >= 567. && chip.0 + chip.2 <= 613.);
        assert!(cards.iter().all(|r| chip.separated(*r)));
    }
    assert!(
        a.separated(b),
        "the entire composite pair needs distinct hit targets"
    );
}

#[test]
fn third_card_is_an_obstacle_and_dense_lanes_do_not_overlap_buttons() {
    let cards = [
        Rect(0., 20., 200., 90.),
        Rect(310., 20., 200., 90.),
        Rect(230., 34., 50., 55.),
    ];
    let route = [[200., 60.], [255., 60.], [310., 60.]];
    let mut chips = Vec::new();
    for id in ["a_very_long_tenant_id", "别名_id", "account_id", "group_id"] {
        let chip = place(id, &route, &cards, &chips).unwrap();
        assert!(cards.iter().chain(&chips).all(|r| chip.separated(*r)));
        assert_eq!(place(id, &route, &cards, &chips), Some(chip));
        chips.push(chip);
    }
}

#[test]
fn narrow_and_self_routes_use_clear_fallback_without_fabricating_bad_geometry() {
    let cards = [Rect(0., 10., 200., 90.), Rect(225., 9., 200., 91.)];
    let route = [[200., 48.], [212., -7.], [213., -7.], [225., 53.]];
    let chip = place("customer_id", &route, &cards, &[]).unwrap();
    assert!(cards.iter().all(|r| chip.separated(*r)));
    let route = [[200., 42.], [225., 42.], [225., 62.], [200., 62.]];
    let chip = place("self", &route, &cards[..1], &[]).unwrap();
    assert!(chip.separated(cards[0]));
    assert!(place("bad", &[[f32::NAN, 42.], [1., 1.]], &[], &[]).is_none());
    assert!(place("bad", &[[1., 1.], [1., 1.]], &[], &[]).is_none());
}
