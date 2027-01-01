//! Pure graph event vocabulary and the owner-scoped gesture reducer.
//! The Rune adapter paints and dispatches actions; this reducer owns transient
//! drag, anchor hit, link preview, viewport gesture and owner state.
use super::geometry::contains;
use super::{
    GraphAnchor, GraphLinkPreview, GraphNode, GraphPoint, GraphViewport, GraphViewportPolicy,
};
use std::{collections::HashMap, rc::Rc};

#[derive(Clone, Debug, PartialEq)]
pub enum GraphAction {
    Select {
        node: String,
    },
    OpenNode {
        node: String,
    },
    ToggleColumn {
        anchor: GraphAnchor,
    },
    RemoveNode {
        node: String,
    },
    ToggleCollapse {
        node: String,
    },
    ActivateAnchor {
        anchor: GraphAnchor,
    },
    SelectEdge {
        edge: String,
    },
    Link {
        from: GraphAnchor,
        to: GraphAnchor,
    },
    Move {
        node: String,
        position: GraphPoint,
    },
    Viewport {
        viewport: GraphViewport,
    },
    Measure {
        size: [f32; 2],
    },
    MeasureCanvas {
        rect: [f32; 4],
    },
    MeasureAnchor {
        anchor: GraphAnchor,
        rect: [f32; 4],
    },
    DragAnchor {
        from: GraphAnchor,
        phase: GraphDrag,
        point: [f32; 2],
        distance: f32,
        available: Rc<[GraphAnchor]>,
    },
    DragNode {
        node: String,
        position: GraphPoint,
        zoom: f32,
        phase: GraphDrag,
        delta: GraphPoint,
    },
    DragViewport {
        viewport: GraphViewport,
        phase: GraphDrag,
        delta: GraphPoint,
        point: [f32; 2],
    },
    DoublePressViewport {
        viewport: GraphViewport,
    },
    DragMinimap {
        initial: GraphViewport,
        target: Option<GraphViewport>,
        phase: GraphDrag,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphDrag {
    Begin,
    Move,
    End,
    Cancel,
}
#[derive(Clone, Debug, PartialEq)]
pub struct GraphEvent {
    pub owner: u64,
    pub action: GraphAction,
}

#[derive(Default)]
pub struct GraphInteraction {
    owner: Option<u64>,
    size: [f32; 2],
    canvas: [f32; 4],
    anchors: HashMap<GraphAnchor, [f32; 4]>,
    drag: Option<DragOrigin>,
    pub armed: Option<GraphAnchor>,
    link_preview: Option<GraphLinkPreview>,
    canvas_click_release: Option<[f32; 2]>,
}
enum DragOrigin {
    Node(String, GraphPoint, f32),
    Viewport(GraphViewport),
    Minimap(GraphViewport),
    Anchor(GraphAnchor),
}
impl GraphInteraction {
    pub fn size(&self) -> [f32; 2] {
        self.size
    }
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn gesture_active(&self) -> bool {
        self.drag.is_some()
    }
    // Renderers must use their currently mounted business owner here.
    pub fn link_preview(&self, owner: u64) -> Option<GraphLinkPreview> {
        (self.owner == Some(owner))
            .then(|| self.link_preview.clone())
            .flatten()
    }
    pub fn fit(&self, nodes: &[GraphNode]) -> GraphViewport {
        GraphViewport::fit(self.size, nodes)
    }
    /// Refuse stale gestures; the consumer supplies the current owner, not the captured owner.
    pub fn reduce(&mut self, current: u64, event: GraphEvent) -> Option<GraphAction> {
        self.reduce_for(GraphViewportPolicy::Standard, current, event)
    }
    pub fn reduce_for(
        &mut self,
        policy: GraphViewportPolicy,
        current: u64,
        event: GraphEvent,
    ) -> Option<GraphAction> {
        if event.owner != current {
            return None;
        }
        if self.owner != Some(current) {
            self.reset();
            self.owner = Some(current);
        }
        match event.action {
            GraphAction::Measure { size } => {
                self.size = size;
                None
            }
            GraphAction::MeasureCanvas { rect } => {
                if self.canvas != rect {
                    self.link_preview = None;
                }
                self.canvas = rect;
                self.size = [rect[2], rect[3]];
                None
            }
            GraphAction::MeasureAnchor { anchor, rect } => {
                self.anchors.insert(anchor, rect);
                None
            }
            GraphAction::DragAnchor {
                from,
                phase,
                point,
                distance,
                available,
            } => match phase {
                GraphDrag::Begin => {
                    self.link_preview = None;
                    self.drag = Some(DragOrigin::Anchor(from));
                    None
                }
                GraphDrag::Move => {
                    if !matches!(&self.drag,Some(DragOrigin::Anchor(active)) if *active==from) {
                        return None;
                    }
                    self.link_preview = if distance >= 4.0 && available.contains(&from) {
                        self.anchors
                            .get(&from)
                            .and_then(|rect| project_link_preview(from, *rect, self.canvas, point))
                    } else {
                        None
                    };
                    None
                }
                GraphDrag::End | GraphDrag::Cancel => {
                    if !matches!(&self.drag,Some(DragOrigin::Anchor(active))if *active==from) {
                        return None;
                    }
                    self.drag = None;
                    self.link_preview = None;
                    if phase == GraphDrag::Cancel || distance < 4.0 || !contains(self.canvas, point)
                    {
                        return None;
                    }
                    let mut hits = available.iter().filter(|anchor| {
                        **anchor != from
                            && self
                                .anchors
                                .get(*anchor)
                                .is_some_and(|rect| contains(*rect, point))
                    });
                    let to = hits.next()?.clone();
                    if hits.next().is_some() {
                        return None;
                    }
                    self.armed = None;
                    Some(GraphAction::Link { from, to })
                }
            },
            GraphAction::ActivateAnchor { anchor } => match self.armed.take() {
                Some(from) if from != anchor => Some(GraphAction::Link { from, to: anchor }),
                Some(_) => None,
                None => {
                    self.armed = Some(anchor);
                    None
                }
            },
            GraphAction::DragNode {
                node,
                position,
                zoom,
                phase,
                delta,
            } => match phase {
                GraphDrag::Begin => {
                    self.link_preview = None;
                    self.drag = Some(DragOrigin::Node(node, position, zoom));
                    None
                }
                GraphDrag::End => {
                    if matches!(&self.drag, Some(DragOrigin::Node(id,_,_)) if *id==node) {
                        self.drag = None;
                    }
                    None
                }
                phase => {
                    let Some(DragOrigin::Node(id, origin, z)) = &self.drag else {
                        return None;
                    };
                    if *id != node {
                        return None;
                    }
                    let scale = z.max(policy.limits().0);
                    let position = if phase == GraphDrag::Cancel {
                        *origin
                    } else {
                        GraphPoint {
                            x: origin.x + delta.x / scale,
                            y: origin.y + delta.y / scale,
                        }
                    };
                    if phase == GraphDrag::Cancel {
                        self.drag = None;
                    }
                    Some(GraphAction::Move { node, position })
                }
            },
            GraphAction::DragViewport {
                viewport,
                phase,
                delta,
                point,
            } => match phase {
                GraphDrag::Begin => {
                    self.link_preview = None;
                    self.canvas_click_release = None;
                    self.drag = Some(DragOrigin::Viewport(viewport));
                    None
                }
                GraphDrag::End => {
                    if matches!(&self.drag, Some(DragOrigin::Viewport(_))) {
                        self.drag = None;
                        // Rune dispatches same-target Drag Up immediately before
                        // an actual primary, non-moving DoublePress. Retain only
                        // that releasable local point; a canvas drag never pairs.
                        self.canvas_click_release = (policy
                            == GraphViewportPolicy::EntityRelationship
                            && delta.x.hypot(delta.y) <= 4.0
                            && point.iter().all(|v| v.is_finite())
                            && point[0] >= 0.0
                            && point[0] < self.size[0]
                            && point[1] >= 0.0
                            && point[1] < self.size[1])
                            .then_some(point);
                    }
                    None
                }
                phase => {
                    let Some(DragOrigin::Viewport(origin)) = self.drag.as_ref() else {
                        return None;
                    };
                    let mut viewport = *origin;
                    if phase != GraphDrag::Cancel {
                        viewport.pan_x += delta.x;
                        viewport.pan_y += delta.y;
                    } else {
                        self.drag = None;
                    }
                    Some(GraphAction::Viewport { viewport })
                }
            },
            GraphAction::DoublePressViewport { viewport }
                if policy == GraphViewportPolicy::EntityRelationship =>
            {
                let [x, y] = self.canvas_click_release.take()?;
                Some(GraphAction::Viewport {
                    viewport: viewport.zoom_for(policy, 2.0, x, y),
                })
            }
            GraphAction::DragMinimap {
                initial,
                target,
                phase,
            } => match phase {
                GraphDrag::Begin => {
                    self.link_preview = None;
                    self.drag = Some(DragOrigin::Minimap(initial));
                    target.map(|viewport| GraphAction::Viewport { viewport })
                }
                _ => {
                    let Some(DragOrigin::Minimap(original)) = self.drag else {
                        return None;
                    };
                    if matches!(phase, GraphDrag::End | GraphDrag::Cancel) {
                        self.drag = None;
                    }
                    let next = if phase == GraphDrag::Cancel {
                        Some(original)
                    } else {
                        target
                    };
                    next.map(|viewport| GraphAction::Viewport { viewport })
                }
            },
            action @ GraphAction::Viewport { .. } => {
                self.link_preview = None;
                Some(action)
            }
            action => Some(action),
        }
    }
}

fn project_link_preview(
    source: GraphAnchor,
    [sx, sy, sw, sh]: [f32; 4],
    canvas: [f32; 4],
    point: [f32; 2],
) -> Option<GraphLinkPreview> {
    let centre = [sx + sw * 0.5, sy + sh * 0.5];
    if !contains([sx, sy, sw, sh], centre) || !contains(canvas, centre) || !contains(canvas, point)
    {
        return None;
    }
    Some(GraphLinkPreview {
        source,
        start: GraphPoint {
            x: centre[0] - canvas[0],
            y: centre[1] - canvas[1],
        },
        end: GraphPoint {
            x: point[0] - canvas[0],
            y: point[1] - canvas[1],
        },
    })
}

#[cfg(test)]
mod tests;
