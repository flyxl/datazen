//! Orthogonal routing for the DataZen layered ER profile, not a general ELK router.
//! Coordinates are expressed in rank/cross-rank order, so exactly the same
//! channels and tie-breaking apply to both layout directions.
use crate::{Direction, LayoutError, Options, PlacedNode, Point};
use std::{cmp::Ordering, collections::BinaryHeap};

const MAX_TRACK_TRIALS: usize = 32;
const MAX_GRID_POINTS: usize = 262_144;

#[derive(Clone, Copy)]
struct Rect {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

impl Rect {
    fn normalized(node: &PlacedNode, direction: Direction) -> Self {
        match direction {
            Direction::Right => Self {
                left: node.x,
                right: node.x + node.width,
                top: node.y,
                bottom: node.y + node.height,
            },
            Direction::Down => Self {
                left: node.y,
                right: node.y + node.height,
                top: node.x,
                bottom: node.x + node.width,
            },
        }
    }

    fn padded(self, spacing: f64) -> Self {
        Self {
            left: self.left - spacing,
            right: self.right + spacing,
            top: self.top - spacing,
            bottom: self.bottom + spacing,
        }
    }

    /// Touching a clearance boundary, including at a corner, is legal.
    fn crosses(self, a: Point, b: Point) -> bool {
        if a.y == b.y {
            self.top < a.y
                && a.y < self.bottom
                && a.x.min(b.x).max(self.left) < a.x.max(b.x).min(self.right)
        } else if a.x == b.x {
            self.left < a.x
                && a.x < self.right
                && a.y.min(b.y).max(self.top) < a.y.max(b.y).min(self.bottom)
        } else {
            true
        }
    }
}

fn swap(p: Point, direction: Direction) -> Point {
    match direction {
        Direction::Right => p,
        Direction::Down => Point { x: p.y, y: p.x },
    }
}
fn point(x: f64, y: f64) -> Point {
    Point { x, y }
}
fn search_failed() -> LayoutError {
    LayoutError::RoutingUnavailable
}
fn clear(rects: &[Rect], path: &[Point]) -> bool {
    path.windows(2)
        .all(|w| !rects.iter().any(|r| r.crosses(w[0], w[1])))
}
fn manhattan(a: Point, b: Point) -> f64 {
    (a.x - b.x).abs() + (a.y - b.y).abs()
}
fn ordered_unique(values: &mut Vec<f64>) {
    values.sort_unstable_by(f64::total_cmp);
    values.dedup_by(|a, b| a == b);
}

fn simplify(points: impl IntoIterator<Item = Point>) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    for p in points {
        if out.last() == Some(&p) {
            continue;
        }
        if let [.., a, b] = out.as_slice() {
            // Do not remove a collinear reversal: it may protect a fixed port.
            if (a.x == b.x && b.x == p.x && (b.y - a.y) * (p.y - b.y) > 0.0)
                || (a.y == b.y && b.y == p.y && (b.x - a.x) * (p.x - b.x) > 0.0)
            {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}

/// Candidate channels at the centers of the real free intervals between
/// occupied rank projections. Do not insert fictitious ranks or move ports.
fn rank_tracks(rects: &[Rect], start: Point, finish: Point) -> Vec<f64> {
    let mut spans: Vec<_> = rects.iter().map(|r| (r.left, r.right)).collect();
    spans.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut tracks = Vec::new();
    if let Some(&(first_left, first_right)) = spans.first() {
        let lo = start.x.min(finish.x);
        let hi = start.x.max(finish.x);
        let mid = lo + (hi - lo) / 2.0;
        let mut right = first_right;
        if mid <= first_left {
            tracks.push(mid);
        }
        for (left, end) in spans.into_iter().skip(1) {
            if right < left {
                let a = right.max(lo);
                let b = left.min(hi);
                if a <= b {
                    tracks.push(a + (b - a) / 2.0);
                }
            }
            right = right.max(end);
        }
        if mid > right {
            tracks.push(mid);
        }
        tracks.sort_unstable_by(|a, b| {
            (a - mid)
                .abs()
                .total_cmp(&(b - mid).abs())
                .then(a.total_cmp(b))
        });
    }
    tracks
}

fn fast_path(rects: &[Rect], start: Point, finish: Point, padding: f64) -> Option<Vec<Point>> {
    if (start.x == finish.x || start.y == finish.y) && clear(rects, &[start, finish]) {
        return Some(vec![start, finish]);
    }

    if start.x <= finish.x {
        let mut candidates = rank_tracks(rects, start, finish);
        // When ranks overlap in projection, try remaining elbow channels.
        candidates.extend([start.x + (finish.x - start.x) / 2.0, start.x, finish.x]);
        for x in candidates.into_iter().take(MAX_TRACK_TRIALS) {
            let path = [start, point(x, start.y), point(x, finish.y), finish];
            if clear(rects, &path) {
                return Some(path.to_vec());
            }
        }
    }

    // Return edges and self loops prefer a near, unobstructed cross-rank
    // channel; deterministic outer tracks also cover wide obstacles.
    let mut cross: Vec<_> = rects.iter().flat_map(|r| [r.top, r.bottom]).collect();
    ordered_unique(&mut cross);
    let outer = [
        cross.first().copied()? - padding,
        cross.last().copied()? + padding,
    ];
    let cost = |y: f64| (start.y - y).abs() + (finish.y - y).abs();
    cross.sort_unstable_by(|a, b| cost(*a).total_cmp(&cost(*b)).then(a.total_cmp(b)));
    for y in cross.into_iter().take(MAX_TRACK_TRIALS).chain(outer) {
        let path = [start, point(start.x, y), point(finish.x, y), finish];
        if clear(rects, &path) {
            return Some(path.to_vec());
        }
    }
    None
}

/// Segment masks for the coordinate-compressed visibility grid. Each
/// rectangle adds blockers along its interior rows/columns; edges lying
/// exactly on the expanded rectangle boundary remain traversable.
fn edge_masks(
    rects: &[Rect],
    xs: &[f64],
    ys: &[f64],
) -> Result<(Vec<bool>, Vec<bool>), LayoutError> {
    let len = xs.len().checked_mul(ys.len()).ok_or_else(search_failed)?;
    if len > MAX_GRID_POINTS {
        return Err(search_failed());
    }
    let bounds: Vec<_> = rects
        .iter()
        .map(|r| {
            (
                xs.partition_point(|x| *x < r.left),
                xs.partition_point(|x| *x < r.right),
                ys.partition_point(|y| *y < r.top),
                ys.partition_point(|y| *y < r.bottom),
            )
        })
        .collect();

    let mut horizontal = vec![false; len];
    let mut vertical = vec![false; len];
    let mut diff_x = vec![0_i32; xs.len()];
    let mut diff_y = vec![0_i32; ys.len()];
    for y in 0..ys.len() {
        diff_x.fill(0);
        for &(l, r, t, b) in &bounds {
            if t < y && y < b {
                diff_x[l] += 1;
                diff_x[r] -= 1;
            }
        }
        let mut occupied = 0;
        for x in 0..xs.len() - 1 {
            occupied += diff_x[x];
            horizontal[y * xs.len() + x] = occupied == 0;
        }
    }
    for x in 0..xs.len() {
        diff_y.fill(0);
        for &(l, r, t, b) in &bounds {
            if l < x && x < r {
                diff_y[t] += 1;
                diff_y[b] -= 1;
            }
        }
        let mut occupied = 0;
        for y in 0..ys.len() - 1 {
            occupied += diff_y[y];
            vertical[y * xs.len() + x] = occupied == 0;
        }
    }
    Ok((horizontal, vertical))
}

#[derive(Clone, Copy)]
struct Visit {
    priority: f64,
    distance: f64,
    state: usize,
}

impl Ord for Visit {
    fn cmp(&self, other: &Self) -> Ordering {
        // BinaryHeap is a max-heap; reverse all score and tie comparisons.
        other.priority.total_cmp(&self.priority)
            .then(other.distance.total_cmp(&self.distance))
            .then(other.state.cmp(&self.state))
    }
}
impl PartialOrd for Visit {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Visit {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Visit {}

fn grid_path(
    rects: &[Rect],
    start: Point,
    finish: Point,
    padding: f64,
) -> Result<Vec<Point>, LayoutError> {
    let mut xs = vec![start.x, finish.x];
    let mut ys = vec![start.y, finish.y];
    for r in rects {
        xs.extend([r.left, r.right]);
        ys.extend([r.top, r.bottom]);
    }
    ordered_unique(&mut xs);
    ordered_unique(&mut ys);
    xs.insert(0, xs[0] - padding);
    xs.push(xs[xs.len() - 1] + padding);
    ys.insert(0, ys[0] - padding);
    ys.push(ys[ys.len() - 1] + padding);
    let nx = xs.len();
    let ny = ys.len();
    let (horizontal, vertical) = edge_masks(rects, &xs, &ys)?;
    let vertex = |p: Point| {
        ys.partition_point(|a| *a < p.y) * nx + xs.partition_point(|a| *a < p.x)
    };
    let coord = |v: usize| point(xs[v % nx], ys[v / nx]);
    let source = vertex(start) * 2; // first segment arrives horizontally from the fixed source port
    let target = vertex(finish);
    let bend_cost = padding * 2.0;
    let mut frontier = BinaryHeap::new();
    let mut distance = vec![f64::INFINITY; horizontal.len() * 2];
    let mut previous = vec![usize::MAX; distance.len()];
    distance[source] = 0.0;
    frontier.push(Visit {
        priority: manhattan(start, finish),
        distance: 0.0,
        state: source,
    });
    let mut best_terminal = None;
    let mut best_cost = f64::INFINITY;

    while let Some(v) = frontier.pop() {
        if v.distance != distance[v.state] {
            continue;
        }
        if v.priority > best_cost {
            break;
        }
        let i = v.state / 2;
        let axis = v.state % 2;
        if i == target {
            let cost = v.distance + if axis == 1 { bend_cost } else { 0.0 };
            if cost < best_cost {
                best_cost = cost;
                best_terminal = Some(v.state);
            }
            continue;
        }
        let x = i % nx;
        let y = i / nx;
        let adjacent = [
            (x > 0 && horizontal[i.saturating_sub(1)], i.wrapping_sub(1), 0),
            (x + 1 < nx && horizontal[i], i + 1, 0),
            (y > 0 && vertical[i.saturating_sub(nx)], i.wrapping_sub(nx), 1),
            (y + 1 < ny && vertical[i], i + nx, 1),
        ];
        for (open, neighbor, next_axis) in adjacent {
            if !open {
                continue;
            }
            let next = neighbor * 2 + next_axis;
            let p = coord(neighbor);
            let step = manhattan(coord(i), p) + if axis != next_axis { bend_cost } else { 0.0 };
            let candidate = v.distance + step;
            if candidate < distance[next] {
                distance[next] = candidate;
                previous[next] = v.state;
                frontier.push(Visit {
                    priority: candidate + manhattan(p, finish),
                    distance: candidate,
                    state: next,
                });
            }
        }
    }

    let mut current = best_terminal.ok_or_else(search_failed)?;
    let mut points = vec![finish];
    while current != source {
        current = previous[current];
        if current == usize::MAX {
            return Err(search_failed());
        }
        points.push(coord(current / 2));
    }
    points.reverse();
    Ok(points)
}

/// Fixed source and target leads point downrank before the channel is picked.
/// Return edges and self loops still use the actual declared sides instead of
/// reversing their displayed identity. Identical parallel ports intentionally
/// share one deterministic centerline; different ports keep distinct leads.
pub(crate) fn route(
    nodes: &[PlacedNode],
    from: usize,
    to: usize,
    start: Point,
    finish: Point,
    options: &Options,
) -> Result<Vec<Point>, LayoutError> {
    let start = swap(start, options.direction);
    let finish = swap(finish, options.direction);
    let rects: Vec<_> = nodes
        .iter()
        .map(|n| Rect::normalized(n, options.direction))
        .collect();
    let a = rects.get(from).ok_or_else(search_failed)?;
    let b = rects.get(to).ok_or_else(search_failed)?;
    let on_side = |p: Point, side: f64, lo: f64, hi: f64| {
        p.x == side && p.y.is_finite() && (lo..=hi).contains(&p.y)
    };
    if !on_side(start, a.right, a.top, a.bottom) || !on_side(finish, b.left, b.top, b.bottom) {
        return Err(search_failed());
    }
    let padding = (options.node_spacing.min(options.layer_spacing) / 4.0).min(6.0);
    if !padding.is_finite() || padding <= 0.0 {
        return Err(search_failed());
    }
    let exit = point(start.x + padding, start.y);
    let entry = point(finish.x - padding, finish.y);
    let obstacles: Vec<_> = rects.iter().map(|r| r.padded(padding)).collect();
    if obstacles.iter().enumerate().any(|(i, r)| {
        (i != from && r.crosses(start, exit)) || (i != to && r.crosses(entry, finish))
    }) {
        return Err(search_failed());
    }

    let body = match fast_path(&obstacles, exit, entry, padding) {
        Some(body) => body,
        None => grid_path(&obstacles, exit, entry, padding)?,
    };
    let path = simplify(std::iter::once(start).chain(body).chain(std::iter::once(finish)));
    if path.len() < 2 || !clear(&rects, &path) {
        return Err(search_failed());
    }
    Ok(path.into_iter().map(|p| swap(p, options.direction)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, x: f64, y: f64, width: f64, height: f64) -> PlacedNode {
        PlacedNode { id: id.into(), x, y, width, height }
    }

    fn verify(nodes: &[PlacedNode], mode: Direction, result: &[Point], start: Point, end: Point) {
        assert_eq!(result.first(), Some(&start));
        assert_eq!(result.last(), Some(&end));
        let pts: Vec<_> = result.iter().copied().map(|p| swap(p, mode)).collect();
        assert!(pts[1].x > pts[0].x);
        assert!(pts[pts.len() - 2].x < pts[pts.len() - 1].x);
        assert!(pts.windows(2).all(|w| w[0] != w[1] && (w[0].x == w[1].x || w[0].y == w[1].y)));
        let rects: Vec<_> = nodes.iter().map(|n| Rect::normalized(n, mode)).collect();
        assert!(clear(&rects, &pts));
    }

    #[test]
    fn forward_orthogonal_route_uses_real_rank_gap() {
        let nodes = [node("a", 0.0, 0.0, 30.0, 24.0), node("b", 100.0, 60.0, 40.0, 20.0)];
        let (start, end) = (point(30.0, 3.0), point(100.0, 78.0));
        let result = route(&nodes, 0, 1, start, end, &Options::default()).unwrap();
        assert_eq!(result, [start, point(65.0, 3.0), point(65.0, 78.0), end]);
        verify(&nodes, Direction::Right, &result, start, end);
    }

    #[test]
    fn long_edge_with_intermediate_obstacles_keeps_fixed_ports_and_spacing() {
        let nodes = [
            node("a", 0.0, 60.0, 40.0, 50.0),
            node("m1", 110.0, 48.0, 50.0, 70.0),
            node("m2", 230.0, 43.0, 55.0, 65.0),
            node("z", 350.0, 65.0, 40.0, 40.0),
        ];
        let (start, end) = (point(40.0, 85.0), point(350.0, 80.0));
        let options = Options::default();
        let path = route(&nodes, 0, 3, start, end, &options).unwrap();
        verify(&nodes, Direction::Right, &path, start, end);
        let internal: Vec<_> = nodes[1..3]
            .iter()
            .map(|n| Rect::normalized(n, Direction::Right).padded(6.0))
            .collect();
        assert!(clear(&internal, &path));
        assert_ne!(path, route(&nodes, 0, 3, point(40.0, 93.0), end, &options).unwrap());
        assert_eq!(path, route(&nodes, 0, 3, start, end, &options).unwrap());
    }

    #[test]
    fn self_and_backward_edges_keep_direction_and_avoid_box_interiors() {
        let nodes = [node("a", 0.0, 0.0, 25.0, 25.0), node("b", 120.0, 4.0, 25.0, 25.0)];
        for (from, to, start, end) in [
            (1, 0, point(145.0, 16.0), point(0.0, 9.0)),
            (0, 0, point(25.0, 25.0), point(0.0, 0.0)),
        ] {
            let opts = Options::default();
            let result = route(&nodes, from, to, start, end, &opts).unwrap();
            verify(&nodes, Direction::Right, &result, start, end);
            assert!(result.len() >= 6);
            assert_eq!(result, route(&nodes, from, to, start, end, &opts).unwrap());
        }
    }

    #[test]
    fn down_direction_is_transpose_of_same_rank_channels() {
        let a = [node("a", 0.0, 20.0, 20.0, 24.0), node("b", 90.0, 64.0, 30.0, 40.0)];
        let transposed: Vec<_> = a.iter().map(|n| node(&n.id, n.y, n.x, n.height, n.width)).collect();
        let (p, q) = (point(20.0, 33.0), point(90.0, 71.0));
        let right = route(&a, 0, 1, p, q, &Options::default()).unwrap();
        let opts = Options { direction: Direction::Down, ..Options::default() };
        let (u, v) = (swap(p, Direction::Down), swap(q, Direction::Down));
        let down = route(&transposed, 0, 1, u, v, &opts).unwrap();
        verify(&transposed, Direction::Down, &down, u, v);
        assert_eq!(down, right.into_iter().map(|p| swap(p, Direction::Down)).collect::<Vec<_>>());
    }

    #[test]
    fn visibility_search_rounds_corners_without_crossing_rectangles() {
        let r = [
            Rect { left: 20.0, right: 40.0, top: -40.0, bottom: 30.0 },
            Rect { left: 65.0, right: 85.0, top: 15.0, bottom: 80.0 },
        ];
        let (s, t) = (point(0.0, 10.0), point(105.0, 60.0));
        let path = grid_path(&r, s, t, 6.0).unwrap();
        assert_eq!(path.first(), Some(&s));
        assert_eq!(path.last(), Some(&t));
        assert!(clear(&r, &path));
        assert!(simplify(path.clone()).len() >= 4);
        assert_eq!(path, grid_path(&r, s, t, 6.0).unwrap());
    }
}
