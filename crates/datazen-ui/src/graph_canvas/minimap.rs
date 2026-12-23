//! Math for the reusable viewport navigator. It uses the same world extents
//! and card dimensions as fit, anchors, and dragging.
use super::{GraphMetrics, GraphNode, GraphViewport, GraphViewportPolicy};

#[derive(Clone, Copy)]
pub(super) struct Minimap {
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) offset: [f32; 2],
    pub(super) scale: f32,
    pub(super) size: [f32; 2],
}
impl Minimap {
    pub(super) fn new(nodes: &[GraphNode], metrics: GraphMetrics, size: [f32; 2]) -> Option<Self> {
        let first = nodes.first()?;
        let mut left = first.position.x;
        let mut top = first.position.y;
        let mut right = left;
        let mut bottom = top;
        for node in nodes {
            let p = node.position;
            left = left.min(p.x);
            top = top.min(p.y);
            right = right.max(p.x + metrics.width);
            bottom = bottom.max(p.y + node.height_with(metrics));
        }
        let extent = [(right - left).max(1.0), (bottom - top).max(1.0)];
        if ![left, top, right, bottom, size[0], size[1]]
            .iter()
            .all(|n| n.is_finite())
            || size[0] <= 20.0
            || size[1] <= 20.0
        {
            return None;
        }
        let scale = ((size[0] - 20.0) / extent[0]).min((size[1] - 20.0) / extent[1]);
        Some(Self {
            left,
            top,
            offset: [
                (size[0] - extent[0] * scale) * 0.5,
                (size[1] - extent[1] * scale) * 0.5,
            ],
            scale,
            size,
        })
    }

    pub(super) fn project(self, world: [f32; 2]) -> [f32; 2] {
        [
            self.offset[0] + (world[0] - self.left) * self.scale,
            self.offset[1] + (world[1] - self.top) * self.scale,
        ]
    }

    pub(super) fn center(
        self,
        map_point: [f32; 2],
        viewport_size: [f32; 2],
        zoom: f32,
        policy: GraphViewportPolicy,
    ) -> Option<GraphViewport> {
        if !map_point
            .iter()
            .chain(viewport_size.iter())
            .all(|n| n.is_finite())
            || viewport_size.iter().any(|&n| n <= 0.0)
            || !zoom.is_finite()
        {
            return None;
        }
        let (min, max) = policy.limits();
        let zoom = zoom.clamp(min, max);
        let world = [
            self.left + (map_point[0].clamp(0.0, self.size[0]) - self.offset[0]) / self.scale,
            self.top + (map_point[1].clamp(0.0, self.size[1]) - self.offset[1]) / self.scale,
        ];
        Some(GraphViewport {
            pan_x: viewport_size[0] * 0.5 - world[0] * zoom,
            pan_y: viewport_size[1] * 0.5 - world[1] * zoom,
            zoom,
        })
    }

    pub(super) fn rectangle(self, viewport: GraphViewport, size: [f32; 2]) -> Option<[f32; 4]> {
        let zoom = viewport.zoom;
        if zoom <= 0.0 || !zoom.is_finite() || size.iter().any(|n| !n.is_finite() || *n <= 0.0) {
            return None;
        }
        let [x, y] = self.project([-viewport.pan_x / zoom, -viewport.pan_y / zoom]);
        let [r, b] = [
            x + size[0] * self.scale / zoom,
            y + size[1] * self.scale / zoom,
        ];
        let [l, t, r, b] = [
            x.clamp(1.5, self.size[0] - 1.5),
            y.clamp(1.5, self.size[1] - 1.5),
            r.clamp(1.5, self.size[0] - 1.5),
            b.clamp(1.5, self.size[1] - 1.5),
        ];
        (r > l && b > t).then_some([l, t, r - l, b - t])
    }
}
