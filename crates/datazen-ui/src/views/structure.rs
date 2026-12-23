//! View functions for the DataZen Rune UI.
#![allow(unused_imports)]

mod connected_columns;

use super::*;
use crate::i18n::t;
use connected_columns::{column_drafts_section, connected_column_rows};
pub(crate) use connected_columns::{
    column_review_active, mount_column_review, poll_column_submission, ColumnSubmission,
};

use crate::constants::*;
use crate::icons::{self, section_icon};
use crate::state_def::{AppState, StructureState, WidgetBarsState};
use crate::types::{Section, TableView, Tool};
use crate::ui::field::TextField;
use crate::{splitter, sql_editor};
use datazen_ui_api::{
    ColumnDraft, ConnectionProfile, DashboardWidget, MemoryWorkspace, ProgressSnapshot, QueryApi,
    Setting, SettingsApi, TabKind, Workflow, WorkflowStepResult, WorkspaceApi,
};
use rune::tok::{self, type_};
use rune::{col, row, text, Color, Cx, El};

use crate::ui::palette;
use rune::{FileDialogOptions, TextEdit, Tx};

use crate::graph_canvas::{
    render_decorated_graph, GraphAction, GraphAnchor, GraphBadge, GraphCollapseStyle, GraphColumn,
    GraphDecorations, GraphEdge, GraphMetrics, GraphMinimapStyle, GraphNode, GraphPalette,
    GraphPoint, GraphPort, GraphSearchTone, GraphView, GraphViewport, GraphViewportPolicy,
};
use std::rc::Rc;

const ER_CAMERA: GraphViewportPolicy = GraphViewportPolicy::EntityRelationship;

const ER_METRICS: GraphMetrics = GraphMetrics {
    width: super::er::node_metrics::ER_NODE_WIDTH,
    header: super::er::node_metrics::ER_HEADER_HEIGHT,
    row: super::er::node_metrics::ER_COLUMN_ROW_HEIGHT,
    footer: 2.0,
};

fn er_columns_collapsed(state: &AppState, table: &str, columns: usize) -> bool {
    state
        .er_collapsed_overrides
        .get(table)
        .copied()
        .unwrap_or(columns > super::er::node_metrics::ER_AUTO_COLLAPSE_COLUMNS)
}

pub(super) type ErDrawGraph = (
    GraphView,
    usize,
    String,
    bool,
    std::collections::HashMap<String, String>,
    super::er::mounted_layered::Routes,
);

pub(super) fn er_graph(state: &AppState, database: &str, schema: &str) -> ErDrawGraph {
    let catalog = state.catalog();
    let tables = catalog
        .databases
        .iter()
        .find(|db| db.name == database)
        .and_then(|db| db.schemas.iter().find(|node| node.name == schema))
        .map(|node| node.tables.as_slice())
        .unwrap_or_default();
    let mut declared = 0;
    let mut loading = false;
    let mut unavailable = !super::er::metadata::current(state, tables);
    let facts: std::collections::HashMap<_, _> = tables
        .iter()
        .filter_map(|table| match super::er::metadata::table(state, table) {
            Err(()) => {
                unavailable = true;
                None
            }
            Ok(None) => {
                loading = true;
                None
            }
            Ok(Some(data)) => Some((table.as_str(), data)),
        })
        .collect();
    let mut nodes = Vec::with_capacity(tables.len());
    for table in tables {
        let data = facts.get(table.as_str());
        if let Some(data) = data {
            declared += data.foreign_keys.len();
        }
        let columns: Vec<_> = data
            .map(|data| {
                data.columns
                    .iter()
                    .map(|column| GraphColumn {
                        id: column.name.clone(),
                        label: column.name.clone(),
                        kind: Some(column.sql_type.clone()),
                        checked: None,
                        linkable: false,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let summary = if data.is_none() {
            Some(t("erDiagram.loading").to_owned())
        } else if er_columns_collapsed(state, table, columns.len()) {
            Some(format!("{} {}", columns.len(), t("erDiagram.columns")))
        } else {
            None
        };
        let node = GraphNode {
            id: table.clone(),
            title: table.clone(),
            position: GraphPoint::default(),
            columns,
            summary,
            selected: state.er_selected.as_deref() == Some(table.as_str()),
            removable: false,
        };
        nodes.push(node);
    }
    let mut edges = Vec::new();
    let mut caption_columns = std::collections::BTreeMap::new();
    let nodes_by_identity: std::collections::BTreeMap<_, _> = nodes
        .iter()
        .filter_map(|node| {
            facts
                .get(node.id.as_str())
                .map(|data| (&data.relation, node))
        })
        .collect();
    for source in &nodes {
        let Some(data) = facts.get(source.id.as_str()) else {
            continue;
        };
        for (index, fk) in data.foreign_keys.iter().enumerate() {
            let target = nodes_by_identity.get(&fk.target).copied();
            let Some(target) = target else {
                continue;
            };
            // A composite FK retains one edge. Anchor to its first actual
            // pairing; do not fabricate lines when either named endpoint is absent.
            let Some((from, to)) = fk
                .columns
                .first()
                .zip(fk.target_columns.first().and_then(Option::as_ref))
            else {
                continue;
            };
            if !source.columns.iter().any(|col| col.id == *from)
                || !target.columns.iter().any(|col| col.id == *to)
            {
                continue;
            }
            let id = format!("{}-{index}", source.id);
            if fk.columns.len() == fk.target_columns.len()
                && fk.columns.iter().zip(&fk.target_columns).all(|(a, b)| {
                    source.columns.iter().any(|c| c.id == *a)
                        && b.as_ref()
                            .is_some_and(|b| target.columns.iter().any(|c| c.id == *b))
                })
            {
                caption_columns.insert(id.clone(), fk.columns.clone());
            }
            edges.push(GraphEdge {
                id,
                from: GraphAnchor {
                    node: source.id.clone(),
                    column: Some(from.clone()),
                },
                to: GraphAnchor {
                    node: target.id.clone(),
                    column: Some(to.clone()),
                },
                label: None,
                selectable: false,
                selected: false,
            });
        }
    }
    // Focus is the induced graph of one exact relation and its direct
    // parent/child tables. Use the complete qualified catalog, not display
    // names or a transitive traversal. Header counts remain database-wide.
    let drawable_relationships = edges.len();
    let prediction = (!loading && !unavailable)
        .then(|| super::er::metadata::prediction(state))
        .flatten();
    // A large tie can crowd out the whole graph. Keep the real relationships
    // and confident predictions within the layout engine's input budget.
    let omit_ambiguous = prediction.is_some_and(|(_, relations)| {
        drawable_relationships.saturating_add(relations.len()) > datazen_er_layout::MAX_EDGES
    });
    let mut hidden_ambiguous = 0;
    let mut drawn_predictions = 0;
    if let Some((_, relations)) = prediction {
        for (index, relation) in relations.iter().enumerate() {
            if omit_ambiguous && relation.ambiguous {
                hidden_ambiguous += 1;
                continue;
            }
            if let Some(edge) = super::er::mounted_prediction::edge(index, relation) {
                drawn_predictions += 1;
                if !relation.ambiguous {
                    caption_columns.insert(
                        edge.id.clone(),
                        relation
                            .column_pairs
                            .iter()
                            .map(|p| p.left.clone())
                            .collect(),
                    );
                }
                edges.push(edge);
            }
        }
    }
    let visible = state.database_er_focus().and_then(|focus| {
        let focused = nodes_by_identity.get(focus)?;
        let mut names = std::collections::BTreeSet::from([focused.id.clone()]);
        for (source, info) in &facts {
            for fk in &info.foreign_keys {
                if &info.relation == focus {
                    if let Some(target) = nodes_by_identity.get(&fk.target) {
                        names.insert(target.id.clone());
                    }
                } else if &fk.target == focus {
                    names.insert((*source).to_owned());
                }
            }
        }
        for edge in &edges {
            if edge.from.node == focused.id {
                names.insert(edge.to.node.clone());
            }
            if edge.to.node == focused.id {
                names.insert(edge.from.node.clone());
            }
        }
        Some(names)
    });
    drop(nodes_by_identity);
    if let Some(visible) = visible {
        nodes.retain(|node| visible.contains(&node.id));
        edges.retain(|edge| visible.contains(&edge.from.node) && visible.contains(&edge.to.node));
    }
    // Don't repeatedly solve partially loaded diagrams. Once all catalog
    // reads resolve, use the same exact cache for every presentation repaint.
    let placed = (!loading && !unavailable).then(|| {
        super::er::metadata::timing(state, "layout_and_routes", nodes.len(), || {
            super::er::mounted_layered::place(
                &mut nodes,
                &edges,
                ER_METRICS,
                &state.er_positions,
                &state.er_layered_cache,
                state.er_graph_epoch,
            )
        })
    });
    let layout_unavailable = placed.as_ref().is_some_and(Result::is_err);
    let routes = placed.and_then(Result::ok).unwrap_or_default();
    if loading || unavailable || layout_unavailable {
        // Keep status/table count, but do not present a partial diagram or
        // silently switch algorithms. Readiness requires all actual nodes.
        nodes.clear();
        edges.clear();
    }
    for edge in &mut edges {
        // React fits authentic captions to the live horizontal clearance and
        // shows them even with no selection/hover. Self loops have no gap.
        if edge.from.node == edge.to.node {
            continue;
        }
        let Some((a, b)) = nodes
            .iter()
            .find(|n| n.id == edge.from.node)
            .zip(nodes.iter().find(|n| n.id == edge.to.node))
        else {
            continue;
        };
        let Some(columns) = caption_columns.get(&edge.id) else {
            continue;
        };
        let gap = ((a.position.x - b.position.x).abs() - ER_METRICS.width).max(0.0);
        let caption = super::er::edge_labels::fit_edge_label(columns, gap);
        if !caption.is_empty() {
            edge.label = Some(caption);
        }
    }
    let relationship_count = if layout_unavailable {
        t("erDiagram.layoutUnavailable").to_owned()
    } else if unavailable {
        t("erDiagram.relationCountUnavailable").to_owned()
    } else if loading {
        t("erDiagram.loading").to_owned()
    } else if declared != drawable_relationships {
        t("erDiagram.declaredAndShown")
            .replace("{declared}", &declared.to_string())
            .replace("{drawn}", &drawable_relationships.to_string())
    } else if hidden_ambiguous > 0 {
        t("erDiagram.ambiguousHintsHidden")
            .replace("{count}", &(declared + drawn_predictions).to_string())
            .replace("{hidden}", &hidden_ambiguous.to_string())
    } else if prediction.is_some_and(|(pref, _)| pref.enabled) {
        t("erDiagram.relationCount").replace("{count}", &(declared + drawn_predictions).to_string())
    } else {
        t("erDiagram.declaredRelationCount").replace("{count}", &declared.to_string())
    };
    let graph = GraphView {
        owner: state.er_graph_epoch,
        key_prefix: "er".into(),
        viewport: GraphViewport {
            pan_x: state.er_pan.0,
            pan_y: state.er_pan.1,
            zoom: state.er_zoom,
        },
        nodes,
        edges,
        armed: None,
        link_preview: None,
    };
    (
        graph,
        tables.len(),
        relationship_count,
        !loading && !unavailable && !layout_unavailable && !tables.is_empty(),
        caption_columns
            .into_iter()
            .map(|(id, columns)| (id, columns.join(", ")))
            .collect(),
        routes,
    )
}

fn apply_er_viewport(state: &mut AppState, viewport: GraphViewport) {
    state.er_pan = (viewport.pan_x, viewport.pan_y);
    state.er_zoom = viewport.zoom;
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
        && !super::er::metadata::pending(state)
        && super::er::metadata::current(state, &[])
}

fn er_close_button(theme: tok::Theme, epoch: u64) -> El {
    let action = move |state: &mut AppState, tx: &mut Tx| state.close_er_with_focus(epoch, tx);
    let el = row()
        .key("er-close")
        .h(24.0)
        .px(8.0)
        .center_y()
        .radius(6.0)
        .fill(theme.control_off)
        .role("button")
        .focusable(true)
        .label(t("common.close").to_owned())
        .child(text("×").font(type_::LABEL).color(theme.text))
        .on_press_tx(action);
    crate::ui::dialog::focused_enter(el, "er-close".into(), action)
}

pub fn er_view(
    state: &AppState,
    database: &str,
    schema: &str,
    theme: tok::Theme,
    dark: bool,
) -> El {
    if er_ready_empty(state, database, schema) {
        return col()
            .key("er-page")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(
                col()
                    .key("er-empty-schema")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .center()
                    .child(
                        text(t("erDiagram.noTables"))
                            .key("er-empty-schema-label")
                            .font(type_::LABEL)
                            .color(theme.text_secondary),
                    ),
            )
            .children((!state.database_row_er_foreground()).then(|| {
                row()
                    .key("er-empty-close-holder")
                    .pin(None, Some(12.0), Some(12.0), None)
                    .child(er_close_button(theme, state.er_graph_epoch))
            }));
    }
    let (graph, table_count, relationship_count, ready, relation_caption_help, routes) =
        er_graph(state, database, schema);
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
                    super::er::open_table::target(state, database, schema, &n.id)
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
                        super::er::open_table::open_primary(s, target);
                    }
                }
                GraphAction::ToggleCollapse { node } if table_names.contains(&node) => {
                    let count = super::er::metadata::table(s, &node)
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
        Some(target) => super::er::open_table::bind_target(target.clone(), card),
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
        edge: Some(rune::oklch(0.77, 0.115, 232.0)),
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
    let prediction = ready
        .then(|| super::er::metadata::prediction(state))
        .flatten();
    if let Some((_, relations)) = prediction {
        decor.edge = Some(crate::ui::kit::kit(dark).c.text_accent);
        let drawn_edge_ids = graph.edges.iter().map(|edge| edge.id.as_str()).collect();
        decor.dashed_edges =
            super::er::mounted_prediction::styles(relations, &drawn_edge_ids, dark);
    }
    let visible_predictions = decor.dashed_edges.len();
    let declared = decor.edge.unwrap_or(accent);
    for node in &graph.nodes {
        let Ok(Some(data)) = super::er::metadata::table(state, &node.id) else {
            continue;
        };
        for column in &node.columns {
            let mut badges = Vec::new();
            if data.primary_keys.contains(&column.id) {
                badges.push(GraphBadge {
                    label: "PK",
                    color: rune::oklch(0.73, 0.16, 85.0),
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
    let export = super::er::native_export::controls(state, &graph, palette, &decor, ready, theme);
    #[cfg(target_arch = "wasm32")]
    let export = None::<El>;
    #[cfg(not(target_arch = "wasm32"))]
    let export_status = super::er::native_export::status(state, theme);
    #[cfg(target_arch = "wasm32")]
    let export_status = None::<El>;
    let stats_separator = || {
        text("·")
            .font(type_::LABEL)
            .color(theme.separator)
            .a11y_hidden()
    };
    let has_export = export.is_some();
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
    let fit_nodes = graph.nodes;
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
    let relation_label = text(relationship_count)
        .key("er-relationship-count")
        .font(type_::LABEL)
        .color(theme.text_secondary);
    let relation_label = if narrow {
        relation_label.grow(1.0).min_w(0.0).wrap()
    } else {
        relation_label
    };
    col()
        .key("er-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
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
                    TextField::new("er-diagram-search", &state.er_search)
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
                    text(t("erDiagram.tableCount").replace("{count}", &table_count.to_string()))
                        .key("er-table-count")
                        .font(type_::LABEL)
                        .color(theme.text_secondary),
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
                    |s| {
                        let view = GraphViewport {
                            pan_x: s.er_pan.0,
                            pan_y: s.er_pan.1,
                            zoom: s.er_zoom,
                        };
                        let [w, h] = s.er_graph_interaction.size();
                        apply_er_viewport(s, view.zoom_for(ER_CAMERA, 1.2, w / 2.0, h / 2.0));
                    },
                ))
                .child(er_button(
                    "er-diagram-zoom-out",
                    "−",
                    t("erDiagram.zoomOut"),
                    theme,
                    |s| {
                        let view = GraphViewport {
                            pan_x: s.er_pan.0,
                            pan_y: s.er_pan.1,
                            zoom: s.er_zoom,
                        };
                        let [w, h] = s.er_graph_interaction.size();
                        apply_er_viewport(s, view.zoom_for(ER_CAMERA, 1.0 / 1.2, w / 2.0, h / 2.0));
                    },
                ))
                .child(er_button(
                    "er-diagram-relayout",
                    "⟲",
                    t("erDiagram.relayout"),
                    theme,
                    |s| {
                        if super::er::metadata::pending(s) {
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
                    super::er::mounted_prediction::legend(state, pref, visible_predictions, dark)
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
                        .child(
                            text(t("erDiagram.legendDeclared"))
                                .font(type_::LABEL)
                                .color(theme.text_secondary),
                        )
                })),
        )
}

fn er_button(
    key: &str,
    glyph: &str,
    label: &str,
    theme: tok::Theme,
    press: impl Fn(&mut AppState) + 'static,
) -> El {
    row()
        .key(key.to_owned())
        .h(24.0)
        .px(8.0)
        .center_y()
        .radius(6.0)
        .fill(theme.control_off)
        .role("button")
        .focusable(true)
        .label(label.to_owned())
        .child(text(glyph.to_owned()).font(type_::LABEL).color(theme.text))
        .on_press(press)
}

/// A table tab shows the view switcher above either the data grid or the DDL.
pub fn structure_notice(state: &AppState, table: &str) -> Option<String> {
    if state.selected_bound_table().is_some() {
        return match bound_structure_result(state) {
            Some(Ok(_)) => None,
            Some(Err(error)) => Some(error.clone()),
            None => Some(t("common.loading").to_owned()),
        };
    }
    match state.structures.get(table) {
        None => {
            Some("the table's structure is not loaded — switch the view or reopen the table".into())
        }
        Some(StructureState { loading: true, .. }) => Some("reading the table's structure…".into()),
        Some(StructureState {
            error: Some(error), ..
        }) => Some(error.clone()),
        Some(StructureState { data: Some(_), .. }) => None,
        Some(StructureState { data: None, .. }) => {
            Some("the table's structure is not loaded — switch the view or reopen the table".into())
        }
    }
}

/// One thin notice row for a structure view (E1): the loading, error or
/// not-loaded sentence in the list's own skin.
pub fn notice_row(key: &str, sentence: &str, theme: tok::Theme) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .h(28.0)
        .px(8.0)
        .center_y()
        .child(
            text(sentence.to_owned())
                .font(type_::LABEL)
                .color(theme.text_secondary),
        )
}

/// The column list: name, type, nullability, primary key and default — one row per column, plus the
/// drafts section. The official list is read-only; drafts are separate.
pub fn columns_view(state: &AppState, title: &str, theme: tok::Theme, dark: bool) -> El {
    // E1: the cache is the only read — the job's columns segment renders.
    let structure = state
        .structures
        .get(title)
        .and_then(|entry| entry.data.as_ref());
    let (mut list, summary) = match structure.filter(|_| connected_columns_owner(state, title)) {
        Some(owned) => {
            let (list, summary) = connected_column_rows(state, title, owned, theme, dark);
            (list, Some(summary))
        }
        None => (
            read_only_column_rows(structure.map_or(&[], |data| data.columns.as_slice()), theme),
            None,
        ),
    };
    if let Some(sentence) = structure_notice(state, title) {
        list = list.child(notice_row("columns-structure-notice", &sentence, theme));
    }
    list = list.children(
        (state.grid.read_only_reason().is_none())
            .then(|| column_drafts_section(state, title, theme, dark)),
    );
    if let Some(summary) = summary {
        col()
            .key("connected-columns-pane")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(super::structure_view::table_header(title, dark))
            .child(
                col()
                    .key("connected-columns-scroll")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(list),
            )
            .child(summary)
    } else {
        list
    }
}

/// The unqualified structure cache is valid here only for the active native
/// session and a uniquely resolved catalog table. Demos and attached/bound
/// inspection have distinct routes and retain their own layout.
pub(super) fn connected_columns_owner(state: &AppState, title: &str) -> bool {
    state.active == Section::Workspace
        && state.table_view == TableView::Columns
        && state.selected_bound_table().is_none()
        && state.desktop_connection.is_some()
        && state.navigator_value_search_session_generation.is_some()
        && state.connect_loading.is_none()
        && state.grid.has_page()
        && state.grid.table_label() == title
        && state
            .tabs
            .selected()
            .is_some_and(|tab| tab.kind == TabKind::Table && tab.title == title)
        && state.desktop_catalog.as_ref().is_some_and(|catalog| {
            let mut matches = catalog
                .databases
                .iter()
                .flat_map(|db| &db.schemas)
                .flat_map(|schema| {
                    schema
                        .tables
                        .iter()
                        .map(|name| (name, true))
                        .chain(schema.views.iter().map(|name| (name, false)))
                })
                .filter(|(name, _)| name.as_str() == title);
            matches.next().is_some_and(|(_, table)| table) && matches.next().is_none()
        })
}

fn read_only_column_rows(columns: &[datazen_ui_api::ColumnSpec], theme: tok::Theme) -> El {
    let header = |label: &str, width: f32| {
        row()
            .w(width)
            .h(24.0)
            .px(8.0)
            .center_y()
            .child(text(label).font(type_::LABEL).color(theme.text_secondary))
    };
    let mut list = col()
        .key("columns-list")
        .w_full()
        .radius(8.0)
        .fill(theme.control_off)
        .child(
            row()
                .key("columns-header")
                .w_full()
                .h(24.0)
                .child(header(t("structView.fieldName"), 240.0))
                .child(header(t("structView.type"), 140.0))
                .child(header(t("structView.nullable"), 100.0)),
        );
    for (index, column) in columns.iter().enumerate() {
        let cell = |value: &str, width: f32| {
            row()
                .w(width)
                .h(24.0)
                .px(8.0)
                .center_y()
                .child(text(value.to_owned()).font(type_::LABEL).color(theme.text))
        };
        list = list.child(
            row()
                .key(format!("column-row-{index}"))
                .w_full()
                .h(24.0)
                .child(cell(&column.name, 240.0))
                .child(cell(&column.sql_type, 140.0))
                .child(cell(if column.nullable { "yes" } else { "no" }, 100.0)),
        );
    }
    list
}

pub(super) fn bound_structure_result(
    state: &AppState,
) -> Option<&Result<datazen_ui_api::TableStructure, String>> {
    state
        .bound_structure
        .as_ref()
        .and_then(|(_, owner, result)| {
            (state.selected_bound_table() == Some(owner))
                .then_some(result.as_ref())
                .flatten()
        })
}

fn table_structure<'a>(
    state: &'a AppState,
    title: &str,
) -> Option<&'a datazen_ui_api::TableStructure> {
    if state.selected_bound_table().is_some() {
        return bound_structure_result(state)?.as_ref().ok();
    }
    state.structures.get(title)?.data.as_ref()
}

/// Only the exact published structure result, never the bare-title cache.
pub(crate) fn bound_columns_view(state: &AppState, theme: tok::Theme) -> El {
    match bound_structure_result(state) {
        Some(Ok(structure)) => read_only_column_rows(&structure.columns, theme),
        Some(Err(error)) => notice_row("bound-structure-error", error, theme),
        None => notice_row("bound-structure-loading", t("common.loading"), theme),
    }
}

fn connected_indexes_owner(state: &AppState, title: &str) -> bool {
    state.active == Section::Workspace
        && state.table_view == TableView::Indexes
        && state.selected_bound_table().is_none()
        && state.desktop_connection.is_some()
        && state.navigator_value_search_session_generation.is_some()
        && state.connect_loading.is_none()
        && state.grid.has_page()
        && state.grid.table_label() == title
        && state
            .tabs
            .selected()
            .is_some_and(|tab| tab.kind == TabKind::Table && tab.title == title)
        && state.desktop_catalog.as_ref().is_some_and(|catalog| {
            let mut matches = catalog
                .databases
                .iter()
                .flat_map(|db| &db.schemas)
                .flat_map(|schema| {
                    schema
                        .tables
                        .iter()
                        .map(|name| (name, true))
                        .chain(schema.views.iter().map(|name| (name, false)))
                })
                .filter(|(name, _)| name.as_str() == title);
            matches.next().is_some_and(|(_, table)| table) && matches.next().is_none()
        })
}

/// The content pane owns the maximum, not a fixed-size detached dialog.
fn connected_index_scroll_height() -> f32 {
    let pane = rune::memo::layout_size("content-view-panes");
    let tabs = rune::memo::layout_size("table-view-switcher");
    match (pane, tabs) {
        (Some([_, pane_height]), Some([_, tabs_height])) => {
            (pane_height - tabs_height - 40.0 - 34.0).max(0.0)
        }
        _ => 180.0,
    }
}

fn connected_index_rows(
    state: &AppState,
    title: &str,
    indexes: &[datazen_ui_api::IndexSpec],
    theme: tok::Theme,
) -> El {
    use super::{indexes_view::IndexesAction, native_indexes};
    let owner = native_indexes::owner(state, title);
    let can_drop = owner.is_some() && state.desktop.read_native_safe_mode() == Ok(false);
    let count = t("common.indexCount").replace("{count}", &indexes.len().to_string());
    let mut view = col()
        .key("indexes-list")
        .w_full()
        .min_w(0.0)
        .fill(theme.card)
        .child(
            row()
                .key("connected-index-summary")
                .w_full()
                .h(40.0)
                .px(12.0)
                .gap(8.0)
                .center_y()
                .child(
                    text(title.to_owned())
                        .font(type_::LABEL)
                        .color(theme.text)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    text(count)
                        .font(type_::LABEL)
                        .color(theme.text_secondary)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(row().grow(1.0))
                .children(owner.as_ref().map(|owner| {
                    native_indexes::control(
                        owner,
                        "idx-new-index".into(),
                        t("common.newIndex"),
                        IndexesAction::OpenCreate,
                    )
                })),
        );
    if indexes.is_empty() {
        return view.child(
            row()
                .key("indexes-empty")
                .w_full()
                .min_h(88.0)
                .px(12.0)
                .center()
                .child(
                    text(t("indexes.noIndexes"))
                        .font(type_::LABEL)
                        .color(theme.text_secondary)
                        .wrap(),
                ),
        );
    }
    let fields = [
        ("name", t("indexes.colName"), 1.3, 0.0),
        ("columns", t("indexes.colColumns"), 2.0, 0.0),
        ("type", t("indexes.colType"), 0.0, 74.0),
        ("unique", t("indexes.colUnique"), 0.0, 72.0),
        ("primary", t("indexes.colPrimary"), 0.0, 76.0),
    ];
    let cell = |key: String, label: String, weight: f32, width: f32, ink: Color| {
        let item = row().key(key).h_full().px(12.0).center_y().child(
            text(label.clone())
                .font(type_::LABEL)
                .color(ink)
                .min_w(0.0)
                .truncate()
                .help(label),
        );
        if weight > 0.0 {
            item.grow(weight).min_w(0.0)
        } else {
            item.w(width).min_w(width)
        }
    };
    let separator = |line: El| {
        line.border_sides([0.0, 0.0, 1.0, 0.0], theme.card_border)
            .border_layout()
    };
    let mut header = separator(row().key("indexes-header").w_full().h(34.0).fill(theme.bg));
    for (id, heading, weight, width) in fields {
        header = header.child(cell(
            format!("connected-index-header-{id}"),
            heading.to_owned(),
            weight,
            width,
            theme.text_secondary,
        ));
    }
    if can_drop {
        header = header.child(row().w(68.0).min_w(68.0));
    }
    let mut rows = col().key("connected-indexes-rows").w_full().min_w(0.0);
    for (index, item) in indexes.iter().enumerate() {
        let mut line = separator(row().key(format!("index-row-{index}")).w_full().h(34.0));
        for ((id, _, weight, width), label) in fields.into_iter().zip([
            item.name.clone(),
            item.columns.join(", "),
            item.index_type.clone().unwrap_or_else(|| "—".into()),
            if item.unique {
                "YES".into()
            } else {
                "NO".into()
            },
            match item.primary {
                Some(true) => "YES",
                Some(false) => "NO",
                None => "—",
            }
            .into(),
        ]) {
            line = line.child(cell(
                format!("connected-index-{id}-{index}"),
                label,
                weight,
                width,
                theme.text,
            ));
        }
        if let Some(owner) = owner.as_ref().filter(|_| can_drop) {
            let action = (item.primary == Some(false)).then(|| {
                native_indexes::control(
                    owner,
                    format!("idx-delete-index-{}", item.name),
                    t("common.delete"),
                    IndexesAction::RequestDelete(item.name.clone()),
                )
            });
            line = line.child(row().w(68.0).min_w(68.0).center_y().children(action));
        }
        rows = rows.child(line);
    }
    view.child(header).child(
        col()
            .key("connected-indexes-scroll")
            .w_full()
            .max_h(connected_index_scroll_height())
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .child(rows),
    )
}

/// The index list: name, ordered columns, type, uniqueness and primary status.
pub fn indexes_view(state: &AppState, title: &str, theme: tok::Theme, dark: bool) -> El {
    if let (Some(tab), Some(session)) = (
        state.tabs.selected(),
        state.navigator_value_search_session_generation,
    ) {
        let loading = if state.selected_bound_table().is_some() {
            bound_structure_result(state).is_none()
        } else {
            state
                .structures
                .get(title)
                .is_some_and(|entry| entry.loading)
        };
        let tab_id = tab.id;
        let table = title.to_owned();
        let retry = std::rc::Rc::new(move |current: &mut AppState| {
            if current.active == Section::Workspace
                && current.table_view == TableView::Indexes
                && current.navigator_value_search_session_generation == Some(session)
                && current
                    .tabs
                    .selected()
                    .is_some_and(|tab| tab.id == tab_id && tab.title == table)
            {
                super::native_indexes::retry(current, &table);
            }
        });
        let notice = structure_notice(state, title);
        if let Some(status) = super::indexes_view::load_status(
            loading,
            super::native_indexes::failure(state, title).or(notice.as_deref()),
            retry,
            dark,
        ) {
            return status;
        }
    }
    if connected_indexes_owner(state, title) && structure_notice(state, title).is_none() {
        if let Some(structure) = table_structure(state, title) {
            return connected_index_rows(state, title, &structure.indexes, theme);
        }
    }
    // Preserve legacy, bound, loading, and error presentation.
    let indexes = table_structure(state, title)
        .map(|data| data.indexes.as_slice())
        .unwrap_or_default();
    let header = |label: &str, width: f32| {
        row()
            .w(width)
            .h(24.0)
            .px(8.0)
            .center_y()
            .child(text(label).font(type_::LABEL).color(theme.text_secondary))
    };
    let mut list = col()
        .key("indexes-list")
        .w_full()
        .radius(8.0)
        .fill(theme.control_off)
        .child(
            row()
                .key("indexes-header")
                .w_full()
                .h(24.0)
                .child(header(t("indexes.colName"), 260.0))
                .child(header(t("indexes.columns"), 320.0))
                .child(header(t("indexes.colUnique"), 100.0)),
        );
    for (index, spec) in indexes.iter().enumerate() {
        let cell = |value: &str, width: f32| {
            row()
                .w(width)
                .h(24.0)
                .px(8.0)
                .center_y()
                .child(text(value.to_owned()).font(type_::LABEL).color(theme.text))
        };
        list = list.child(
            row()
                .key(format!("index-row-{index}"))
                .w_full()
                .h(24.0)
                .child(cell(&spec.name, 260.0))
                .child(cell(&spec.columns.join(", "), 320.0))
                .child(cell(if spec.unique { "yes" } else { "no" }, 100.0)),
        );
    }
    if let Some(sentence) = structure_notice(state, title) {
        list = list.child(notice_row("indexes-structure-notice", &sentence, theme));
    }
    list
}
/// A distinct ordinary-table route. Only a loaded live session whose simple
/// table name resolves uniquely can label an empty foreign-key result as fact.
fn connected_foreign_keys_owner(state: &AppState, title: &str) -> bool {
    state.active == Section::Workspace
        && state.table_view == TableView::ForeignKeys
        && state.selected_bound_table().is_none()
        && state.desktop_connection.is_some()
        && state.navigator_value_search_session_generation.is_some()
        && state.connect_loading.is_none()
        && state.grid.has_page()
        && state.grid.table_label() == title
        && state
            .tabs
            .selected()
            .is_some_and(|tab| tab.kind == TabKind::Table && tab.title == title)
        && state.desktop_catalog.as_ref().is_some_and(|catalog| {
            let mut matches = catalog
                .databases
                .iter()
                .flat_map(|db| &db.schemas)
                .flat_map(|schema| {
                    schema
                        .tables
                        .iter()
                        .map(|name| (name, true))
                        .chain(schema.views.iter().map(|name| (name, false)))
                })
                .filter(|(name, _)| name.as_str() == title);
            matches.next().is_some_and(|(_, table)| table) && matches.next().is_none()
        })
}

fn connected_foreign_key_rows(
    title: &str,
    keys: &[datazen_ui_api::ForeignKeySpec],
    actions: Option<&[datazen_ui_api::NativeForeignKeyActions]>,
    theme: tok::Theme,
) -> El {
    let mut view = col().key("fks-list").w_full().min_w(0.0).fill(theme.card);
    if keys.is_empty() {
        return view.child(
            row()
                .key("fks-empty")
                .w_full()
                .min_h(88.0)
                .px(12.0)
                .center()
                .child(
                    text(t("fk.noForeignKeys"))
                        .font(type_::LABEL)
                        .color(theme.text_secondary)
                        .wrap(),
                ),
        );
    }
    let has_update = actions.is_some_and(|rows| rows.iter().any(|row| row.on_update.is_some()));
    let has_delete = actions.is_some_and(|rows| rows.iter().any(|row| row.on_delete.is_some()));
    let headings = [
        ("name", t("fk.constraintName"), 1.0),
        ("source", t("fk.localColumn"), 1.3),
        ("target-table", t("fk.refTable"), 1.2),
        ("target-columns", t("fk.refColumn"), 1.3),
    ];
    let cell = |key: String, label: String, weight: f32, ink: Color| {
        row()
            .key(key)
            .grow(weight)
            .min_w(0.0)
            .h_full()
            .px(12.0)
            .center_y()
            .child(
                text(label.clone())
                    .font(type_::LABEL)
                    .color(ink)
                    .min_w(0.0)
                    .truncate()
                    .help(label),
            )
    };
    let separator = |line: El| {
        line.border_sides([0.0, 0.0, 1.0, 0.0], theme.card_border)
            .border_layout()
    };
    let count = t("common.foreignKeyCount").replace("{count}", &keys.len().to_string());
    view = view.child(
        row()
            .key("connected-fk-summary")
            .w_full()
            .h(40.0)
            .px(12.0)
            .gap(8.0)
            .center_y()
            .child(
                text(title.to_owned())
                    .font(type_::LABEL)
                    .color(theme.text)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(
                text(count)
                    .font(type_::LABEL)
                    .color(theme.text_secondary)
                    .min_w(0.0)
                    .truncate(),
            ),
    );
    let mut header = separator(row().key("fks-header").w_full().h(34.0).fill(theme.bg));
    for (id, heading, weight) in headings {
        header = header.child(cell(
            format!("connected-fk-header-{id}"),
            heading.to_owned(),
            weight,
            theme.text_secondary,
        ));
    }
    for (id, heading, present) in [
        ("on-update", "ON UPDATE", has_update),
        ("on-delete", "ON DELETE", has_delete),
    ] {
        if present {
            header = header.child(cell(
                format!("connected-fk-header-{id}"),
                heading.into(),
                1.0,
                theme.text_secondary,
            ));
        }
    }
    view = view.child(header);
    for (index, key) in keys.iter().enumerate() {
        // Preserve the delivered order. An unknown reference is not evidence
        // for any implicit parent key, nor for a fabricated target schema.
        let target_columns = if key.target_columns.is_empty() {
            "—".to_owned()
        } else {
            key.target_columns
                .iter()
                .map(|name| {
                    if name.is_empty() {
                        "—"
                    } else {
                        name.as_str()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut line = separator(row().key(format!("fk-row-{index}")).w_full().h(34.0));
        for ((id, _, weight), label) in headings.into_iter().zip([
            key.name.clone(),
            key.columns.join(", "),
            key.target_table.clone(),
            target_columns,
        ]) {
            line = line.child(cell(
                format!("connected-fk-{id}-{index}"),
                label,
                weight,
                theme.text,
            ));
        }
        let action = actions.and_then(|rows| rows.get(index));
        for (id, present, rule) in [
            (
                "on-update",
                has_update,
                action.and_then(|a| a.on_update.as_deref()),
            ),
            (
                "on-delete",
                has_delete,
                action.and_then(|a| a.on_delete.as_deref()),
            ),
        ] {
            if present {
                line = line.child(cell(
                    format!("connected-fk-{id}-{index}"),
                    rule.unwrap_or("—").to_owned(),
                    1.0,
                    theme.text,
                ));
            }
        }
        view = view.child(line);
    }
    view
}

pub fn foreign_keys_view(state: &AppState, title: &str, theme: tok::Theme) -> El {
    if connected_foreign_keys_owner(state, title) && structure_notice(state, title).is_none() {
        if let Some(structure) = table_structure(state, title) {
            return connected_foreign_key_rows(
                title,
                &structure.foreign_keys,
                state.connected_fk_actions_for(title),
                theme,
            );
        }
    }
    // Legacy and loading/error routes retain their original presentation.
    let keys = table_structure(state, title)
        .map(|data| data.foreign_keys.as_slice())
        .unwrap_or_default();
    let header = |label: &str, width: f32| {
        row()
            .w(width)
            .h(24.0)
            .px(8.0)
            .center_y()
            .child(text(label).font(type_::LABEL).color(theme.text_secondary))
    };
    let mut list = col()
        .key("fks-list")
        .w_full()
        .radius(8.0)
        .fill(theme.control_off)
        .child(
            row()
                .key("fks-header")
                .w_full()
                .h(24.0)
                .child(header("Name", 260.0))
                .child(header(t("indexes.columns"), 240.0))
                .child(header("References", 320.0)),
        );
    for (index, key) in keys.iter().enumerate() {
        let cell = |value: &str, width: f32| {
            row()
                .w(width)
                .h(24.0)
                .px(8.0)
                .center_y()
                .child(text(value.to_owned()).font(type_::LABEL).color(theme.text))
        };
        let references = format!("{} ({})", key.target_table, key.target_columns.join(", "));
        list = list.child(
            row()
                .key(format!("fk-row-{index}"))
                .w_full()
                .h(24.0)
                .child(cell(&key.name, 260.0))
                .child(cell(&key.columns.join(", "), 240.0))
                .child(cell(&references, 320.0)),
        );
    }
    if let Some(sentence) = structure_notice(state, title) {
        list = list.child(notice_row("fks-structure-notice", &sentence, theme));
    }
    list
}
