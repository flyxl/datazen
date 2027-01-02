
const LABEL_CHAR_WIDTH: f32 = 6.0;
const LABEL_PADDING: f32 = 12.0;

pub fn label_fits(label: Option<&str>, gap: f32) -> bool {
    let Some(label) = label else {
        return false;
    };
    if label.is_empty() {
        return false;
    }
    label.chars().count() as f32 * LABEL_CHAR_WIDTH + LABEL_PADDING <= gap
}

fn truncate_to_gap(text: &str, gap: f32) -> String {
    let max_chars = ((gap - LABEL_PADDING) / LABEL_CHAR_WIDTH).floor() as i32;
    if max_chars < 1 {
        return String::new();
    }
    let max_chars = max_chars as usize;
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    if max_chars == 1 {
        return "…".to_owned();
    }
    let mut truncated: String = text.chars().take(max_chars - 1).collect();
    truncated.push('…');
    truncated
}

pub fn fit_edge_label(columns: &[String], gap: f32) -> String {
    if columns.is_empty() {
        return String::new();
    }
    let full = columns.join(", ");
    if label_fits(Some(&full), gap) {
        return full;
    }

    let first = columns[0].clone();
    let summarised = if columns.len() > 1 {
        format!("{first} +{}", columns.len() - 1)
    } else {
        first
    };
    if label_fits(Some(&summarised), gap) {
        return summarised;
    }

    truncate_to_gap(&summarised, gap)
}
