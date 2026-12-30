use datazen_ui::views::er::build_er_graph::{
    dedupe_symmetric_predictions, ErColumnPair, ErPredictedRelation,
};

fn prediction(
    id: &str,
    from: &str,
    to: &str,
    pairs: &[(&str, &str)],
    score: f64,
) -> ErPredictedRelation {
    ErPredictedRelation {
        id: id.to_owned(),
        from_table: from.to_owned(),
        to_table: to.to_owned(),
        column_pairs: pairs
            .iter()
            .map(|(left, right)| ErColumnPair {
                left: (*left).to_owned(),
                right: (*right).to_owned(),
            })
            .collect(),
        score,
        ambiguous: false,
    }
}

#[test]
fn dedupe_keeps_the_strongest_direction_and_first_wins_on_a_tie() {
    let relations = [
        prediction("a", "orders", "users", &[("user_id", "id")], 0.5),
        prediction("b", "users", "orders", &[("id", "user_id")], 0.7),
        prediction("c", "orders", "users", &[("user_id", "id")], 0.7),
    ];
    let deduped = dedupe_symmetric_predictions(&relations);
    // Same table pair, same columns: three guesses collapse to one. The
    // strongest direction wins, and a tie never displaces the first one
    // reported at that strength.
    assert_eq!(deduped.len(), 1);
    assert_eq!(deduped[0].id, "b");

    let different = [
        prediction("d", "orders", "users", &[("id", "name")], 0.6),
        prediction("e", "orders", "users", &[("name", "email")], 0.6),
    ];
    assert_eq!(dedupe_symmetric_predictions(&different).len(), 2);
}
