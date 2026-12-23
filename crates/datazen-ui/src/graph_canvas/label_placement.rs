//! Pure diagram-world fitting for the actual interactive chip rectangles.

pub(super) const HEIGHT: f32 = 20.0;
const MIN_WIDTH: f32 = 40.0;
const MAX_WIDTH: f32 = 168.0;
const CLEARANCE: f32 = 3.0;
const LANE: f32 = HEIGHT + 2.0 * CLEARANCE;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rect(
    pub(super) f32,
    pub(super) f32,
    pub(super) f32,
    pub(super) f32,
);

impl Rect {
    fn valid(self) -> bool {
        [self.0, self.1, self.2, self.3]
            .iter()
            .all(|n| n.is_finite())
            && self.2 > 0.0
            && self.3 > 0.0
    }

    fn separated(self, other: Self) -> bool {
        self.0 + self.2 + CLEARANCE <= other.0
            || other.0 + other.2 + CLEARANCE <= self.0
            || self.1 + self.3 + CLEARANCE <= other.1
            || other.1 + other.3 + CLEARANCE <= self.1
    }
}

fn ideal_width(label: &str) -> f32 {
    // Conservative budget, not a dependency on device/font measurement.
    // The renderer gives the chip this exact width and truncates its text.
    let budget = label
        .chars()
        .take(64)
        .map(|c| if c.is_ascii() { 8.0 } else { 15.0 })
        .sum::<f32>();
    (budget + 12.0).clamp(MIN_WIDTH, MAX_WIDTH)
}

/// Read-only captions use the actual shaped text width. Unlike selectable
/// chips, they must not cap/truncate a full caption when the corridor fits it.
pub(super) fn place_read_only(
    shaped_width: f32,
    route: &[[f32; 2]],
    cards: &[Rect],
    chips: &[Rect],
) -> Option<Rect> {
    let a = route.first()?;
    let b = route.last()?;
    if !shaped_width.is_finite()
        || shaped_width <= 0.0
        || [a[0], a[1], b[0], b[1]].iter().any(|n| !n.is_finite())
    {
        return None;
    }
    let w = shaped_width.ceil() + 10.0;
    let h = 16.0;
    if (b[0] - a[0]).abs() < w + 2.0 * CLEARANCE {
        return None;
    }
    let [cx, cy] = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    for y in [cy, cy - h, cy + h] {
        let rect = Rect(cx - w * 0.5, y - h * 0.5, w, h);
        if rect.valid()
            && cards
                .iter()
                .chain(chips)
                .all(|r| r.valid() && rect.separated(*r))
        {
            return Some(rect);
        }
    }
    None
}

pub(super) fn place(
    label: &str,
    route: &[[f32; 2]],
    cards: &[Rect],
    chips: &[Rect],
) -> Option<Rect> {
    if route.len() < 2
        || route.iter().flatten().any(|p| !p.is_finite())
        || cards.iter().chain(chips).any(|r| !r.valid())
    {
        return None;
    }
    let mut segments: Vec<_> = route
        .windows(2)
        .map(|part| {
            let [a, b] = [part[0], part[1]];
            let length = (b[0] - a[0]).hypot(b[1] - a[1]);
            (a, b, length)
        })
        .filter(|(_, _, length)| *length > 0.0 && length.is_finite())
        .collect();
    // Prefer a long continuous portion of the connection over a short elbow.
    segments.sort_by(|a, b| b.2.total_cmp(&a.2));
    let (preferred_a, preferred_b, _) = *segments.first()?;
    let anchor = [
        (preferred_a[0] + preferred_b[0]) * 0.5,
        (preferred_a[1] + preferred_b[1]) * 0.5,
    ];
    let width = ideal_width(label);
    let obstacles = || cards.iter().chain(chips);
    let best = std::cell::Cell::new(None::<(f32, Rect)>);
    let offer = |x: f32, y: f32, w: f32| {
        let score = (x - anchor[0]).hypot(y - anchor[1]) + (width - w) * 0.44;
        if best.get().is_some_and(|(old, _)| score >= old) {
            return;
        }
        let chip = Rect(x - w * 0.5, y - HEIGHT * 0.5, w, HEIGHT);
        if chip.valid() && obstacles().all(|other| chip.separated(*other)) {
            best.set(Some((score, chip)));
        }
    };

    for (a, b, _) in segments.iter().take(8) {
        for p in [0.5, 0.25, 0.75, 0.0, 1.0] {
            let x = a[0] + (b[0] - a[0]) * p;
            let y = a[1] + (b[1] - a[1]) * p;
            for dx in [0.0, -LANE, LANE] {
                for dy in [
                    0.0,
                    -LANE,
                    LANE,
                    -2.0 * LANE,
                    2.0 * LANE,
                    -3.0 * LANE,
                    3.0 * LANE,
                ] {
                    for w in [width, (width * 0.75).max(MIN_WIDTH), MIN_WIDTH] {
                        offer(x + dx, y + dy, w);
                    }
                }
            }
        }
    }
    // At vanishing horizontal gaps, a compact label can instead fit in a
    // vertical lane. Include all cards, rather than only endpoints/boxes at Y.
    if best.get().is_none() && !cards.is_empty() {
        let top = obstacles().map(|r| r.1).fold(f32::INFINITY, f32::min);
        let bottom = obstacles()
            .map(|r| r.1 + r.3)
            .fold(f32::NEG_INFINITY, f32::max);
        let edge_min = route.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        let edge_max = route.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
        // Do not place an unrelated-looking control arbitrarily far from its
        // line, even in an exceptionally dense graph.
        for y in [
            top - CLEARANCE - HEIGHT * 0.5,
            bottom + CLEARANCE + HEIGHT * 0.5,
        ] {
            if y >= edge_min - 4.0 * LANE && y <= edge_max + 4.0 * LANE {
                offer(anchor[0], y, MIN_WIDTH);
            }
        }
    }
    best.get().map(|(_, rect)| rect)
}

#[cfg(test)]
mod tests {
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
}
