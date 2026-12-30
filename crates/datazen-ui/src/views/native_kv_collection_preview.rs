//! Bounded projections of a single Redis detail read. No paging or mutation implied.
use crate::ui::layout::Flexible;
use crate::ui::typography::styled_text;
use datazen_ui_api::native_kv::KvCollectionPreview;
use rune::{col, row, text, tok::type_, El};

pub(super) fn view(preview: &KvCollectionPreview, dark: bool) -> El {
    // The horizontal detail scroll permits intrinsic-width content. Use the
    // outer detail viewport (not the scroll content) so a long cell cannot
    // determine the table width. The detail body has 12pt padding per side.
    let width = rune::memo::layout_with("native-kv-detail", |rect| rect[2].floor())
        .filter(|width| *width > 0.0)
        .map_or(240.0, |width| (width - 24.0).max(1.0));
    let kit = crate::ui::kit::kit(dark);
    let (kind, headers, rows): (&str, &[&str], Vec<Vec<String>>) = match preview {
        KvCollectionPreview::List(items) => (
            "List",
            &["Index", "Value"],
            items
                .iter()
                .map(|(i, v)| vec![i.to_string(), v.clone()])
                .collect(),
        ),
        KvCollectionPreview::Set(items) => (
            "Set",
            &["Member"],
            items.iter().map(|v| vec![v.clone()]).collect(),
        ),
        KvCollectionPreview::ZSet(items) => (
            "Sorted set",
            &["Score", "Member"],
            items
                .iter()
                .map(|(member, score)| vec![score.clone(), member.clone()])
                .collect(),
        ),
        KvCollectionPreview::Hash { rows, .. } => (
            "Hash",
            &["Field", "Value"],
            rows.iter()
                .map(|(field, value)| vec![field.clone(), value.clone()])
                .collect(),
        ),
        KvCollectionPreview::Stream(items) => (
            "Stream",
            &["Entry ID", "Fields"],
            items
                .iter()
                .map(|entry| {
                    vec![
                        entry.id.clone(),
                        entry
                            .fields
                            .iter()
                            .map(|(k, v)| format!("{k}={v}"))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    ]
                })
                .collect(),
        ),
    };
    let cell = |value: &str, heading: bool, leading_width: Option<f32>| {
        let cell = text(value.to_owned())
            .role(if heading { "columnheader" } else { "cell" })
            .font(if heading { type_::LABEL } else { type_::BODY })
            .color(if heading {
                kit.c.text_muted
            } else {
                kit.c.text_base
            })
            .wrap_anywhere()
            .shrink();
        if let Some(width) = leading_width {
            cell.w(width)
        } else {
            cell.grow(1.0)
        }
    };
    let leading_width = match preview {
        KvCollectionPreview::List(_) | KvCollectionPreview::ZSet(_) => Some(52.0),
        KvCollectionPreview::Stream(_) | KvCollectionPreview::Hash { .. } => Some(116.0),
        _ => None,
    }
    .map(|preferred: f32| preferred.min(((width - 26.0) * 0.4).max(0.0)));
    let mut head = row()
        .role("row")
        .fit_width()
        .gap(8.0)
        .px(8.0)
        .py(4.0)
        .fill(kit.c.layer_01);
    for (i, name) in headers.iter().enumerate() {
        head = head.child(cell(name, true, if i == 0 { leading_width } else { None }));
    }
    let label = format!("{kind} preview");
    let count = rows.len();
    let mut table = col()
        .key("native-kv-collection-table")
        .role("table")
        .label(label.clone())
        .fit_width()
        .border(1.0, kit.c.border_base)
        .child(head);
    for (i, values) in rows.into_iter().enumerate() {
        let mut line = row()
            .key(format!("native-kv-collection-row-{i}"))
            .role("row")
            .fit_width()
            .gap(8.0)
            .px(8.0)
            .py(4.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], kit.c.border_base);
        for (j, value) in values.iter().enumerate() {
            line = line.child(cell(
                value,
                false,
                if j == 0 { leading_width } else { None },
            ));
        }
        table = table.child(line);
    }
    let status = if count == 0 {
        "No rows in this preview".to_owned()
    } else {
        format!("{count} {} shown", if count == 1 { "row" } else { "rows" })
    };
    let mut body = col()
        .key("native-kv-collection-preview")
        .w(width)
        .max_w(width)
        .min_w(0.0)
        .gap(4.0)
        .child(styled_text(label, type_::LABEL, kit.c.text_base))
        .child(table)
        .child(
            text(status)
                .key("native-kv-collection-count")
                .color(kit.c.text_muted),
        );
    if matches!(preview, KvCollectionPreview::Hash { partial: true, .. }) {
        body = body.child(
            text("Partial hash results.")
                .key("native-kv-hash-partial")
                .role("status")
                .color(kit.c.text_muted)
                .wrap(),
        );
    }
    body
}
