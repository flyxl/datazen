//! Prefix folders over the keys loaded by the cursor-based Redis scan.
use std::collections::BTreeMap;

use rune::{
    col, row, text,
    tok::{type_, Theme},
    El,
};

use super::{control, AppState, KvWorkbench};

#[derive(Default)]
struct Folder {
    children: BTreeMap<String, Folder>,
    keys: Vec<usize>,
}

impl Folder {
    fn insert(&mut self, full: &str, index: usize) {
        let components: Vec<_> = full.split(':').collect();
        let mut folder = self;
        // Cap the actual nesting depth for keys that contain many separators.
        for part in components
            .iter()
            .take(components.len().saturating_sub(1))
            .take(8)
        {
            folder = folder.children.entry((*part).into()).or_default();
        }
        folder.keys.push(index);
    }
}

fn ttl_badge(ttl: i64) -> Option<String> {
    match ttl {
        -1 => Some("No expiry".into()),
        n if n >= 0 => Some(format!("{n}s")),
        _ => None,
    }
}

fn key_button(state: &KvWorkbench, index: usize, depth: usize, theme: Theme) -> El {
    let item = &state.keys[index];
    let key = item.key.clone();
    let selected = state.selected.as_deref() == Some(item.key.as_str());
    let badge = |id: String, value: String| {
        row()
            .key(id)
            .h(18.0)
            .px(4.0)
            .center_y()
            .radius(4.0)
            .fill(theme.control_off)
            .child(text(value).font(type_::LABEL).color(theme.text))
    };
    let key_type = (!item.key_type.is_empty())
        .then(|| badge(format!("native-kv-key-type-{index}"), item.key_type.clone()));
    let ttl = ttl_badge(item.ttl).map(|value| badge(format!("native-kv-key-ttl-{index}"), value));
    row()
        .key(format!("native-kv-key-{index}"))
        .role("button")
        .label(item.key.clone())
        .help(item.key.clone())
        .focusable(true)
        .w_full()
        .min_w(0.0)
        .h(26.0)
        .px(6.0)
        .center_y()
        .gap(4.0)
        .radius(4.0)
        .focus_selected(selected)
        .hover(if selected { theme.card } else { theme.press })
        .fill(if selected {
            theme.card
        } else {
            theme.control_off
        })
        .child(row().w((depth * 8) as f32).h(1.0))
        .children(key_type)
        .child(
            text(item.key.clone())
                .font(type_::LABEL)
                .color(theme.text)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .children(ttl)
        .on_press(move |s: &mut AppState| s.kv_select(key.clone()))
}

fn append(
    mut out: El,
    folder: &Folder,
    prefix: &str,
    depth: usize,
    state: &KvWorkbench,
    theme: Theme,
) -> El {
    for (part, child) in &folder.children {
        let path = format!("{prefix}{part}:");
        let collapsed = state.collapsed_folders.contains(&path);
        let route = path.clone();
        let name = if part.is_empty() {
            "(empty prefix)"
        } else {
            part
        };
        out = out.child(
            control(
                &format!("native-kv-folder-{path}"),
                &format!("{} {name}", if collapsed { "▸" } else { "▾" }),
                theme,
            )
            .w_full()
            .h(26.0)
            .px((6 + depth * 8) as f32)
            .expanded(!collapsed)
            .on_press(move |s: &mut AppState| {
                if let Some(vm) = &mut s.native_kv {
                    if !vm.collapsed_folders.remove(&route) {
                        vm.collapsed_folders.insert(route.clone());
                    }
                }
            }),
        );
        if !collapsed {
            out = append(out, child, &path, depth + 1, state, theme);
        }
    }
    for index in &folder.keys {
        out = out.child(key_button(state, *index, depth, theme));
    }
    out
}

pub(super) fn key_list(state: &KvWorkbench, theme: Theme) -> El {
    let out = col().key("native-kv-keys").w_full().min_w(0.0).gap(2.0);
    if state.tree_mode {
        let mut folders = Folder::default();
        for (i, item) in state.keys.iter().enumerate() {
            folders.insert(&item.key, i);
        }
        append(out, &folders, "", 0, state, theme)
    } else {
        (0..state.keys.len()).fold(out, |out, i| out.child(key_button(state, i, 0, theme)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redis_key_badge_reports_only_declared_ttl() {
        assert_eq!(ttl_badge(-1).as_deref(), Some("No expiry"));
        assert_eq!(ttl_badge(0).as_deref(), Some("0s"));
        assert_eq!(ttl_badge(42).as_deref(), Some("42s"));
        assert_eq!(ttl_badge(-2), None);
        assert_eq!(ttl_badge(-3), None);
    }
}
