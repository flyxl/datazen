
pub const LINT_SOURCE: &str = "workflow-yaml";

pub const UNCLOSED_PARAM_MESSAGE: &str = "Unclosed parameter reference — missing \"}\"";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YamlLintDiagnostic {
    pub from: usize,
    pub to: usize,
}

pub fn param_ref_diagnostics(doc: &str) -> Vec<YamlLintDiagnostic> {
    let bytes = doc.as_bytes();
    let len = bytes.len();
    let mut openers: Vec<usize> = Vec::new();
    let mut i = 0usize;
    while i < len {
        if bytes[i] == b'$' && bytes.get(i + 1) == Some(&b'{') {
            if !line_comment_ahead(doc, i) {
                openers.push(i);
            }
            i += 2;
        } else if bytes[i] == b'}' {
            if !line_comment_ahead(doc, i) {
                openers.pop();
            }
            i += 1;
        } else {
            i += 1;
        }
    }
    openers
        .into_iter()
        .map(|open| {
            let from = open.min(len);
            let to = (from + 1).max((open + 2).min(len));
            YamlLintDiagnostic { from, to }
        })
        .collect()
}

fn line_comment_ahead(doc: &str, pos: usize) -> bool {
    let line_start = doc[..pos].rfind('\n').map(|at| at + 1).unwrap_or(0);
    doc.as_bytes()[line_start..pos].contains(&b'#')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diag(text: &str) -> Vec<YamlLintDiagnostic> {
        param_ref_diagnostics(text)
    }

    fn text_slice(from: usize, to: usize, doc: &str) -> &str {
        &doc[from..to]
    }

    #[test]
    fn flags_an_unclosed_parameter_reference() {
        let doc = "sql: SELECT ${id} FROM t WHERE x=${name";
        let d = diag(doc);
        assert_eq!(d.len(), 1, "exactly the unclosed opener");
        assert_eq!(
            text_slice(d[0].from, d[0].to, doc),
            "${",
            "the diagnostic selects the opener pair"
        );
    }

    #[test]
    fn accepts_balanced_references() {
        assert_eq!(
            diag("sql: SELECT ${id} FROM t WHERE x=${name} AND y=${other}").len(),
            0
        );
    }

    #[test]
    fn reports_each_unclosed_opener() {
        assert_eq!(diag("${a} ${b ${c}").len(), 1);
        assert_eq!(diag("${a ${b").len(), 2);
    }

    #[test]
    fn ignores_a_stray_closing_brace() {
        assert_eq!(diag("sql: SELECT '}$not_a_param'").len(), 0);
    }

    #[test]
    fn ignores_parameter_tokens_in_comment_lines() {
        assert_eq!(diag("# ${hint\nsql: SELECT 1").len(), 0);
    }

    #[test]
    fn the_opener_range_clamps_at_the_document_tail() {
        let doc = "$";
        let d = diag("${");
        assert_eq!(d.len(), 1);
        assert_eq!(text_slice(d[0].from, d[0].to, "${"), "${");
        assert_eq!(diag(doc).len(), 0, "a lone '$' opens nothing");
    }
}
