//! Camera bounds and world-to-viewport transforms for graph consumers.
//! The renderer and interaction reducer own events; this module owns only
//! the viewport policy, zoom/pan computation and fitting to scene extents.
use super::{GraphMetrics, GraphNode};
use std::collections::HashMap;

const MIN_ZOOM: f32 = 0.3;
const MAX_ZOOM: f32 = 2.0;

/// Keep ER's React Flow camera contract separate from every other consumer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphViewportPolicy {
    #[default]
    Standard,
    EntityRelationship,
}
impl GraphViewportPolicy {
    pub(super) fn limits(self) -> (f32, f32) {
        match self {
            Self::Standard => (MIN_ZOOM, MAX_ZOOM),
            Self::EntityRelationship => (0.1, 10.0),
        }
    }

    pub(super) fn wheel(
        self,
        viewport: GraphViewport,
        modified: bool,
        delta: [f32; 2],
        at: [f32; 2],
    ) -> GraphViewport {
        if self == Self::EntityRelationship || modified {
            viewport.zoom_for(self, (-delta[1] * 0.003).exp(), at[0], at[1])
        } else {
            GraphViewport {
                pan_x: viewport.pan_x - delta[0],
                pan_y: viewport.pan_y - delta[1],
                ..viewport
            }
        }
    }

    fn fit_padding(self, extent: f32) -> f32 {
        if self == Self::EntityRelationship {
            // XYFlow fitView default padding .1, on each side.
            ((extent - extent / 1.1) * 0.5).floor()
        } else {
            24.0
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphViewport {
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
}

impl Default for GraphViewport {
    fn default() -> Self {
        Self {
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
        }
    }
}
impl GraphViewport {
    pub fn zoom_at(self, factor: f32, x: f32, y: f32) -> Self {
        self.zoom_for(GraphViewportPolicy::Standard, factor, x, y)
    }
    pub fn zoom_for(self, policy: GraphViewportPolicy, factor: f32, x: f32, y: f32) -> Self {
        if !factor.is_finite() || factor <= 0.0 {
            return self;
        }
        let (min, max) = policy.limits();
        let old = self.zoom.clamp(min, max);
        let zoom = (old * factor).clamp(min, max);
        let ratio = zoom / old;
        Self {
            zoom,
            pan_x: x - (x - self.pan_x) * ratio,
            pan_y: y - (y - self.pan_y) * ratio,
        }
    }
    pub fn fit(size: [f32; 2], nodes: &[GraphNode]) -> Self {
        Self::fit_with(size, nodes, GraphMetrics::default())
    }
    pub fn fit_with(size: [f32; 2], nodes: &[GraphNode], metrics: GraphMetrics) -> Self {
        Self::fit_for(GraphViewportPolicy::Standard, size, nodes, metrics)
    }
    pub fn fit_for(
        policy: GraphViewportPolicy,
        size: [f32; 2],
        nodes: &[GraphNode],
        metrics: GraphMetrics,
    ) -> Self {
        Self::fit_bounds(policy, size, nodes, metrics, std::iter::empty())
    }
    pub(crate) fn fit_graph(
        policy: GraphViewportPolicy,
        size: [f32; 2],
        nodes: &[GraphNode],
        metrics: GraphMetrics,
        routes: &HashMap<String, Vec<[f32; 2]>>,
    ) -> Self {
        Self::fit_bounds(
            policy,
            size,
            nodes,
            metrics,
            routes.values().flatten().copied(),
        )
    }
    fn fit_bounds(
        policy: GraphViewportPolicy,
        size: [f32; 2],
        nodes: &[GraphNode],
        metrics: GraphMetrics,
        points: impl Iterator<Item = [f32; 2]>,
    ) -> Self {
        let Some(n) = nodes.first() else {
            return Self::default();
        };
        let (mut l, mut t, mut r, mut b) = (n.position.x, n.position.y, n.position.x, n.position.y);
        for n in nodes {
            l = l.min(n.position.x);
            t = t.min(n.position.y);
            r = r.max(n.position.x + metrics.width);
            b = b.max(n.position.y + n.height_with(metrics));
        }
        for [x, y] in points {
            l = l.min(x);
            t = t.min(y);
            r = r.max(x);
            b = b.max(y);
        }
        let [w, h] = size;
        if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
            return Self::default();
        }
        let [px, py] = [policy.fit_padding(w), policy.fit_padding(h)];
        let (min, max) = policy.limits();
        let zoom = ((w - 2.0 * px).max(1.0) / (r - l).max(1.0))
            .min((h - 2.0 * py).max(1.0) / (b - t).max(1.0))
            .clamp(min, max);
        let mut pan_x = (w - (r + l) * zoom) * 0.5;
        let mut pan_y = (h - (b + t) * zoom) * 0.5;
        if policy == GraphViewportPolicy::EntityRelationship {
            // The reference compensates only for a side whose actual fit
            // padding fell short (normally zero except at the clamp).
            let [left, right, top, bottom] = [
                (l * zoom + pan_x).floor(),
                (w - r * zoom - pan_x).floor(),
                (t * zoom + pan_y).floor(),
                (h - b * zoom - pan_y).floor(),
            ];
            pan_x += (px - left).max(0.0) - (px - right).max(0.0);
            pan_y += (py - top).max(0.0) - (py - bottom).max(0.0);
        }
        Self { zoom, pan_x, pan_y }
    }
}

#[cfg(test)]
mod tests;
