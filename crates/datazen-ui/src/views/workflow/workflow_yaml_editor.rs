
use crate::ui::prelude::*;

use crate::sql_editor::{editor_font, line_row, split_lines, SqlEditor};
use crate::AppState;

use super::yaml_lint::{param_ref_diagnostics, YamlLintDiagnostic};
use super::yaml_mode::highlight_yaml;

const YAML_LINE_NUMBER_WIDTH: f32 = 34.0;

const YAML_LINT_WIDTH: f32 = 14.0;

pub(crate) fn workflow_yaml_editor(editor: &SqlEditor, dark: bool) -> El {
    let k = kit(dark);
    let doc = editor.doc();
    let diags = param_ref_diagnostics(doc);
    let spans = highlight_yaml(doc, k.c.text_base, dark);
    let carets: Vec<(usize, bool)> = editor
        .selection
        .ranges()
        .iter()
        .enumerate()
        .map(|(i, sel)| (sel.head, i == editor.selection().main_index()))
        .collect();

    let mut document = col().key("yaml-editor-field").flex_height();
    for (n, (start, line)) in split_lines(doc).into_iter().enumerate() {
        document = document.child(
            row()
                .key(format!("yaml-line-{n}"))
                .h(18.0)
                .child(lint_gutter_cell(n, start, line.len(), &diags, dark))
                .child(line_number_cell(n, dark))
                .child(line_row(n, start, line, &spans, &carets, editor, dark)),
        );
    }

    layout::pane("workflow-yaml-editor").outlined(k, 8.0).child(
        layout::pane("yaml-editor-scroll")
            .scroll_xy()
            .on_press(|state: &mut AppState| {
                if let Some(yaml) = state.focused_workflow_yaml_mut() {
                    yaml.focus();
                }
            })
            .child(document),
    )
}

fn lint_gutter_cell(
    index: usize,
    start: usize,
    line_len: usize,
    diags: &[YamlLintDiagnostic],
    dark: bool,
) -> El {
    let k = kit(dark);
    let line_end = start + line_len;
    let flagged = diags.iter().any(|d| d.from >= start && d.from < line_end);
    let marker = if flagged {
        k.error_text("!".to_owned(), editor_font())
            .key(format!("yaml-lint-flag-{index}"))
    } else {
        text(" ".to_owned()).font(editor_font()).w(0.0).h(0.0)
    };
    row()
        .key(format!("yaml-lint-{index}"))
        .w(YAML_LINT_WIDTH)
        .h(18.0)
        .center_y()
        .child(marker)
}

fn line_number_cell(index: usize, dark: bool) -> El {
    let k = kit(dark);
    row()
        .key(format!("yaml-line-no-{index}"))
        .w(YAML_LINE_NUMBER_WIDTH)
        .h(18.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
        .center_y()
        .child(
            k.muted_text(format!("{}", index + 1), editor_font())
                .key(format!("yaml-line-no-text-{index}")),
        )
}
