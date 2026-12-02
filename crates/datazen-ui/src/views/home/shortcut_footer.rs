//! Port of `packages/frontend/src/windows/connection/home/ShortcutFooter.tsx`.
//!
//! The landing page supplies the active native editor bindings. The footer
//! preserves the same candidate actions, order, and display rules as React.

use std::collections::BTreeMap;

use rune::{row, text, El};

use crate::i18n::t;
use crate::ui::kit::kit;

pub const FOOTER_KEY: &str = "connections-shortcut-footer";
pub const REACT_KEY: &str = "home-shortcut-footer";

pub use datazen_ui_api::{format_shortcut_for_display, KeymapAction};

/// React `KeymapPreset`.
#[allow(dead_code)] // keymap mirror; consumer: the settings host (not wired).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeymapPreset {
    #[default]
    Default,
    Dbeaver,
    Navicat,
}

impl KeymapPreset {
    pub fn from_value(value: &str) -> Self {
        match value {
            "dbeaver" => Self::Dbeaver,
            "navicat" => Self::Navicat,
            _ => Self::Default,
        }
    }
}

/// Resolve a settings snapshot through the shared keymap rules.
pub fn get_action_shortcut(
    action: KeymapAction,
    preset: KeymapPreset,
    custom: &BTreeMap<String, String>,
) -> String {
    let preset = match preset {
        KeymapPreset::Default => "default",
        KeymapPreset::Dbeaver => "dbeaver",
        KeymapPreset::Navicat => "navicat",
    };
    datazen_ui_api::get_action_shortcut(action, preset, custom)
}

/// Keymap snapshot from the settings store.
#[allow(dead_code)] // view VM; consumer: the home host (not wired).
#[derive(Clone, Debug, Default)]
pub struct ShortcutFooterVm {
    pub preset: KeymapPreset,
    /// Custom bindings keyed by `KeymapAction::as_str()`.
    pub custom: BTreeMap<String, String>,
}

#[allow(dead_code)] // view entry point; consumer: the landing page host (not wired).
pub fn shortcut_footer(vm: &ShortcutFooterVm, dark: bool, is_mac: bool) -> Option<El> {
    resolved_shortcut_footer(dark, is_mac, |action| {
        Some(get_action_shortcut(action, vm.preset, &vm.custom))
    })
}

/// Mount the registered editor shortcut hints in React's order.
pub(crate) fn resolved_shortcut_footer(
    dark: bool,
    is_mac: bool,
    binding: impl Fn(KeymapAction) -> Option<String>,
) -> Option<El> {
    let k = kit(dark);
    let mut footer = row()
        .key(FOOTER_KEY)
        .w_full()
        .gaps(4.0, 20.0)
        .pb(4.0)
        .justify_center()
        .center_y()
        .flex_wrap();

    let candidates = [
        (
            KeymapAction::NewQuery,
            t("keymap.action.newQuery"),
            "connections-shortcut-key",
        ),
        (
            KeymapAction::SaveQuery,
            t("keymap.action.saveQuery"),
            "connections-shortcut-save",
        ),
        (
            KeymapAction::FormatSql,
            t("keymap.action.formatSql"),
            "connections-shortcut-format",
        ),
    ];
    let mut mounted = 0usize;
    for (action, label, item_key) in candidates {
        let Some(shortcut) = binding(action) else {
            continue;
        };
        if shortcut.is_empty() {
            continue;
        }
        mounted += 1;
        footer = footer.child(
            row()
                .key(item_key)
                .h(20.0)
                .gap(6.0)
                .center_y()
                .child(
                    row()
                        .h(20.0)
                        .px(6.0)
                        .radius(5.0)
                        .fill(k.c.surface_base)
                        .border(1.0, k.c.border_base)
                        .center()
                        .child(
                            text(format_shortcut_for_display(&shortcut, is_mac))
                                .key(format!("{item_key}-kbd"))
                                .font(rune::TextStyle::new(10.0, 400.0).mono())
                                .color(k.c.text_muted),
                        ),
                )
                .child(
                    text(label.to_owned())
                        .key(format!("{item_key}-label"))
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted),
                ),
        );
    }
    (mounted > 0).then(|| {
        footer.child(
            row()
                .key(REACT_KEY)
                .absolute(0.0, 0.0)
                .size(0.0, 0.0)
                .a11y_hidden(),
        )
    })
}
