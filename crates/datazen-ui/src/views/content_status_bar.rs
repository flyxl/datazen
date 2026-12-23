//! The 40pt content status bar — 1:1 port of React `ContentStatusBar.tsx`.
//!
//! [`StatusBarVm`] carries the React props (including the three-way row-count
//! strategy) so the text matrix can be driven without a live session. The
//! existing `views::chrome::content_status_bar` function builds the VM from
//! `AppState` and keeps every `content-status-bar` / `status-*` key.
//!
//! An optional read-only KV projection fills the existing React slot anchor.
//! Owners validate live workbench leases before providing facts. Without a
//! projection the SQL and empty-slot rendering retain their existing paths.

use rune::tok::type_;
use rune::{row, text, El};

use crate::i18n::t;
use crate::ui::kit::kit;

/// React `CountStrategy` — the footer never turns "unknown" into a zero.
#[allow(dead_code)] // VM surface; built by chrome::content_status_bar and the tests
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CountStrategy {
    #[default]
    Exact,
    Estimated,
    Unsupported,
}

/// React `formatRowCount`: grouping below a million, then one decimal with an
/// `M`/`B` suffix. The tilde belongs to the i18n text, never to this number.
#[allow(dead_code)] // pure helper; consumed by row_count_text and the tests
pub fn format_row_count(value: u64) -> String {
    if value < 1_000_000 {
        let digits = value.to_string();
        let mut out = String::with_capacity(digits.len() + digits.len() / 3);
        for (index, byte) in digits.bytes().enumerate() {
            if index > 0 && (digits.len() - index) % 3 == 0 {
                out.push(',');
            }
            out.push(byte as char);
        }
        out
    } else if value < 1_000_000_000 {
        format!("{:.1}M", value as f64 / 1_000_000.0)
    } else {
        format!("{:.1}B", value as f64 / 1_000_000_000.0)
    }
}

/// React `ContentStatusBarProps` as a cloneable value.
#[allow(dead_code)] // VM surface; built by chrome::content_status_bar and the tests
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusBarVm {
    pub connected: bool,
    /// `getDbLabel(databaseType)`, when a driver type is known.
    pub database_label: Option<String>,
    pub connection_name: Option<String>,
    pub current_database: Option<String>,
    pub table_name: Option<String>,
    pub column_count: u64,
    pub total_rows: u64,
    pub total_rows_kind: CountStrategy,
    /// A driver contributed a KV status-bar slot.
    pub has_kv_slot: bool,
    /// `formatModKey(platform)` — `⌘` on macOS, `Ctrl` elsewhere.
    pub mod_key: String,
    /// `keySep` in React: `''` on macOS, `'+'` elsewhere.
    pub key_sep: String,
    /// Resolved connected text. The T0-03 sweep pins `t("conn.connected")` in
    /// `views/chrome.rs`, so the host supplies it (React uses `connWin.connected`;
    /// both resolve to the same zh-CN text).
    pub connected_label: String,
    /// Legacy English shortcut copy pinned by `tests/chrome_metrics.rs`. The
    /// controlled builder uses localized React text when this is `None`.
    pub shortcuts_override: Option<String>,
}

/// Proven facts for a live KV panel. The host owns session/tab validation
/// and any localized label; this view does not infer totals, TTL or key data.
#[allow(dead_code)] // Admitted at the shared chrome seam in the wiring task.
pub(super) struct KvStatusProjection<'a> {
    pub database_label: &'a str,
    pub loaded: Option<usize>,
    pub loaded_label: &'a str,
    pub cursor: Option<u64>,
    pub cursor_label: &'a str,
    pub selection: Option<KvStatusSelection<'a>>,
}

/// The type, if provided, must describe the same selected key.
pub(super) struct KvStatusSelection<'a> {
    pub key: &'a str,
    pub key_type: Option<&'a str>,
}

fn visible_key(key: &str) -> String {
    if key.is_empty() {
        return "\"\"".to_owned();
    }
    let mut out = String::new();
    for ch in key.chars() {
        if ch.is_control() {
            out.extend(ch.escape_default());
        } else {
            out.push(ch);
        }
    }
    out
}

impl KvStatusProjection<'_> {
    fn loaded_text(&self) -> Option<String> {
        self.loaded
            .map(|loaded| format!("{} {}", format_row_count(loaded as u64), self.loaded_label))
    }

    fn cursor_text(&self) -> Option<String> {
        self.cursor
            .map(|cursor| format!("{} {cursor}", self.cursor_label))
    }

    fn key_type(&self) -> Option<&str> {
        self.selection
            .as_ref()?
            .key_type
            .filter(|kind| !kind.is_empty())
    }

    fn selected_text(&self) -> Option<String> {
        self.selection
            .as_ref()
            .map(|selection| visible_key(selection.key))
    }
}

impl StatusBarVm {
    /// React's footer row-count sentence, kept in its own words.
    #[allow(dead_code)] // pure helper; consumed by build and the tests
    pub fn row_count_text(&self) -> Option<String> {
        match self.total_rows_kind {
            CountStrategy::Unsupported => Some(t("pagination.rowsUnknown").to_owned()),
            CountStrategy::Estimated => Some(format!(
                "{} {}",
                t("pagination.rowCountEstimated")
                    .replace("{count}", &format_row_count(self.total_rows)),
                t("connWin.rowCount")
            )),
            CountStrategy::Exact if self.total_rows > 0 => Some(format!(
                "{} {}",
                format_row_count(self.total_rows),
                t("connWin.rowCount")
            )),
            CountStrategy::Exact => None,
        }
    }

    /// React's `.filter(Boolean).join(' · ')` centre cluster.
    #[allow(dead_code)] // pure helper; consumed by build and the tests
    pub fn context_text(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        for part in [
            self.database_label.clone(),
            self.connection_name.clone(),
            self.current_database.clone(),
            self.table_name.clone(),
        ] {
            if let Some(part) = part {
                if !part.is_empty() {
                    parts.push(part);
                }
            }
        }
        if self.column_count > 0 {
            parts.push(format!("{} {}", self.column_count, t("connWin.fields")));
        }
        if let Some(rows) = self.row_count_text() {
            parts.push(rows);
        }
        parts.join(" · ")
    }

    /// React's shortcut cluster: `mod{sep}N … · mod{sep}W … · Space …`.
    #[allow(dead_code)] // pure helper; consumed by build and the tests
    pub fn shortcuts_text(&self) -> String {
        self.shortcuts_text_for_capabilities(Some("Mod-n"), true, true)
    }

    /// Production chrome supplies the binding that the active Query dispatch
    /// resolved. A missing SQL shortcut context never advertises New Query.
    pub(super) fn shortcuts_text_for_capabilities(
        &self,
        binding: Option<&str>,
        close: bool,
        details: bool,
    ) -> String {
        let prefix = format!("{}{}", self.mod_key, self.key_sep);
        let mut hints = Vec::with_capacity(3);
        if let Some(binding) = binding {
            let chord = if binding == "Mod-n" {
                format!("{prefix}N")
            } else {
                datazen_ui_api::format_shortcut_for_display(binding, self.mod_key == "⌘")
            };
            hints.push(format!("{chord} {}", t("common.newQuery")));
        }
        if close {
            hints.push(format!("{prefix}W {}", t("common.close")));
        }
        if details {
            hints.push(format!("Space {}", t("detail.title")));
        }
        hints.join(" · ")
    }
}

/// Build the footer as a `role="status"` 40pt row.
///
/// React `ContentStatusBar.tsx:69`: `border-t border-edge bg-surface-alt px-4
/// text-xs text-fg-secondary`, with the centre and shortcut clusters in
/// `text-fg-muted` and the state dot in `bg-success`. The default here keeps
/// the existing native paint for callers outside the matched live table.
#[allow(dead_code)] // reusable component; mounted by chrome::content_status_bar
pub fn build(vm: &StatusBarVm, dark: bool) -> El {
    build_with_live_table_paint(vm, dark, false)
}

pub(super) fn build_with_live_table_paint(
    vm: &StatusBarVm,
    dark: bool,
    live_table_data: bool,
) -> El {
    build_with_kv_projection(vm, dark, live_table_data, None)
}

/// Optional driver-neutral content; keep the stock SQL-shaped wrapper above.
pub(super) fn build_with_kv_projection(
    vm: &StatusBarVm,
    dark: bool,
    live_table_data: bool,
    kv: Option<&KvStatusProjection<'_>>,
) -> El {
    build_with_shortcut_lane(vm, dark, live_table_data, kv, None)
}

/// Reserve the full localized shortcut width as geometry, not hidden text.
pub(super) fn build_with_shortcut_lane(
    vm: &StatusBarVm,
    dark: bool,
    live_table_data: bool,
    kv: Option<&KvStatusProjection<'_>>,
    canonical: Option<&str>,
) -> El {
    let k = kit(dark);
    let kv = kv.filter(|_| vm.connected);
    let has_kv_slot = vm.has_kv_slot || kv.is_some();
    let live_connected = live_table_data && vm.connected && !has_kv_slot;
    let surface = if live_connected {
        k.c.layer_02
    } else {
        k.c.layer_01
    };
    // The connection indicator is a solid success mark, not the tinted
    // background used behind status messages by the kit.
    let dot = if live_connected {
        k.c.success.icon
    } else if vm.connected {
        k.c.success.bg
    } else {
        k.c.text_faint
    };
    let bar_width = rune::memo::layout_size("content-status-bar").map(|[width, _]| width);
    let shortcuts_width = kv_shortcuts_width(bar_width.filter(|_| kv.is_some()));
    let compact_sql = kv.is_none() && bar_width.is_some_and(|width| width < 480.0);
    let mut bar = row()
        .key("content-status-bar")
        .role("status")
        .w_full()
        .h(40.0)
        .min_h(40.0)
        .px(16.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
        .fill(surface)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .key("status-connection-dot")
                        .w(8.0)
                        .h(8.0)
                        .radius(4.0)
                        .fill(dot),
                )
                .child(
                    text(if vm.connected {
                        vm.connected_label.as_str()
                    } else {
                        // No locale key exists for the disconnected state; keep
                        // the neutral Chinese word the pre-port footer used.
                        "未连接"
                    })
                    .key("status-connection-label")
                    .font(type_::LABEL)
                    .color(k.c.text_muted),
                ),
        );

    if has_kv_slot {
        let slot = row()
            .key("conn-status-kv-bar")
            .label("kv-status-bar")
            .grow(1.0)
            .min_w(0.0)
            .px(16.0);
        bar = bar.child(if let Some(kv) = kv {
            slot.center_y()
                .gap(8.0)
                .child(kv_projection(kv, dark, shortcuts_width.is_some()))
        } else {
            slot
        });
    } else {
        bar = bar.child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .px(if compact_sql { 8.0 } else { 16.0 })
                .justify_center()
                .child(
                    text(vm.context_text())
                        .key("status-context")
                        .font(type_::LABEL)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
        );
    }

    if let Some(canonical) = canonical {
        let width = rune::text::measure(canonical, &[], type_::LABEL, None).0;
        let width = if kv.is_some() {
            let Some(cap) = shortcuts_width else {
                return bar;
            };
            width.min(cap)
        } else if compact_sql {
            let visible_width = vm.shortcuts_override.as_deref().map_or(0.0, |hints| {
                rune::text::measure(hints, &[], type_::LABEL, None).0
            });
            width.min(visible_width)
        } else {
            width
        };
        let lane = row()
            .key("status-shortcut-lane")
            .w(width)
            .min_w(0.0)
            .shrink()
            .center_y()
            .justify_end();
        return bar.child(
            match vm
                .shortcuts_override
                .as_deref()
                .filter(|text| !text.is_empty())
            {
                Some(hints) => lane.child(
                    text(hints.to_owned())
                        .key("status-shortcuts")
                        .font(type_::LABEL)
                        .color(k.c.text_muted)
                        .min_w(0.0)
                        .truncate(),
                ),
                None => lane,
            },
        );
    }

    let shortcuts = text(
        vm.shortcuts_override
            .clone()
            .unwrap_or_else(|| vm.shortcuts_text()),
    )
    .key("status-shortcuts")
    .font(type_::LABEL)
    .color(k.c.text_muted);
    let cluster = row().gap(8.0).center_y().shrink();
    if kv.is_none() {
        return bar.child(cluster.child(shortcuts));
    }
    if let Some(width) = shortcuts_width {
        bar = bar.child(
            cluster
                .min_w(0.0)
                .max_w(width)
                .child(shortcuts.min_w(0.0).truncate()),
        );
    }
    bar
}

// On the first paint there is no measured lane. Prioritize the DB and any
// proven loaded count until layout yields width, then restore real shortcuts
// even at the 639pt content width used by the 960px main window.
fn kv_shortcuts_width(width: Option<f32>) -> Option<f32> {
    width
        .filter(|width| *width >= 480.0)
        .map(|width| width * 0.40)
}

fn kv_projection(kv: &KvStatusProjection<'_>, dark: bool, show_optional_metadata: bool) -> El {
    let k = kit(dark);
    let ink = k.c.text_muted;
    let fact = |key, value: String| text(value).key(key).font(type_::LABEL).color(ink);
    let dot = || text("·").font(type_::LABEL).color(ink).a11y_hidden();
    let optional = |key, value: String, limit| {
        fact(key, value.clone())
            .min_w(0.0)
            .max_w(limit)
            .shrink()
            .truncate()
            .help(value)
    };
    let tail = row()
        .grow(1.0)
        .min_w(0.0)
        .center_y()
        .gap(8.0)
        .children(
            kv.cursor_text()
                .filter(|_| show_optional_metadata)
                .map(|label| optional("status-kv-cursor", label, 144.0)),
        )
        .children(
            kv.key_type()
                .filter(|_| show_optional_metadata)
                .map(|kind| optional("status-kv-key-type", kind.into(), 88.0)),
        )
        .children(
            kv.selected_text()
                .map(|key| optional("status-kv-selected-key", key, 280.0)),
        );
    let loaded = kv.loaded_text();
    row()
        .key("status-kv-facts")
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .child(
            fact("status-kv-database", kv.database_label.into())
                .min_w(0.0)
                .max_w(96.0)
                .truncate(),
        )
        .children(loaded.as_ref().map(|_| dot()))
        .children(loaded.map(|label| fact("status-kv-loaded", label)))
        .child(tail)
}

#[cfg(test)]
mod kv_tests {
    use super::*;

    #[test]
    fn shortcuts_require_a_measured_non_cramped_kv_lane() {
        assert_eq!(kv_shortcuts_width(None), None);
        assert_eq!(kv_shortcuts_width(Some(351.0)), None);
        assert!(kv_shortcuts_width(Some(639.0)).is_some_and(|width| width >= 255.0));
        assert!(kv_shortcuts_width(Some(1119.0)).is_some());
    }

    #[test]
    fn optional_facts_stay_absent_until_supplied() {
        let facts = KvStatusProjection {
            database_label: "DB 2",
            loaded: None,
            loaded_label: "keys loaded",
            cursor: None,
            cursor_label: "Cursor",
            selection: None,
        };
        assert_eq!(facts.loaded_text(), None);
        assert_eq!(facts.cursor_text(), None);
        assert_eq!(facts.key_type(), None);
        assert_eq!(facts.selected_text(), None);
        let supplied = KvStatusProjection {
            loaded: Some(0),
            cursor: Some(0),
            selection: Some(KvStatusSelection {
                key: "x\ny",
                key_type: Some("hash"),
            }),
            ..facts
        };
        assert_eq!(supplied.loaded_text().as_deref(), Some("0 keys loaded"));
        assert_eq!(supplied.cursor_text().as_deref(), Some("Cursor 0"));
        assert_eq!(supplied.key_type(), Some("hash"));
        assert_eq!(supplied.selected_text().as_deref(), Some("x\\ny"));
        assert_eq!(visible_key(""), "\"\"");
    }
}
