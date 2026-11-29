//! The mounted Schema Diff endpoint card. Reuses the live endpoint controls.
use super::endpoint;
use crate::state_def::AppState;
use datazen_ui_api::native_transfer::TransferSide;
use rune::{col, row, tok, El};

const CARD: &str = "native-schema-endpoints-card";
const WIDE: f32 = 768.0;
const INSET: f32 = 24.0;

pub(super) fn view(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let wide = rune::memo::layout_with(CARD, |rect| rect[2] >= WIDE).unwrap_or(false);
    let colors = crate::ui::theme::colors(dark);
    let source = endpoint(state, TransferSide::Source, theme);
    let target = endpoint(state, TransferSide::Target, theme);
    let pair = if wide {
        row().w_full().min_w(0.0).gap(INSET)
            .child(source.w(0.0).grow(1.0).shrink().min_w(0.0))
            .child(target.w(0.0).grow(1.0).shrink().min_w(0.0))
    } else {
        col().w_full().min_w(0.0).gap(INSET)
            .child(source.min_w(0.0))
            .child(target.min_w(0.0))
    };
    col().key(CARD).w_full().min_w(0.0).padding(INSET)
        .radius(8.0).fill(colors.surface_alt).border(1.0, colors.edge).border_layout()
        .child(pair)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_transfer_state::NativeTool;
    use datazen_ui_api::ConnectionProfile;
    use rune::{Cx, Env, Runtime};

    fn mounted_view(state: &AppState, _: &mut Cx<AppState>) -> El {
        super::super::view(state, crate::ui::theme::app_theme(false), false)
    }

    fn geometry(width: f32) -> ([f32; 4], [f32; 4], [f32; 4]) {
        let mut state = AppState::default();
        state.native_transfer.tool = NativeTool::SchemaDiff;
        state.desktop_connections = Some(vec![ConnectionProfile {
            id: "owned-sqlite".into(), name: "Owned SQLite".into(), engine: "sqlite".into(), host: None,
        }]);
        let mut rt = Runtime::new(state, mounted_view, (width, 640.0), Env::new(false, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        let rect = |key: &str| rt.elements().into_iter()
            .find(|el| el.key.as_deref() == Some(key) && !el.exiting)
            .unwrap_or_else(|| panic!("mounted Schema Diff missing {key}")).rect;
        for control in ["native-transfer-source-profile-owned-sqlite", "native-transfer-target-profile-owned-sqlite",
            "native-schema-scope", "native-schema-compare"] {
            assert!(rect(control)[2] > 0.0, "expected real existing {control}");
        }
        (rect(CARD), rect("native-transfer-source"), rect("native-transfer-target"))
    }

    #[test]
    fn mounted_schema_diff_keeps_live_endpoint_controls_side_by_side_at_wide_width() {
        let (card, source, target) = geometry(900.0);
        assert!((source[1] - target[1]).abs() < 1.0);
        assert!((source[2] - target[2]).abs() < 1.0);
        assert!(source[2] > 0.0 && target[0] >= source[0] + source[2] + 23.0);
        assert!(target[0] + target[2] <= card[0] + card[2]);
    }

    #[test]
    fn mounted_schema_diff_stacks_the_same_controls_at_compact_width() {
        let (card, source, target) = geometry(560.0);
        assert!((source[0] - target[0]).abs() < 1.0);
        assert!((source[2] - target[2]).abs() < 1.0);
        assert!(source[2] > 0.0 && target[1] >= source[1] + source[3] + 23.0);
        assert!(target[0] + target[2] <= card[0] + card[2]);
    }
}
