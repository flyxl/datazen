//! Honest target surface for the browser-hosted Rune tool route.
//!
//! Opening a tool tab is supported independently of migration IO. The current
//! WebAdapter only serves connections and read-only queries, so this page must
//! not render controls that would imply Data Sync, Schema Diff, or Transfer can
//! execute in the browser host.

use datazen_ui_api::native_transfer::MigrationOperation;
use rune::tok::type_;
use rune::{col, text, El};

use crate::i18n::t;

pub(crate) fn view(
    _state: &crate::state_def::AppState,
    theme: rune::tok::Theme,
    operation: MigrationOperation,
) -> El {
    let title = match operation {
        MigrationOperation::DataSync => "common.dataSyncTitle",
        MigrationOperation::SchemaDiff => "common.schemaDiff",
        MigrationOperation::DataTransfer => "common.dataTransfer",
    };
    col()
        .key("rune-web-tool-target")
        .w_full()
        .h_full()
        .min_h(0.0)
        .gap(12.0)
        .padding(16.0)
        .child(
            text(t(title).to_owned())
                .key("rune-web-tool-title")
                .font(type_::TITLE)
                .color(theme.text),
        )
        .child(
            text(t("runeWeb.toolTab.unavailable").to_owned())
                .key("rune-web-tool-availability")
                .font(type_::LABEL)
                .color(theme.text)
                .wrap(),
        )
}

#[cfg(test)]
mod tests {
    use datazen_ui_api::native_transfer::MigrationOperation;
    use rune::{Cx, El, Env, Runtime};

    use super::view;

    #[derive(Clone, Copy)]
    struct Probe {
        operation: MigrationOperation,
    }

    fn render(state: &Probe, _cx: &mut Cx<Probe>) -> El {
        view(
            &crate::state_def::AppState::default(),
            crate::ui::theme::app_theme(false),
            state.operation,
        )
    }

    #[test]
    fn each_route_mounts_its_actual_rune_tool_target_and_discloses_web_limits() {
        let cases = [
            (MigrationOperation::DataSync, "common.dataSyncTitle"),
            (MigrationOperation::SchemaDiff, "common.schemaDiff"),
            (MigrationOperation::DataTransfer, "common.dataTransfer"),
        ];
        for (operation, title_key) in cases {
            let mut runtime = Runtime::new(
                Probe { operation },
                render,
                (900.0, 600.0),
                Env {
                    system_dark: false,
                    scale: 1.0,
                },
            );
            runtime.frame(0.0);
            let elements = runtime.elements();
            assert!(elements.iter().any(|element| {
                element.key.as_deref() == Some("rune-web-tool-target") && !element.exiting
            }));
            assert!(elements.iter().any(|element| {
                element.key.as_deref() == Some("rune-web-tool-title")
                    && element.text.as_deref() == Some(crate::i18n::t(title_key))
            }));
            assert!(elements.iter().any(|element| {
                element.key.as_deref() == Some("rune-web-tool-availability")
                    && element.text.as_deref()
                        == Some(crate::i18n::t("runeWeb.toolTab.unavailable"))
            }));
        }
    }
}
