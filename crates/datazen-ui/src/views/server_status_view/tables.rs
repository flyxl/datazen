//! The Variables and Details tabs: two-column key/value tables with exact
//! localized titles and data-driven rows. React renders them as `<table>`
//! bodies; Rune uses keyed rows so tests can observe every row without viewport
//! coordinates.

use rune::{col, icon, row, text, El};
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
    col()
        .key(format!("server-status-{kind}-table"))
        .w_full()
        .min_w(0.0)
        .gap(2.0)
        .child(
            row()
                .key(format!("server-status-{kind}-head"))
                .w_full()
                .gap(6.0)
                .center_y()
                .child(icon(&ICON_TABLE, 14.0).color(k.c.text_muted))
                .child(text(title).font(k.ty.text_small).color(k.c.text_base))
                .children(count.map(|n| {
                    text(n.to_string())
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted)
                })),
        )
}

fn entry(
    k: &Kit,
    kind: &str,
    id: impl std::fmt::Display,
    label: El,
    value: impl Into<String>,
) -> El {
    row()
        .key(format!("server-status-{kind}-{id}"))
        .w_full()
        .gap(10.0)
        .center_y()
        .child(label.color(k.c.text_muted))
        .child(
            text(value)
                .key(format!("server-status-{kind}-value-{id}"))
                .shrink()
                .wrap()
                .font(k.ty.mono)
                .color(k.c.text_base),
        )
}

/// Build the Variables tab: the table when variables exist, else the empty note.
pub fn variables(vm: &ServerStatusVm, dark: bool) -> El {
    let k = kit(dark);
    if vm.variables.is_empty() {
        return col()
            .key("server-status-empty-variables")
            .w_full()
            .grow(1.0)
            .center()
            .child(
                text(t("serverStatus.emptyVariables"))
                    .font(k.ty.text_small)
                    .color(k.c.text_muted),
            );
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
