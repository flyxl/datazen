//! Render one graph card, including its title, accessory, columns and anchor
//! events. The canvas owns world transforms and ordering of all children.
use super::geometry::{contains, unique_node};
use super::{
    emit, phase, GraphAction, GraphAnchor, GraphDecorations, GraphDrag, GraphNode, GraphPalette,
    GraphPoint, GraphPort, GraphSearchTone, GraphView,
};
use crate::ui::{layout::Flexible, typography::styled_text};
use rune::{col, row, text, tok::type_, Color, El, Tx};
use std::rc::Rc;

pub(super) fn render_node<S: 'static>(
    view: &GraphView,
    n: &GraphNode,
    palette: GraphPalette,
    port: &GraphPort<S>,
    decor: &GraphDecorations,
    available: &Rc<[GraphAnchor]>,
) -> El {
    let owner = view.owner;
    let prefix = &view.key_prefix;
    let viewport = view.viewport;
    let m = decor.metrics;
    let id = n.id.clone();
    let select = id.clone();
    let h = port.event.clone();
    let search = decor.search_tones.get(&id).copied();
    let highlighted = search == Some(GraphSearchTone::Highlighted);
    let head_ink = if highlighted {
        palette.accent
    } else {
        palette.text
    };
    let accessory = decor
        .header_accessory
        .as_ref()
        .filter(|_| unique_node(view, &id).is_some())
        .and_then(|make| make(&id));
    let has_accessory = accessory.is_some();
    let drag_handler = port.event.clone();
    let pos = n.position;
    let drag_id = id.clone();
    let primary_node_click = decor.primary_node_click && !has_accessory;
    let drag = move |s: &mut S, d: &mut rune::Drag, tx: &mut Tx| {
        let phase = phase(d);
        emit(
            &drag_handler,
            s,
            tx,
            owner,
            GraphAction::DragNode {
                node: drag_id.clone(),
                position: pos,
                zoom: viewport.zoom,
                phase,
                delta: GraphPoint { x: d.dx, y: d.dy },
            },
        );
        if !primary_node_click || tx.button() != rune::PointerButton::Primary {
            return;
        }
        let within_slop = d.dx.hypot(d.dy) <= 4.0;
        match phase {
            GraphDrag::Begin => d.data = 1.0,
            GraphDrag::Move if !within_slop => d.data = 0.0,
            GraphDrag::End
                if within_slop && d.data == 1.0 && contains([0.0, 0.0, d.w, d.h], [d.x, d.y]) =>
            {
                d.data = 0.0;
                emit(
                    &drag_handler,
                    s,
                    tx,
                    owner,
                    GraphAction::OpenNode {
                        node: drag_id.clone(),
                    },
                );
            }
            GraphDrag::End | GraphDrag::Cancel => d.data = 0.0,
            _ => {}
        }
    };

    let mut header = row().h(m.header).w_full().px(8.0).center_y().gap(4.0);
    if let Some(style) = decor.collapse.as_ref().filter(|_| !n.columns.is_empty()) {
        let action_id = id.clone();
        let handler = port.event.clone();
        let key = format!("{prefix}-collapse-{id}");
        let expanded = n.summary.is_none();
        let label = if expanded {
            &style.collapse
        } else {
            &style.expand
        };
        let toggle = move |s: &mut S, tx: &mut Tx| {
            emit(
                &handler,
                s,
                tx,
                owner,
                GraphAction::ToggleCollapse {
                    node: action_id.clone(),
                },
            )
        };
        let button = crate::ui::button::action(key.clone(), format!("{} · {}", label, n.title))
            .help(label.clone())
            .checked(expanded)
            .size(18.0, m.header - 6.0)
            .center()
            .focus_ring(2.0, 1.0, palette.accent)
            .child(styled_text(
                if expanded { "⌄" } else { "›" },
                type_::LABEL,
                palette.muted,
            ))
            .on_press(toggle.clone());
        header = header.child(crate::ui::dialog::focused_enter(button, key, toggle));
    }
    let title = styled_text(n.title.clone(), type_::TITLE, head_ink)
        .key(format!("{prefix}-title-{id}"))
        .grow(1.0)
        .truncate();
    header = if has_accessory {
        // Opt-in cards move only via this actual title strip. Input clicks,
        // drag selection and nested buttons are outside the graph drag hit target.
        header.child(
            row()
                .key(format!("{prefix}-drag-title-{id}"))
                .flex_width()
                .h_full()
                .center_y()
                .child(title)
                .on_drag(drag.clone()),
        )
    } else {
        header.child(title)
    };
    if let Some(fill) = decor.heading_fill {
        header = header.radius(6.0).fill(if highlighted {
            fill.mix(palette.accent, 0.15)
        } else {
            fill
        });
    }
    if decor.column_count {
        header = header.child(styled_text(
            n.columns.len().to_string(),
            type_::LABEL,
            palette.muted,
        ));
    }
    if let Some(accessory) = accessory {
        header = header.child(
            row()
                .key(format!("{prefix}-header-accessory-{id}"))
                .center_y()
                .child(accessory)
                .on_press(|_: &mut S| {}),
        );
    }
    if n.removable {
        let h = port.event.clone();
        let id = id.clone();
        header = header.child(
            crate::ui::button::action(
                format!("{prefix}-remove-{id}"),
                format!("Remove {}", n.title),
            )
            .px(4.0)
            .child(text("×").color(palette.muted))
            .on_press(move |s: &mut _, tx: &mut rune::Tx| {
                emit(
                    &h,
                    s,
                    tx,
                    owner,
                    GraphAction::RemoveNode { node: id.clone() },
                )
            }),
        );
    }
    let mut card = col()
        .key(format!("{prefix}-box-{id}"))
        .absolute(n.position.x, n.position.y)
        .w(m.width)
        .h(n.height_with(m))
        .radius(8.0)
        .fill(if highlighted {
            palette.card.mix(palette.accent, 0.05)
        } else {
            palette.card
        })
        .border(
            1.0,
            if n.selected || highlighted {
                palette.accent
            } else {
                decor.border.unwrap_or(Color::TRANSPARENT)
            },
        )
        .role("button")
        .label(n.title.clone())
        .checked(n.selected)
        .focusable(true)
        .on_press(move |s: &mut _, tx: &mut rune::Tx| {
            emit(
                &h,
                s,
                tx,
                owner,
                GraphAction::Select {
                    node: select.clone(),
                },
            )
        })
        .child(header);
    if !has_accessory {
        card = card.on_drag(drag);
    }
    if let Some(summary) = &n.summary {
        let status = if n.columns.is_empty() {
            "pending"
        } else {
            "collapsed"
        };
        card = card.child(
            row().px(8.0).h(m.row).child(
                styled_text(summary.clone(), type_::LABEL, palette.muted)
                    .key(format!("{prefix}-{status}-{id}")),
            ),
        );
    } else {
        for (i, c) in n.columns.iter().enumerate() {
            let anchor = GraphAnchor {
                node: id.clone(),
                column: Some(c.id.clone()),
            };
            let mut cell = row().h(m.row).w_full().px(8.0).gap(4.0).center_y();
            if let Some(badges) = decor.badges.get(&anchor) {
                if let Some(badge) = badges.last() {
                    cell = cell.fill(badge.color.alpha(0.05));
                }
                for badge in badges {
                    cell = cell.child(
                        row()
                            .gap(0.0)
                            .center_y()
                            .px(3.0)
                            .radius(3.0)
                            .fill(badge.color.alpha(0.16))
                            .child(
                                styled_text(
                                    badge.label,
                                    rune::tok::TextStyle::new(9.0, 700.0),
                                    badge.color,
                                )
                                .key(format!("{prefix}-badge-{id}-{i}-{}", badge.label)),
                            ),
                    );
                }
            }
            if let Some(checked) = c.checked {
                let h = port.event.clone();
                let a = anchor.clone();
                cell = cell.child(
                    row()
                        .key(format!("{prefix}-toggle-{id}-{i}"))
                        .role("checkbox")
                        .label(c.label.clone())
                        .checked(checked)
                        .focusable(true)
                        .child(text(if checked { "☑" } else { "☐" }).color(palette.text))
                        .on_press(move |s: &mut _, tx: &mut rune::Tx| {
                            emit(
                                &h,
                                s,
                                tx,
                                owner,
                                GraphAction::ToggleColumn { anchor: a.clone() },
                            )
                        }),
                );
            }
            cell = cell.child(
                styled_text(c.label.clone(), type_::LABEL, palette.text)
                    .key(format!("{prefix}-col-{id}-{i}"))
                    .grow(1.0)
                    .truncate(),
            );
            if let Some(kind) = &c.kind {
                cell =
                    cell.child(styled_text(kind.clone(), type_::LABEL, palette.muted).truncate());
            }
            if c.linkable {
                let h = port.event.clone();
                let paint = h.clone();
                let drag = h.clone();
                let armed = view.armed.as_ref() == Some(&anchor);
                let a = anchor.clone();
                let from = anchor.clone();
                let available = Rc::clone(available);
                cell = cell.child(
                    crate::ui::button::action(
                        format!("{prefix}-anchor-{id}-{i}"),
                        format!("Link {}.{}", n.title, c.label),
                    )
                    .checked(armed)
                    .size(22.0, m.row)
                    .center()
                    .child(text(if armed { "●" } else { "○" }).color(palette.accent))
                    .on_drawn_layout_tx(move |s, rect, tx| {
                        emit(
                            &paint,
                            s,
                            tx,
                            owner,
                            GraphAction::MeasureAnchor {
                                anchor: a.clone(),
                                rect,
                            },
                        );
                        tx.live_only();
                    })
                    .on_drag(move |s, d, tx| {
                        emit(
                            &drag,
                            s,
                            tx,
                            owner,
                            GraphAction::DragAnchor {
                                from: from.clone(),
                                phase: phase(d),
                                point: d.window_point(),
                                distance: d.dx.hypot(d.dy),
                                available: available.clone(),
                            },
                        )
                    })
                    .on_press(move |s: &mut _, tx: &mut rune::Tx| {
                        emit(
                            &h,
                            s,
                            tx,
                            owner,
                            GraphAction::ActivateAnchor {
                                anchor: anchor.clone(),
                            },
                        )
                    }),
                );
            }
            card = card.child(cell);
        }
    }
    if search == Some(GraphSearchTone::Dimmed) {
        card = card.opacity(0.30);
    }
    match &port.decorate_node {
        Some(decorate) => decorate(&id, card),
        None => card,
    }
}
