//! Resolve the current ER schema once for the screen and export checks.
use super::frame_timing::{FrameTiming, Phase};
use crate::graph_canvas::{
    GraphAnchor, GraphColumn, GraphEdge, GraphMetrics, GraphNode, GraphPoint, GraphView,
    GraphViewport,
};
use crate::{i18n::t, state_def::AppState};
use datazen_ui_api::Catalog;
use std::borrow::Cow;

pub(super) const ER_METRICS: GraphMetrics = GraphMetrics {
    width: super::node_metrics::ER_NODE_WIDTH,
    header: super::node_metrics::ER_HEADER_HEIGHT,
    row: super::node_metrics::ER_COLUMN_ROW_HEIGHT,
    footer: 2.0,
};

pub(super) fn er_columns_collapsed(state: &AppState, table: &str, columns: usize) -> bool {
    state
        .er_collapsed_overrides
        .get(table)
        .copied()
        .unwrap_or(columns > super::node_metrics::ER_AUTO_COLLAPSE_COLUMNS)
}

pub(super) struct Diagram {
    pub graph: GraphView,
    pub table_count: usize,
    pub relationship_count: String,
    pub ready: bool,
    pub relation_caption_help: std::collections::HashMap<String, String>,
    pub routes: super::mounted_layered::Routes,
}

pub(super) fn viewport(state: &AppState) -> GraphViewport {
    GraphViewport {
        pan_x: state.er_pan.0,
        pan_y: state.er_pan.1,
        zoom: state.er_zoom,
    }
}

/// Borrow the live session's catalog; only the demo port returns an owned
/// catalog. A present but empty live catalog must never fall back to demo.
fn diagram_catalog(state: &AppState) -> Cow<'_, Catalog> {
    state
        .desktop_catalog
        .as_ref()
        .map(Cow::Borrowed)
        .unwrap_or_else(|| Cow::Owned(state.catalog()))
}

pub(super) fn er_graph(
    state: &AppState,
    database: &str,
    schema: &str,
    timing: &mut FrameTiming,
) -> Diagram {
    let catalog = diagram_catalog(state);
    let tables = catalog
        .databases
        .iter()
        .find(|db| db.name == database)
        .and_then(|db| db.schemas.iter().find(|node| node.name == schema))
        .map(|node| node.tables.as_slice())
        .unwrap_or_default();
    let mut declared = 0;
    let mut loading = false;
    let mut unavailable = !super::metadata::current(state, tables);
    let facts: std::collections::HashMap<_, _> = tables
        .iter()
        .filter_map(|table| match super::metadata::table(state, table) {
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
        .then(|| super::metadata::prediction(state))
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
            if let Some(edge) = super::mounted_prediction::edge(index, relation) {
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
    timing.checkpoint(Phase::CatalogDto);
    // Don't repeatedly solve partially loaded diagrams. Once all catalog
    // reads resolve, use the same exact cache for every presentation repaint.
    let placed = (!loading && !unavailable).then(|| {
        super::metadata::timing(state, "layout_and_routes", nodes.len(), || {
            super::mounted_layered::place(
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
    timing.checkpoint(Phase::LayoutRoutes);
    // Label placement uses the final node positions. Keep the first match
    // when a catalog supplies duplicate names.
    let mut positions = std::collections::HashMap::with_capacity(nodes.len());
    for node in &nodes {
        positions.entry(node.id.as_str()).or_insert(node.position.x);
    }
    for edge in &mut edges {
        // React fits authentic captions to the live horizontal clearance and
        // shows them even with no selection/hover. Self loops have no gap.
        if edge.from.node == edge.to.node {
            continue;
        }
        let Some((a, b)) = positions
            .get(edge.from.node.as_str())
            .zip(positions.get(edge.to.node.as_str()))
        else {
            continue;
        };
        let Some(columns) = caption_columns.get(&edge.id) else {
            continue;
        };
        let gap = ((a - b).abs() - ER_METRICS.width).max(0.0);
        let caption = super::edge_labels::fit_edge_label(columns, gap);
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
        viewport: viewport(state),
        nodes,
        edges,
        armed: None,
        link_preview: None,
    };
    let diagram = Diagram {
        graph,
        table_count: tables.len(),
        relationship_count,
        ready: !loading && !unavailable && !layout_unavailable && !tables.is_empty(),
        relation_caption_help: caption_columns
            .into_iter()
            .map(|(id, columns)| (id, columns.join(", ")))
            .collect(),
        routes,
    };
    timing.checkpoint(Phase::Captions);
    diagram
}

#[cfg(test)]
mod tests;
