//! Shared responsive endpoint frame for the mounted native migration tools.
//!
//! The frame arranges the existing live Source/Target controls. Eligibility,
//! catalog requests and tool-specific actions still belong to their callers.
use super::endpoint;
use crate::ui::layout::Flexible;
use crate::{native_transfer_state::NativeTool, state_def::AppState};
use datazen_ui_api::native_transfer::TransferSide;
use rune::{col, row, tok, El};

const WIDE: f32 = 768.0;
const INSET: f32 = 24.0;

fn card_key(tool: NativeTool) -> &'static str {
    match tool {
        NativeTool::Transfer => "native-transfer-endpoints-card",
        NativeTool::SchemaDiff => "native-schema-endpoints-card",
        NativeTool::SyncPreview => "native-sync-endpoints-card",
    }
}

pub(super) fn view(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    let card = card_key(state.native_transfer.tool);
    let wide = rune::memo::layout_with(card, |rect| rect[2] >= WIDE).unwrap_or(false);
    let colors = crate::ui::theme::colors(dark);
    let source = endpoint(state, TransferSide::Source, theme);
    let target = endpoint(state, TransferSide::Target, theme);
    let pair = if wide {
        row()
            .fit_width()
            .gap(INSET)
            .child(source.w(0.0).grow(1.0).shrink().min_w(0.0))
            .child(target.w(0.0).grow(1.0).shrink().min_w(0.0))
    } else {
        col()
            .fit_width()
            .gap(INSET)
            .child(source.min_w(0.0))
            .child(target.min_w(0.0))
    };
    crate::ui::layout::flexible_column(card)
        .padding(INSET)
        .radius(8.0)
        .fill(colors.surface_alt)
        .border(1.0, colors.edge)
        .border_layout()
        .child(pair)
}

#[cfg(test)]
mod tests;
