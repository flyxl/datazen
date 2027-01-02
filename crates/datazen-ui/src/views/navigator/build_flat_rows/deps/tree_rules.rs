
pub fn searched_row_levels(
    painted: usize,
    first_hidden_depth: usize,
    searching: bool,
) -> (usize, usize) {
    let hidden = if searching && painted >= first_hidden_depth {
        1
    } else {
        0
    };
    (painted, painted.saturating_sub(hidden))
}

pub fn effective_expanded(own_expanded: bool, force_expand: bool) -> bool {
    own_expanded || force_expand
}
