//! Interactive ER diagram with schema-bound actions and viewport controls.
use super::diagram::{er_columns_collapsed, er_graph, viewport, Diagram, ER_METRICS};
use super::frame_timing::{FrameTiming, Phase};
use crate::graph_canvas::{
    render_decorated_graph, GraphAction, GraphAnchor, GraphBadge, GraphCollapseStyle,
    GraphDecorations, GraphMinimapStyle, GraphPalette, GraphPort, GraphSearchTone, GraphViewport,
    GraphViewportPolicy,
};
use crate::ui::layout;
use crate::ui::layout::Flexible;
use crate::ui::typography::styled_text;
use crate::{
    i18n::t,
    state_def::AppState,
    ui::{field::TextField, palette, typography},
};
use rune::{
    col, row,
    tok::{self, type_},
    El, Tx,
};
use std::rc::Rc;

const ER_CAMERA: GraphViewportPolicy = GraphViewportPolicy::EntityRelationship;

fn apply_er_viewport(state: &mut AppState, viewport: GraphViewport) {
    state.er_pan = (viewport.pan_x, viewport.pan_y);
    state.er_zoom = viewport.zoom;
}

fn zoom(state: &mut AppState, factor: f32) {
    let [w, h] = state.er_graph_interaction.size();
    apply_er_viewport(
        state,
        viewport(state).zoom_for(ER_CAMERA, factor, w / 2.0, h / 2.0),
    );
}

fn er_ready_empty(state: &AppState, database: &str, schema: &str) -> bool {
    state.desktop_connection.is_some()
        && state.connect_loading.is_none()
        && state
            .er_schema
            .as_ref()
            .is_some_and(|(db, name)| db == database && name == schema)
        && state
            .desktop_catalog
            .as_ref()
            .and_then(|catalog| catalog.databases.iter().find(|db| db.name == database))
            .and_then(|db| db.schemas.iter().find(|entry| entry.name == schema))
            .is_some_and(|entry| entry.tables.is_empty())
        && !super::metadata::pending(state)
        && super::metadata::current(state, &[])
}

fn er_close_button(theme: tok::Theme, epoch: u64) -> El {
    let action = move |state: &mut AppState, tx: &mut Tx| state.close_er_with_focus(epoch, tx);
    let el = crate::ui::toolbar::compact_action("er-close", theme)
        .role("button")
        .focusable(true)
        .label(t("common.close").to_owned())
        .child(typography::label(theme, "×"));
    crate::ui::dialog::on_activate(el, "er-close".into(), action)
}

pub fn er_view(
    state: &AppState,
    database: &str,
    schema: &str,
    theme: tok::Theme,
    dark: bool,
) -> El {
    if er_ready_empty(state, database, schema) {
        return layout::pane("er-page")
            .child(
                layout::pane("er-empty-schema").center().child(
                    typography::secondary_label(theme, t("erDiagram.noTables"))
                        .key("er-empty-schema-label"),
                ),
            )
            .children((!state.database_row_er_foreground()).then(|| {
                row()
                    .key("er-empty-close-holder")
                    .pin(None, Some(12.0), Some(12.0), None)
                    .child(er_close_button(theme, state.er_graph_epoch))
            }));
    }
    let mut timing = FrameTiming::begin();
    let Diagram {
        graph,
        table_count,
        relationship_count,
        ready,
        relation_caption_help,
        routes,
    } = er_graph(state, database, schema, &mut timing);
    let nodes = graph.nodes.len();
    let edges = graph.edges.len();
    // React dims, rather than hides: neighbors and their valid declared
    // relationships remain understandable. Search paint does not own an edge
    // hover, a selection, or a new viewport.
    let query = state.er_search.text.trim().to_lowercase();
    let search_tones = if query.is_empty() {
        state
            .database_er_focus()
            .filter(|focus| graph.nodes.iter().any(|n| n.id == focus.table))
            .map(|focus| {
                [(focus.table.clone(), GraphSearchTone::Highlighted)]
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default()
    } else {
        graph
            .nodes
            .iter()
            .map(|node| {
                (
                    node.id.clone(),
                    if node.title.to_lowercase().contains(&query) {
                        GraphSearchTone::Highlighted
                    } else {
                        GraphSearchTone::Dimmed
                    },
                )
            })
            .collect()
    };
    let table_names: Vec<_> = graph.nodes.iter().map(|node| node.id.clone()).collect();
    // Use the same captured qualified owner as secondary press. Never let
    // an old painted card acquire a replacement connection's table.
    let decorations: Rc<std::collections::BTreeMap<String, datazen_ui_api::NativeStructureTarget>> =
        Rc::new(
            graph
                .nodes
                .iter()
                .filter_map(|n| {
                    super::open_table::target(state, database, schema, &n.id)
                        .map(|target| (n.id.clone(), target))
                })
                .collect(),
        );
    let primary_targets = Rc::clone(&decorations);
    let primary_node_click = state.database_row_er_foreground() && !decorations.is_empty();
    let actions = Rc::new(
        move |s: &mut AppState, event: crate::graph_canvas::GraphEvent, tx: &mut Tx| {
            if s.visible_er_schema().is_none() || event.owner != s.er_graph_epoch {
                tx.live_only();
                return;
            }
            if let GraphAction::MeasureCanvas { rect } = &event.action {
                let changed = s.er_graph_interaction.size() != [rect[2], rect[3]];
                s.er_graph_interaction
                    .reduce_for(ER_CAMERA, s.er_graph_epoch, event);
                if !changed {
                    tx.live_only();
                }
                return;
            }
            if !matches!(
                &event.action,
                GraphAction::Measure { .. } | GraphAction::MeasureAnchor { .. }
            ) {
                s.er_auto_fit_pending = false;
            }
            let Some(action) =
                s.er_graph_interaction
                    .reduce_for(ER_CAMERA, s.er_graph_epoch, event)
            else {
                return;
            };
            match action {
                GraphAction::Move { node, position } if table_names.contains(&node) => {
                    s.er_positions
                        .insert(node, (position.x.max(0.0), position.y.max(0.0)));
                }
                GraphAction::Select { node } if table_names.contains(&node) => {
                    s.er_selected = Some(node)
                }
                GraphAction::OpenNode { node } if primary_node_click => {
                    if let Some(target) = primary_targets.get(&node) {
                        super::open_table::open_primary(s, target);
                    }
                }
                GraphAction::ToggleCollapse { node } if table_names.contains(&node) => {
                    let count = super::metadata::table(s, &node)
                        .ok()
                        .flatten()
                        .map_or(0, |data| data.columns.len());
                    if count > 0 {
                        let collapsed = er_columns_collapsed(s, &node, count);
                        s.er_collapsed_overrides.insert(node, !collapsed);
                    }
                }
                GraphAction::Viewport { viewport } => apply_er_viewport(s, viewport),
                _ => {}
            }
        },
    );
    let decorate = Rc::new(move |id: &str, card: El| match decorations.get(id) {
        Some(target) => super::open_table::bind_target(target.clone(), card),
        None => card,
    });
    let accent = crate::ui::theme::accent(dark);
    let routes = Rc::new(routes);
    let mut decor = GraphDecorations {
        edge_routes: Some(routes.clone()),
        metrics: ER_METRICS,
        viewport_policy: ER_CAMERA,
        viewport_size: Some(state.er_graph_interaction.size()),
        dots: Some(theme.text_secondary.alpha(if dark { 0.25 } else { 0.36 })),
        minimap: Some(GraphMinimapStyle {
            label: "Mini Map".into(),
            background: theme.card,
            nodes: theme.control_off,
            viewport: accent,
        }),
        heading_fill: Some(theme.control_off),
        border: Some(theme.separator),
        edge: Some(palette::er_edge()),
        column_count: true,
        read_only_ports: true,
        relationship_label_tone: Some(theme.text_secondary),
        relation_caption_help,
        primary_node_click,
        search_tones,
        collapse: Some(GraphCollapseStyle {
            expand: t("erDiagram.expand").to_owned(),
            collapse: t("erDiagram.collapse").to_owned(),
        }),
        ..GraphDecorations::default()
    };
    let prediction = ready.then(|| super::metadata::prediction(state)).flatten();
    if let Some((_, relations)) = prediction {
        decor.edge = Some(crate::ui::kit::kit(dark).c.text_accent);
        let drawn_edge_ids = graph.edges.iter().map(|edge| edge.id.as_str()).collect();
        decor.dashed_edges = super::mounted_prediction::styles(relations, &drawn_edge_ids, dark);
    }
    let visible_predictions = decor.dashed_edges.len();
    let declared = decor.edge.unwrap_or(accent);
    for node in &graph.nodes {
        let Ok(Some(data)) = super::metadata::table(state, &node.id) else {
            continue;
        };
        for column in &node.columns {
            let mut badges = Vec::new();
            if data.primary_keys.contains(&column.id) {
                badges.push(GraphBadge {
                    label: "PK",
                    color: palette::er_highlight(),
                });
            }
            if data
                .foreign_keys
                .iter()
                .any(|fk| fk.columns.contains(&column.id))
            {
                badges.push(GraphBadge {
                    label: "FK",
                    color: accent,
                });
            }
            if !badges.is_empty() {
                decor.badges.insert(
                    GraphAnchor {
                        node: node.id.clone(),
                        column: Some(column.id.clone()),
                    },
                    badges,
                );
            }
        }
    }
    let palette = GraphPalette {
        background: theme.bg,
        card: theme.card,
        text: theme.text,
        muted: theme.text_secondary,
        accent,
    };
    #[cfg(not(target_arch = "wasm32"))]
    let export = super::native_export::controls(state, &graph, palette, &decor, ready, theme);
    #[cfg(target_arch = "wasm32")]
    let export = None::<El>;
    #[cfg(not(target_arch = "wasm32"))]
    let export_status = super::native_export::status(state, theme);
    #[cfg(target_arch = "wasm32")]
    let export_status = None::<El>;
    let stats_separator = || styled_text("·", type_::LABEL, theme.separator).a11y_hidden();
    let has_export = export.is_some();
    timing.checkpoint(Phase::Decoration);
    let canvas = render_decorated_graph(
        &graph,
        palette,
        GraphPort {
            event: actions,
            decorate_node: Some(decorate),
        },
        &decor,
    )
    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    timing.checkpoint(Phase::CanvasEl);
    let fit_nodes = Rc::new(graph.nodes);
    let fit_on_open = if state.er_auto_fit_pending && ready && !fit_nodes.is_empty() {
        let initial_nodes = fit_nodes.clone();
        let initial_routes = routes.clone();
        let owner = state.er_graph_epoch;
        Some(
            row()
                .key(format!("er-initial-fit-{owner}"))
                .a11y_hidden()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .on_drawn_layout_tx(move |s: &mut AppState, rect, tx| {
                    if s.er_graph_epoch == owner
                        && s.er_auto_fit_pending
                        && s.visible_er_schema().is_some()
                        && rect[2] > 0.0
                        && rect[3] > 0.0
                    {
                        apply_er_viewport(
                            s,
                            GraphViewport::fit_graph(
                                ER_CAMERA,
                                [rect[2], rect[3]],
                                &initial_nodes,
                                ER_METRICS,
                                &initial_routes,
                            ),
                        );
                        s.er_auto_fit_pending = false;
                        tx.instant();
                    } else {
                        tx.live_only();
                    }
                }),
        )
    } else {
        None
    };
    let fit_owner = state.er_graph_epoch;
    let [canvas_width, canvas_height] = state.er_graph_interaction.size();
    let narrow = canvas_width > 0.0 && canvas_width <= 700.0;
    let export_status = export_status.map(|status| {
        if narrow {
            status.pin(None, Some(105.0), Some(12.0), None)
        } else {
            status
        }
    });
    let minimap_height = 150.0_f32.min(canvas_height * 0.35);
    let legend_bottom = if narrow && minimap_height >= 36.0 {
        minimap_height + 20.0
    } else {
        12.0
    };
    let relation_label =
        typography::secondary_label(theme, relationship_count).key("er-relationship-count");
    let relation_label = if narrow {
        relation_label.flex_width().wrap()
    } else {
        relation_label
    };
    let page = layout::pane("er-page")
        .child(canvas)
        .children(fit_on_open)
        // Panels are pinned over the graph plot, rather than taking a second row
        // from it. Their targets remain outside the graph's transformed world.
        .child(
            row()
                .key("er-toolbar")
                .absolute(12.0, 12.0)
                .gap(6.0)
                .center_y()
                .child(
                    TextField::standard("er-diagram-search", &state.er_search)
                        .label(t("erDiagram.searchTables"))
                        .placeholder(t("common.search"))
                        .width(160.0)
                        .on_edit(|state: &mut AppState| &mut state.er_search)
                        .build(dark),
                ),
        )
        .children(export_status)
        .child(
            row()
                .key("er-diagram-stats")
                .pin(
                    narrow.then_some(12.0),
                    Some(if narrow { 54.0 } else { 12.0 }),
                    Some(12.0),
                    None,
                )
                .h(if narrow { 46.0 } else { 32.0 })
                .center_y()
                .gap(8.0)
                .px(8.0)
                .radius(6.0)
                .fill(theme.card)
                .children(export)
                .children(has_export.then(|| stats_separator()))
                .child(
                    typography::secondary_label(
                        theme,
                        t("erDiagram.tableCount").replace("{count}", &table_count.to_string()),
                    )
                    .key("er-table-count"),
                )
                .child(stats_separator())
                .child(relation_label)
                .children(
                    (!state.database_row_er_foreground())
                        .then(|| er_close_button(theme, state.er_graph_epoch)),
                ),
        )
        .child(
            col()
                .key("er-viewport-controls")
                .pin(Some(12.0), None, None, Some(12.0))
                .gap(1.0)
                .radius(6.0)
                .fill(theme.card)
                .child(er_button(
                    "er-diagram-zoom-in",
                    "+",
                    t("erDiagram.zoomIn"),
                    theme,
                    |s| zoom(s, 1.2),
                ))
                .child(er_button(
                    "er-diagram-zoom-out",
                    "−",
                    t("erDiagram.zoomOut"),
                    theme,
                    |s| zoom(s, 1.0 / 1.2),
                ))
                .child(er_button(
                    "er-diagram-relayout",
                    "⟲",
                    t("erDiagram.relayout"),
                    theme,
                    |s| {
                        if super::metadata::pending(s) {
                            return;
                        }
                        s.er_positions.clear();
                        s.er_graph_epoch = s.er_graph_epoch.wrapping_add(1);
                    },
                ))
                .child(er_button(
                    "er-diagram-fit-view",
                    "↗",
                    t("erDiagram.fitView"),
                    theme,
                    move |s| {
                        if s.er_graph_epoch == fit_owner {
                            let viewport = GraphViewport::fit_graph(
                                ER_CAMERA,
                                s.er_graph_interaction.size(),
                                &fit_nodes,
                                ER_METRICS,
                                &routes,
                            );
                            apply_er_viewport(s, viewport);
                        }
                    },
                )),
        )
        .child(
            row()
                .key("er-relationship-legend-dock")
                .pin(Some(62.0), None, Some(62.0), Some(legend_bottom))
                .center()
                .children(prediction.map(|(pref, _)| {
                    super::mounted_prediction::legend(state, pref, visible_predictions, dark)
                }))
                .children(prediction.is_none().then(|| {
                    row()
                        .key("er-relationship-legend")
                        .h(28.0)
                        .gap(7.0)
                        .center_y()
                        .px(9.0)
                        .radius(6.0)
                        .fill(theme.card)
                        .child(row().size(18.0, 2.0).fill(declared).a11y_hidden())
                        .child(typography::secondary_label(
                            theme,
                            t("erDiagram.legendDeclared"),
                        ))
                })),
        );
    timing.checkpoint(Phase::ShellEl);
    timing.finish(state.er_graph_epoch, table_count, nodes, edges, ready);
    page
}

fn er_button(
    key: &str,
    glyph: &str,
    label: &str,
    theme: tok::Theme,
    press: impl Fn(&mut AppState) + 'static,
) -> El {
    crate::ui::toolbar::compact_action(key, theme)
        .role("button")
        .focusable(true)
        .label(label.to_owned())
        .child(typography::label(theme, glyph.to_owned()))
        .on_press(press)
}
