//! The active qualified ER receipt owns the prediction inputs and the computed graph.
use super::build_er_graph::{dedupe_symmetric_predictions, ErColumnPair, ErPredictedRelation};
use crate::graph_canvas::{GraphAnchor, GraphEdge};
use datazen_ui_api::{
    from_verified_catalog,
    native_er_catalog::{Reply, Request, Table},
    predict_relations, PredictionTable,
};
use std::{
    cell::OnceCell,
    collections::{BTreeMap, HashMap, HashSet},
};

#[derive(Default)]
pub(crate) struct Cache {
    inputs: OnceCell<Option<Vec<PredictionTable>>>,
    edges: OnceCell<Vec<ErPredictedRelation>>,
}

impl Cache {
    pub(super) fn inputs(
        &self,
        request: &Request,
        tables: &BTreeMap<String, Table>,
    ) -> Option<&[PredictionTable]> {
        self.inputs
            .get_or_init(|| {
                if request.attachment.engine != "sqlite" {
                    return None;
                }
                let reply = Reply {
                    request: request.clone(),
                    result: Ok(tables.values().cloned().collect()),
                };
                from_verified_catalog(request, None, &reply)
            })
            .as_deref()
    }

    pub(super) fn edges(&self, inputs: &[PredictionTable]) -> &[ErPredictedRelation] {
        self.edges.get_or_init(|| {
            let names: HashMap<_, _> = inputs.iter().map(|t| (&t.id, &t.name)).collect();
            let candidates = predict_relations(inputs, &Default::default())
                .into_iter()
                .filter_map(|c| {
                    Some(ErPredictedRelation {
                        id: c.id,
                        from_table: (*names.get(&c.from_table)?).clone(),
                        to_table: (*names.get(&c.to_table)?).clone(),
                        column_pairs: c
                            .column_pairs
                            .into_iter()
                            .map(|p| ErColumnPair {
                                left: p.left,
                                right: p.right,
                            })
                            .collect(),
                        score: c.score,
                        ambiguous: c.ambiguous,
                    })
                })
                .collect::<Vec<_>>();
            dedupe_symmetric_predictions(&candidates)
        })
    }
}

pub(crate) fn edge_id(index: usize) -> String {
    format!("prediction-{index}~")
}

pub(crate) fn edge(index: usize, relation: &ErPredictedRelation) -> Option<GraphEdge> {
    let first = relation.column_pairs.first()?;
    Some(GraphEdge {
        // Declared edge IDs end in a numeric constraint index.
        id: edge_id(index),
        from: GraphAnchor {
            node: relation.from_table.clone(),
            column: Some(first.left.clone()),
        },
        to: GraphAnchor {
            node: relation.to_table.clone(),
            column: Some(first.right.clone()),
        },
        label: None,
        selectable: false,
        selected: false,
    })
}

pub(crate) fn styles(
    relations: &[ErPredictedRelation],
    drawn_edges: &HashSet<&str>,
    dark: bool,
) -> HashMap<String, crate::graph_canvas::DashedEdge> {
    use crate::graph_canvas::DashedEdge;
    let ink = crate::ui::kit::kit(dark).c.warning.fg;
    relations
        .iter()
        .enumerate()
        .filter_map(|(index, r)| {
            let id = edge_id(index);
            if !drawn_edges.contains(id.as_str()) {
                return None;
            }
            let (on, off) = super::er_relation_legend::PREDICTED_DASH;
            let style = if r.ambiguous {
                DashedEdge {
                    color: ink.alpha(0.3),
                    on: 2.0,
                    off: 5.0,
                }
            } else {
                DashedEdge {
                    color: ink,
                    on,
                    off,
                }
            };
            Some((id, style))
        })
        .collect()
}

pub(crate) fn legend(
    state: &crate::AppState,
    preference: datazen_ui_api::NativeFkPrediction,
    predicted_count: usize,
    dark: bool,
) -> rune::El {
    use super::{
        er_relation_legend::{er_relation_legend, ErRelationLegendVm},
        metadata::State,
    };
    let State::Ready(_, tables, cache) = &state.er_metadata else {
        return rune::col();
    };
    let epoch = state.er_graph_epoch;
    let vm = ErRelationLegendVm {
        declared_count: tables.values().map(|t| t.foreign_keys.len()).sum(),
        predicted_count,
        prediction_enabled: preference.enabled,
    };
    let legend = er_relation_legend(
        &vm,
        dark,
        Some(std::rc::Rc::new(
            move |state: &mut crate::AppState, enabled| {
                if state.er_graph_epoch != epoch
                    || state.visible_er_schema().is_none()
                    || !super::metadata::prediction(state).is_some_and(|(p, _)| p == preference)
                {
                    return;
                }
                let failed = state.save_fk_prediction(preference, enabled).is_err();
                if let State::Ready(_, _, cache) = &state.er_metadata {
                    cache.prediction_error.set(failed);
                }
            },
        )),
    );
    if cache.prediction_error.get() {
        legend.child(
            rune::text(crate::i18n::t("settings.nativeFkPredictionSaveFailed"))
                .role("status")
                .key("er-prediction-save-error")
                .wrap(),
        )
    } else {
        legend
    }
}
