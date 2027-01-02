use super::{GraphAnchor, GraphEdge, GraphMetrics, GraphNode, GraphView};

pub fn edge_points(view: &GraphView, edge: &GraphEdge) -> Option<Vec<[f32; 2]>> {
    edge_points_with(view, edge, GraphMetrics::default())
}

pub fn edge_points_with(
    view: &GraphView,
    edge: &GraphEdge,
    metrics: GraphMetrics,
) -> Option<Vec<[f32; 2]>> {
    let from = unique_node(view, &edge.from.node)?;
    let to = unique_node(view, &edge.to.node)?;
    let ay = anchor_y(from, &edge.from, metrics)?;
    let by = anchor_y(to, &edge.to, metrics)?;
    if from.id == to.id {
        let x = from.position.x + metrics.width;
        let y = if (by - ay).abs() < 1.0 { by + 8.0 } else { by };
        return Some(vec![[x, ay], [x + 25.0, ay], [x + 25.0, y], [x, y]]);
    }
    let forward = from.position.x <= to.position.x;
    let (a, b) = if forward {
        (from.position.x + metrics.width, to.position.x)
    } else {
        (from.position.x, to.position.x + metrics.width)
    };
    let sign = if forward { 1.0 } else { -1.0 };
    if (b - a) * sign >= 28.0 {
        let mid = (a + b) * 0.5;
        return Some(vec![[a, ay], [mid, ay], [mid, by], [b, by]]);
    }
    let y = from.position.y.min(to.position.y) - 16.0;
    Some(vec![
        [a, ay],
        [a + sign * 12.0, ay],
        [a + sign * 12.0, y],
        [b - sign * 12.0, y],
        [b - sign * 12.0, by],
        [b, by],
    ])
}
pub(super) fn edge_arrow(points: &[[f32; 2]]) -> [[f32; 2]; 3] {
    let [x, y] = points[points.len() - 1];
    let [px, py] = points[points.len() - 2];
    let [dx, dy] = [x - px, y - py];
    let length = dx.hypot(dy).max(f32::EPSILON);
    let [ux, uy] = [dx / length, dy / length];
    let [bx, by] = [x - ux * 7.0, y - uy * 7.0];
    [
        [x, y],
        [bx - uy * 3.5, by + ux * 3.5],
        [bx + uy * 3.5, by - ux * 3.5],
    ]
}

pub(super) fn unique_node<'a>(view: &'a GraphView, id: &str) -> Option<&'a GraphNode> {
    let mut iter = view.nodes.iter().filter(|n| n.id == id);
    let found = iter.next()?;
    iter.next().is_none().then_some(found)
}
pub(super) fn anchor_y(
    node: &GraphNode,
    anchor: &GraphAnchor,
    metrics: GraphMetrics,
) -> Option<f32> {
    Some(node.position.y + graph_anchor_offset(node, anchor, metrics)?)
}

pub(crate) fn graph_anchor_offset(
    node: &GraphNode,
    anchor: &GraphAnchor,
    metrics: GraphMetrics,
) -> Option<f32> {
    graph_column_offset(node, anchor.column.as_deref(), metrics)
}

pub(super) fn graph_column_offset(
    node: &GraphNode,
    column: Option<&str>,
    metrics: GraphMetrics,
) -> Option<f32> {
    let y = if let Some(name) = column {
        let mut rows = node
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| c.id == name);
        let (i, _) = rows.next()?;
        if rows.next().is_some() {
            return None;
        }
        if node.summary.is_some() {
            metrics.header * 0.5
        } else {
            metrics.header + metrics.row * (i as f32 + 0.5)
        }
    } else {
        metrics.header * 0.5
    };
    Some(y)
}

pub(super) fn contains([x, y, w, h]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    w > 0.0 && h > 0.0 && px >= x && px <= x + w && py >= y && py <= y + h
}

#[cfg(test)]
mod tests;
