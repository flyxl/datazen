//! Bounded projections of a single Redis detail read. No paging or mutation implied.
use datazen_ui_api::native_kv::KvCollectionPreview;
use rune::{col, row, text, tok::type_, El};

pub(super) fn view(preview: &KvCollectionPreview, dark: bool) -> El {
    let kit = crate::ui::kit::kit(dark);
    let (kind, headers, rows): (&str, &[&str], Vec<Vec<String>>) = match preview {
        KvCollectionPreview::List(items) => ("List", &["Index", "Value"], items.iter()
            .map(|(i, v)| vec![i.to_string(), v.clone()]).collect()),
        KvCollectionPreview::Set(items) => ("Set", &["Member"], items.iter()
            .map(|v| vec![v.clone()]).collect()),
        KvCollectionPreview::ZSet(items) => ("Sorted set", &["Score", "Member"], items.iter()
            .map(|(member, score)| vec![score.clone(), member.clone()]).collect()),
        KvCollectionPreview::Stream(items) => ("Stream", &["Entry ID", "Fields"], items.iter()
            .map(|entry| vec![entry.id.clone(), entry.fields.iter().map(|(k,v)| format!("{k}={v}"))
                .collect::<Vec<_>>().join("\n")]).collect()),
    };
    let cell = |value: &str, heading: bool, compact: bool| {
        let cell = text(value.to_owned()).role(if heading { "columnheader" } else { "cell" })
            .font(if heading { type_::LABEL } else { type_::BODY })
            .color(if heading { kit.c.text_muted } else { kit.c.text_base }).wrap();
        if compact { cell.w(52.0) } else { cell.min_w(0.0).grow(1.0) }
    };
    let compact = matches!(preview, KvCollectionPreview::List(_) | KvCollectionPreview::ZSet(_));
    let mut head = row().role("row").w_full().min_w(0.0).gap(8.0).px(8.0).py(4.0)
        .fill(kit.c.layer_01);
    for (i, name) in headers.iter().enumerate() {
        head = head.child(cell(name, true, compact && i == 0));
    }
    let label = format!("{kind} preview");
    let count = rows.len();
    let mut table = col().key("native-kv-collection-table").role("table").label(label.clone())
        .w_full().min_w(0.0).border(1.0, kit.c.border_base).child(head);
    for (i, values) in rows.into_iter().enumerate() {
        let mut line = row().key(format!("native-kv-collection-row-{i}")).role("row")
            .w_full().min_w(0.0).gap(8.0).px(8.0).py(4.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], kit.c.border_base);
        for (j, value) in values.iter().enumerate() {
            line = line.child(cell(value, false, compact && j == 0));
        }
        table = table.child(line);
    }
    let status = if count == 0 { "No rows in this preview".to_owned() }
        else { format!("{count} {} shown", if count == 1 { "row" } else { "rows" }) };
    col().key("native-kv-collection-preview").w_full().min_w(0.0).gap(4.0)
        .child(text(label).font(type_::LABEL).color(kit.c.text_base))
        .child(table)
        .child(text(status).key("native-kv-collection-count").color(kit.c.text_muted))
}
