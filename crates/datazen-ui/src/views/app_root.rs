
use crate::state_def::AppState;
use rune::{Cx, El};

use super::main_page;

pub fn app_root(state: &AppState, cx: &mut Cx<AppState>) -> El {
    window_content(state, cx)
}

fn window_content(state: &AppState, cx: &mut Cx<AppState>) -> El {
    main_page(state, cx)
}
