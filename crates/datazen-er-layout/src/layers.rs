use super::{Arc, Direction, LayoutError, Node, Options, PlacedNode, MAX_DUMMIES};
use std::collections::BTreeMap;

mod placement;
mod rank;

/// Undirected components form independently laid out blocks. Loops are not
/// in the layering arcs, so a single table with a self-reference is isolated.
fn components(count: usize, arcs: &[Arc]) -> Vec<Vec<usize>> {
    let mut neighbors = vec![Vec::new(); count];
    for edge in arcs {
        neighbors[edge.from].push(edge.to);
        neighbors[edge.to].push(edge.from);
    }
    let mut seen = vec![false; count];
    let mut result = Vec::new();
    for seed in 0..count {
        if seen[seed] {
            continue;
        }
        seen[seed] = true;
        let mut work = vec![seed];
        let mut component = Vec::new();
        while let Some(i) = work.pop() {
            component.push(i);
            for &next in &neighbors[i] {
                if !seen[next] {
                    seen[next] = true;
                    work.push(next);
                }
            }
        }
        component.sort_unstable();
        result.push(component);
    }
    result
}

/// Greedy weighted feedback order. Keep taking known sinks/sources, then
/// break a cycle at the largest outgoing-minus-incoming score. On a tie use
/// canonical model order; reversed edges only affect the layout, not output.
fn acyclify(count: usize, edges: &[Arc]) -> Vec<Arc> {
    let mut alive = vec![true; count];
    let mut incoming = vec![0i64; count];
    let mut outgoing = incoming.clone();
    let mut neighbors = vec![Vec::new(); count];
    for &Arc { from, to, weight } in edges {
        let w = i64::from(weight);
        outgoing[from] += w;
        incoming[to] += w;
        neighbors[from].push((to, w, false));
        neighbors[to].push((from, w, true));
    }
    let mut left = Vec::new();
    let mut right = Vec::new();
    while left.len() + right.len() < count {
        let candidates = || (0..count).filter(|&i| alive[i]);
        let (v, right_side) = if let Some(sink) = candidates().find(|&i| outgoing[i] == 0) {
            (sink, true)
        } else if let Some(source) = candidates().find(|&i| incoming[i] == 0) {
            (source, false)
        } else {
            (
                candidates()
                    .max_by_key(|&i| (outgoing[i] - incoming[i], std::cmp::Reverse(i)))
                    .unwrap(),
                false,
            )
        };
        if right_side {
            right.push(v);
        } else {
            left.push(v);
        }
        alive[v] = false;
        for &(other, w, predecessor) in &neighbors[v] {
            if predecessor {
                outgoing[other] -= w;
            } else {
                incoming[other] -= w;
            }
        }
    }
    let mut order = vec![0; count];
    for (i, v) in left.into_iter().chain(right.into_iter().rev()).enumerate() {
        order[v] = i;
    }
    let mut pairs = BTreeMap::new();
    for &Arc {
        mut from,
        mut to,
        weight,
    } in edges
    {
        if order[from] > order[to] {
            std::mem::swap(&mut from, &mut to);
        }
        *pairs.entry((from, to)).or_default() += weight;
    }
    pairs
        .into_iter()
        .map(|((from, to), weight)| Arc { from, to, weight })
        .collect()
}

#[derive(Clone, Copy)]
struct Measure {
    primary: f64,
    cross: f64,
}

fn one_component(
    sizes: &[Measure],
    arcs: &[Arc],
    options: &Options,
) -> Result<Vec<(f64, f64)>, LayoutError> {
    let count = sizes.len();
    let arcs = acyclify(count, arcs);
    let ranks = rank::minimize_weighted_span(count, &arcs)?;
    let layer_count = ranks.iter().max().copied().unwrap_or(0) + 1;
    if layer_count > count + MAX_DUMMIES {
        return Err(LayoutError::RankLimit);
    }
    let mut layers = vec![Vec::new(); layer_count];
    for (i, &rank) in ranks.iter().enumerate() {
        layers[rank].push(i);
    }
    let mut pred = vec![Vec::new(); count];
    let mut succ = pred.clone();
    for Arc { from, to, weight } in arcs {
        let mut previous = from;
        for band in &mut layers[(ranks[from] + 1)..ranks[to]] {
            let next = pred.len();
            if next - count >= MAX_DUMMIES {
                return Err(LayoutError::RankLimit);
            }
            band.push(next);
            pred.push(vec![(previous, weight)]);
            succ.push(Vec::new());
            succ[previous].push((next, weight));
            previous = next;
        }
        pred[to].push((previous, weight));
        succ[previous].push((to, weight));
    }

    if layers.iter().any(|band| band.len() > 1024) {
        return Err(LayoutError::RankLimit);
    }
    let mut index = vec![0; pred.len()];
    for band in &layers {
        for (i, &v) in band.iter().enumerate() {
            index[v] = i;
        }
    }
    let mut score = vec![0.; pred.len()];
    let bary = |neighbors: &[(usize, u32)], index: &[usize], fallback: usize| {
        let weighted = neighbors
            .iter()
            .map(|&(v, w)| (index[v] as f64 * f64::from(w), f64::from(w)))
            .fold((0., 0.), |(s, q), (a, b)| (s + a, q + b));
        if weighted.1 == 0. {
            fallback as f64
        } else {
            weighted.0 / weighted.1
        }
    };
    let mut best = (crossings(&layers, &succ, &index), layers.clone());
    for sweep in 0..8 {
        for ordinal in 1..layer_count {
            let rank = if sweep % 2 == 0 {
                ordinal
            } else {
                layer_count - 1 - ordinal
            };
            let adj = if sweep % 2 == 0 { &pred } else { &succ };
            for &v in &layers[rank] {
                score[v] = bary(&adj[v], &index, index[v]);
            }
            layers[rank]
                .sort_by(|&a, &b| score[a].total_cmp(&score[b]).then(index[a].cmp(&index[b])));
            for (i, &v) in layers[rank].iter().enumerate() {
                index[v] = i;
            }
        }
        let current = crossings(&layers, &succ, &index);
        if current < best.0 {
            best = (current, layers.clone());
        }
    }
    let layers = best.1;
    let extent: Vec<_> = (0..pred.len())
        .map(|v| sizes.get(v).map_or(0., |s| s.cross))
        .collect();
    let compacted = placement::compact(&layers, &pred, &succ, &extent, count, options.node_spacing);
    let mut primary = 0.;
    let mut result = vec![(0., 0.); pred.len()];
    for band in layers {
        let span = band
            .iter()
            .filter_map(|&v| sizes.get(v).map(|s| s.primary))
            .fold(0., f64::max);
        for v in band {
            let size = sizes.get(v).copied().unwrap_or(Measure {
                primary: 0.,
                cross: 0.,
            });
            result[v] = (primary + (span - size.primary) * 0.5, compacted[v]);
        }
        primary += span + options.layer_spacing;
    }
    result.truncate(count);
    Ok(result)
}

// Count weighted adjacent-layer inversions. Delay insertion per predecessor
// to avoid counting edges that share a source; equal target order also is
// not a crossing. This lets the sweeps retain their best real drawing.
fn crossings(layers: &[Vec<usize>], succ: &[Vec<(usize, u32)>], index: &[usize]) -> u128 {
    let mut result = 0u128;
    for pair in layers.windows(2) {
        let mut tree = vec![0u128; pair[1].len() + 1];
        let mut seen = 0u128;
        for &v in &pair[0] {
            for &(target, w) in &succ[v] {
                let mut i = index[target] + 1;
                let mut upto = 0;
                while i > 0 {
                    upto += tree[i];
                    i &= i - 1;
                }
                result += (seen - upto) * u128::from(w);
            }
            for &(target, w) in &succ[v] {
                let mut i = index[target] + 1;
                while i < tree.len() {
                    tree[i] += u128::from(w);
                    i += i & i.wrapping_neg();
                }
                seen += u128::from(w);
            }
        }
    }
    result
}

pub(super) fn place(
    nodes: &[&Node],
    arcs: &[Arc],
    options: &Options,
) -> Result<Vec<PlacedNode>, LayoutError> {
    let mut output: Vec<_> = nodes
        .iter()
        .map(|node| PlacedNode {
            id: node.id.clone(),
            x: 0.,
            y: 0.,
            width: node.width,
            height: node.height,
        })
        .collect();
    let mut blocks = Vec::new();
    let mut local = vec![usize::MAX; nodes.len()];
    for component in components(nodes.len(), arcs) {
        for (i, &v) in component.iter().enumerate() {
            local[v] = i;
        }
        let subarcs: Vec<_> = arcs
            .iter()
            .filter_map(|&Arc { from, to, weight }| {
                (local[from] != usize::MAX).then(|| Arc {
                    from: local[from],
                    to: local[to],
                    weight,
                })
            })
            .collect();
        let sizes: Vec<_> = component
            .iter()
            .map(|&i| {
                let n = nodes[i];
                match options.direction {
                    Direction::Right => Measure {
                        primary: n.width,
                        cross: n.height,
                    },
                    Direction::Down => Measure {
                        primary: n.height,
                        cross: n.width,
                    },
                }
            })
            .collect();
        let placed = one_component(&sizes, &subarcs, options)?;
        let mut primary_span = 0.0_f64;
        let mut cross_span = 0.0_f64;
        for ((&i, &(primary, cross)), size) in component.iter().zip(&placed).zip(&sizes) {
            output[i].x = primary;
            output[i].y = cross;
            primary_span = primary_span.max(primary + size.primary);
            cross_span = cross_span.max(cross + size.cross);
            local[i] = usize::MAX;
        }
        blocks.push((component, primary_span, cross_span));
    }

    // Preserve the small-diagram strip. Pack larger sets of disconnected blocks
    // into shelves so fitting the canvas leaves room to read the nodes.
    let gap = options.component_spacing;
    let widest = blocks
        .iter()
        .map(|(_, width, _)| *width)
        .fold(0.0, f64::max);
    let area: f64 = blocks
        .iter()
        .map(|(_, width, height)| (width + gap) * (height + gap))
        .sum();
    let pack = blocks.len() >= 8;
    let limit = widest.max((area * 1.6).sqrt());
    let (mut primary, mut cross, mut shelf_height) = (0.0, 0.0, 0.0_f64);
    for (component, width, height) in blocks {
        if primary > 0.0 && (!pack || primary + width > limit) {
            primary = 0.0;
            cross += shelf_height + gap;
            shelf_height = 0.0;
        }
        for i in component {
            let p = options.margin + primary + output[i].x;
            let c = options.margin + cross + output[i].y;
            (output[i].x, output[i].y) = match options.direction {
                Direction::Right => (p, c),
                Direction::Down => (c, p),
            };
        }
        primary += width + gap;
        shelf_height = shelf_height.max(height);
    }
    Ok(output)
}
