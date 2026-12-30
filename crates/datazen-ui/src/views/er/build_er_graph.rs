//! Shared prediction input and symmetric link selection for the mounted diagram.
use std::collections::HashMap;

/// One column pair of an inferred relationship.
#[derive(Clone, Debug, PartialEq)]
pub struct ErColumnPair {
    pub left: String,
    pub right: String,
}

/// A relationship the engine inferred rather than read from a constraint.
///
/// Structurally a subset of the engine's `RelationCandidate`, redeclared
/// here so the graph builder does not depend on the prediction module for
/// its input shape.
#[derive(Clone, Debug, PartialEq)]
pub struct ErPredictedRelation {
    /// Stable id from the engine, so a dismissal could survive re-prediction.
    pub id: String,
    pub from_table: String,
    pub to_table: String,
    pub column_pairs: Vec<ErColumnPair>,
    pub score: f64,
    /// Another table matched these columns just as well. The engine will
    /// not pick one automatically, and the diagram must not present its
    /// guess as a certain one.
    pub ambiguous: bool,
}
/// Collapse a relationship the engine guessed in both directions into one
/// edge.
///
/// `a.user_id → b.user_id` and `b.user_id → a.user_id` are the same unknown
/// link seen twice; drawing both doubles the lines crossing the canvas
/// without adding information. The key is the table pair plus every column
/// the guess spans, so two genuinely different guesses about the same pair
/// stay two edges. The stronger-scoring direction wins, and a tie keeps the
/// first one the engine reported.
///
/// The output keeps first-occurrence order (the React `Map` semantics), and
/// the stats readout counts the lines that are actually drawn — hence the
/// export.
pub fn dedupe_symmetric_predictions(relations: &[ErPredictedRelation]) -> Vec<ErPredictedRelation> {
    let mut order: Vec<String> = Vec::new();
    let mut best: HashMap<String, ErPredictedRelation> = HashMap::new();
    for relation in relations {
        let mut tables = [&relation.from_table, &relation.to_table];
        tables.sort_unstable();
        let mut columns: Vec<String> = relation
            .column_pairs
            .iter()
            .flat_map(|pair| [&pair.left, &pair.right])
            .map(|name| name.to_lowercase())
            .collect();
        columns.sort_unstable();
        let key = format!("{}\u{0}{}\u{0}{}", tables[0], tables[1], columns.join(","));
        match best.get_mut(&key) {
            Some(existing) if relation.score <= existing.score => {}
            Some(existing) => *existing = relation.clone(),
            None => {
                order.push(key.clone());
                best.insert(key, relation.clone());
            }
        }
    }
    order
        .into_iter()
        .filter_map(|key| best.remove(&key))
        .collect()
}
