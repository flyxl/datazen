//! Draw dashed polyline strokes only over their visible span. Preserve the
//! pattern phase across elbows and across the clipped part of long routes.
use super::GraphViewport;
use rune::{Color, Shape};

#[derive(Clone, Copy)]
pub struct DashedEdge {
    pub color: Color,
    pub on: f32,
    pub off: f32,
}

impl DashedEdge {
    pub(super) fn stroke(
        &self,
        points: &[[f32; 2]],
        width: f32,
        ink: Color,
        camera: GraphViewport,
        origin: [f32; 2],
        viewport: Option<[f32; 2]>,
    ) -> Shape {
        let mut shape = Shape::new();
        let period = f64::from(self.on + self.off);
        if period <= 0.0 || camera.zoom <= 0.0 {
            return shape;
        }
        let mut phase = 0.0;
        for pair in points.windows(2) {
            let start = pair[0].map(f64::from);
            let delta = [
                f64::from(pair[1][0]) - start[0],
                f64::from(pair[1][1]) - start[1],
            ];
            let length = delta[0].hypot(delta[1]);
            if length <= 0.0 || !length.is_finite() {
                continue;
            }
            let direction = delta.map(|v| v / length);
            let mut first = 0.0_f64;
            let mut last = length;
            if let Some(size) = viewport {
                for axis in 0..2 {
                    let pan = [camera.pan_x, camera.pan_y][axis];
                    let min = f64::from((-pan - width) / camera.zoom - origin[axis]) - start[axis];
                    let max = f64::from((size[axis] - pan + width) / camera.zoom - origin[axis])
                        - start[axis];
                    let d = direction[axis];
                    if d == 0.0 {
                        if min > 0.0 || max < 0.0 {
                            last = -1.0;
                        }
                    } else {
                        first = first.max((min / d).min(max / d));
                        last = last.min((min / d).max(max / d));
                    }
                }
            }
            let mut offset = first - (phase + first).rem_euclid(period);
            let point = |s: f64| {
                [
                    (start[0] + direction[0] * s) as f32,
                    (start[1] + direction[1] * s) as f32,
                ]
            };
            while offset < last {
                let a = offset.max(first);
                let b = (offset + f64::from(self.on)).min(last);
                if a < b {
                    shape = shape.stroke(vec![point(a), point(b)], width, ink);
                }
                let next = offset + period;
                if next <= offset {
                    break;
                }
                offset = next;
            }
            phase = (phase + length).rem_euclid(period);
        }
        shape
    }
}
