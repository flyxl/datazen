use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct ErColumnPair {
    pub left: String,
    pub right: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ErPredictedRelation {
    pub id: String,
    pub from_table: String,
    pub to_table: String,
    pub column_pairs: Vec<ErColumnPair>,
    pub score: f64,
    pub ambiguous: bool,
}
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
