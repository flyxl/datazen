//! The Variables and Details tabs: two-column key/value tables with exact
//! localized titles and data-driven rows. React renders them as `<table>`
//! bodies; Rune uses keyed rows so tests can observe every row without viewport
//! coordinates.

use crate::ui::layout;
use crate::ui::typography;
use crate::ui::typography::KitText;
use rune::{icon, text, El};
use rune_kit::Kit;

use crate::i18n::t;
use crate::icons::ICON_TABLE;
use crate::ui::kit::kit;

use super::format::{detail_keys, format_value, label_for_key};
use super::ServerStatusVm;

/// React `detailRows`: ordered/labeled key/value pairs from the status record.
pub fn detail_rows(vm: &ServerStatusVm) -> Vec<(String, String)> {
    let status = match &vm.status {
        Some(status) => status,
        None => return Vec::new(),
    };
    detail_keys(status)
        .into_iter()
        .filter_map(|key| {
            let value = status.get(&key)?;
            Some((label_for_key(&key), format_value(&key, value)))
        })
        .collect()
}

fn table(k: &Kit, kind: &str, title: &str, count: Option<usize>) -> El {
    layout::flexible_stack(format!("server-status-{kind}-table"), 2.0).child(
        layout::aligned_row(format!("server-status-{kind}-head"), 6.0)
            .child(icon(&ICON_TABLE, 14.0).color(k.c.text_muted))
            .child(typography::body(k, title))
            .children(count.map(|n| typography::caption(k, n.to_string()))),
    )
}

fn entry(
    k: &Kit,
    kind: &str,
    id: impl std::fmt::Display,
    label: El,
    value: impl Into<String>,
) -> El {
    layout::aligned_row(format!("server-status-{kind}-{id}"), 10.0)
        .child(label.color(k.c.text_muted))
        .child(
            k.base_text(value, k.ty.mono)
                .key(format!("server-status-{kind}-value-{id}"))
                .shrink()
                .wrap(),
        )
}

/// Build the Variables tab: the table when variables exist, else the empty note.
pub fn variables(vm: &ServerStatusVm, dark: bool) -> El {
    let k = kit(dark);
    if vm.variables.is_empty() {
        return layout::full_column("server-status-empty-variables")
            .grow(1.0)
            .center()
            .child(typography::secondary(k, t("serverStatus.emptyVariables")));
    }
    let mut table = table(
        k,
        "variables",
        t("serverStatus.statusVarsTitle"),
        Some(vm.variables.len()),
    );
    for variable in &vm.variables {
        let label = text(&variable.name)
            .key(format!("server-status-variable-name-{}", variable.name))
            .font(k.ty.mono);
        table = table.child(entry(
            k,
            "variable",
            &variable.name,
            label,
            variable.value.as_deref().unwrap_or("—"),
        ));
    }
    table
}

/// Build the Details tab: one row per visible status field.
pub fn details(vm: &ServerStatusVm, dark: bool) -> El {
    let k = kit(dark);
    let mut table = table(k, "details", t("serverStatus.detailTitle"), None);
    for (index, (label, value)) in detail_rows(vm).into_iter().enumerate() {
        table = table.child(entry(
            k,
            "detail",
            index,
            text(label).font(k.ty.text_small),
            value,
        ));
    }
    table
}
