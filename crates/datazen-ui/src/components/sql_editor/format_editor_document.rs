
use std::borrow::Cow;

mod statement_anchors;
pub(crate) use self::statement_anchors::context_statement_text;
use self::statement_anchors::map_cursor_by_statement;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatEdit {
    pub from: usize,
    pub to: usize,
    pub insert: String,
    pub anchor: usize,
    pub head: usize,
}

pub(crate) fn project_lf(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

pub fn format_editor_output(
    doc: &str,
    from: usize,
    to: usize,
    cursor: usize,
    formatted: String,
    limit: usize,
) -> Option<FormatEdit> {
    if formatted.len() > limit {
        return None;
    }
    if from == to {
        let original = project_lf(doc);
        if formatted == original.as_ref() {
            return None;
        }
        let cursor = doc.floor_char_boundary(cursor.min(doc.len()));
        let cursor = project_lf(&doc[..cursor]).len();
        let anchor = map_cursor_by_statement(&original, &formatted, cursor);
        return Some(FormatEdit {
            from: 0,
            to: doc.len(),
            insert: formatted,
            anchor,
            head: anchor,
        });
    }

    let original = project_lf(doc.get(from..to)?);
    if formatted == original.as_ref() {
        return None;
    }
    let indent = leading_indent_of(doc, from);
    let insert = if indent.is_empty() {
        formatted
    } else {
        reindent_checked(&formatted, indent, limit)?
    };
    if insert == original.as_ref() {
        return None;
    }
    Some(FormatEdit {
        from,
        to,
        anchor: from,
        head: from.checked_add(insert.len())?,
        insert,
    })
}

fn leading_indent_of(doc: &str, from: usize) -> &str {
    let line_start = doc[..from.min(doc.len())]
        .rfind(['\r', '\n'])
        .map_or(0, |i| i + 1);
    let prefix = &doc[line_start..from.min(doc.len())];
    if !prefix.is_empty() && prefix.chars().all(|c| c == ' ' || c == '\t') {
        prefix
    } else {
        ""
    }
}

fn reindent_checked(text: &str, indent: &str, limit: usize) -> Option<String> {
    let nested = text
        .split('\n')
        .skip(1)
        .filter(|line| !line.is_empty())
        .count();
    let bytes = nested.checked_mul(indent.len())?.checked_add(text.len())?;
    if bytes > limit {
        return None;
    }
    let mut output = String::with_capacity(bytes);
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            output.push('\n');
            if !line.is_empty() {
                output.push_str(indent);
            }
        }
        output.push_str(line);
    }
    Some(output)
}
