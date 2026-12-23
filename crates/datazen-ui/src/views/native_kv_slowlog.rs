//! Read-only, server-wide Redis slow log. The controller owns request identity.
use super::{control, AppState};
use datazen_ui_api::native_kv::KvSlowLogEntry;
use rune::{
    col, row, text,
    tok::{type_, Theme},
    El,
};

#[derive(Default)]
pub(super) enum Panel {
    #[default]
    Idle,
    Loading,
    Rows(Vec<KvSlowLogEntry>),
    Unauthorized,
    Failed,
}

impl Panel {
    pub(super) fn begin(&mut self) {
        *self = Self::Loading;
    }
    pub(super) fn succeed(&mut self, mut entries: Vec<KvSlowLogEntry>) {
        entries.sort_by_key(|e| std::cmp::Reverse(e.id));
        entries.truncate(100);
        *self = Self::Rows(entries);
    }
    pub(super) fn fail(&mut self, message: &str) {
        let lower = message.to_ascii_lowercase();
        *self = if [
            "noperm",
            "noauth",
            "permission",
            "not authorized",
            "unauthorized",
            "unknown command",
            "disabled",
            "forbidden",
            "is not allowed",
        ]
        .iter()
        .any(|s| lower.contains(*s))
        {
            Self::Unauthorized
        } else {
            Self::Failed
        };
    }
}

fn duration(us: u64) -> String {
    match us {
        0..=999 => format!("{us} µs"),
        1000..=999_999 => format!("{:.2} ms", us as f64 / 1_000.0),
        _ => format!("{:.2} s", us as f64 / 1_000_000.0),
    }
}

fn timestamp(seconds: i64) -> String {
    (seconds > 0)
        .then(|| chrono::DateTime::from_timestamp(seconds, 0))
        .flatten()
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|| "—".into())
}

fn summary(command: &str) -> String {
    let command = command.trim();
    if command.is_empty() {
        return "—".into();
    }
    if command.chars().count() <= 96 {
        return command.into();
    }
    let mut s: String = command.chars().take(95).collect();
    s.push('…');
    s
}

// At compact widths the Command column must remain visible alongside ID,
// Time and Duration. Client remains a real, horizontally reachable column.
fn column_widths(viewport: f32) -> [f32; 5] {
    if viewport >= 620.0 {
        [44.0, 156.0, 84.0, viewport - 434.0, 150.0]
    } else {
        [
            36.0,
            86.0,
            63.0,
            (viewport - 185.0).clamp(80.0, 240.0),
            144.0,
        ]
    }
}

fn line(values: [String; 5], widths: [f32; 5], dark: bool, header: bool) -> El {
    let kit = crate::ui::kit::kit(dark);
    let mut line = row()
        .w_full()
        .min_h(32.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base);
    if header {
        line = line.fill(kit.c.layer_01);
    }
    for (index, (value, width)) in values.into_iter().zip(widths).enumerate() {
        let mut cell = col().w(width).min_w(width).px(8.0).py(6.0);
        if header {
            cell = cell.key(format!("native-kv-slowlog-column-{index}"));
        }
        line = line.child(
            cell.child(
                text(value)
                    .font(type_::LABEL)
                    .color(kit.c.text_base)
                    .wrap_anywhere(),
            ),
        );
    }
    line
}

fn table(entries: &[KvSlowLogEntry], dark: bool) -> El {
    let width = rune::memo::layout_size("native-kv-slowlog-x")
        .map(|[width, _]| width)
        .filter(|width| width.is_finite() && *width > 0.0)
        .unwrap_or(300.0);
    let widths = column_widths(width);
    let header = line(
        ["ID", "Time", "Duration", "Command", "Client"].map(String::from),
        widths,
        dark,
        true,
    );
    let mut rows = col().w_full();
    for e in entries {
        rows = rows.child(
            line(
                [
                    e.id.to_string(),
                    timestamp(e.timestamp),
                    duration(e.duration_us),
                    summary(&e.command),
                    e.client_addr
                        .as_deref()
                        .filter(|v| !v.is_empty())
                        .unwrap_or("no client info")
                        .into(),
                ],
                widths,
                dark,
                false,
            )
            .key(format!("native-kv-slowlog-row-{}", e.id)),
        );
    }
    col()
        .key("native-kv-slowlog-x")
        .w_full()
        .min_w(0.0)
        .min_h(0.0)
        .grow(1.0)
        .scroll_x()
        .child(
            col()
                .w(widths.iter().sum())
                .h_full()
                .min_h(0.0)
                .child(header)
                .child(
                    col()
                        .key("native-kv-slowlog-y")
                        .w_full()
                        .min_h(0.0)
                        .grow(1.0)
                        .scroll(rune::ScrollSpec {
                            stick_bottom: false,
                        })
                        .child(rows),
                ),
        )
}

pub(super) fn view(panel: &Panel, theme: Theme, dark: bool, refresh: fn(&mut AppState)) -> El {
    const KEY: &str = "native-kv-slowlog-refresh";
    let button = control(KEY, "Refresh", theme);
    let button = if matches!(panel, Panel::Loading) {
        button.disabled(true).focusable(false)
    } else {
        let action = move |s: &mut AppState, _: &mut rune::Tx| refresh(s);
        crate::ui::dialog::focused_enter(button.on_press_tx(action), KEY.into(), action)
    };
    let notice = |key, copy: &str| {
        col()
            .key(key)
            .grow(1.0)
            .w_full()
            .min_w(0.0)
            .center_y()
            .px(12.0)
            .child(
                text(copy.to_owned())
                    .color(theme.text)
                    .font(type_::LABEL)
                    .wrap(),
            )
    };
    let body = match panel {
        Panel::Idle => notice(
            "native-kv-slowlog-idle",
            "Refresh to read the server slow log.",
        ),
        Panel::Loading => notice("native-kv-slowlog-loading", "Loading slow log…"),
        Panel::Rows(v) if v.is_empty() => notice("native-kv-slowlog-empty", "No slowlog entries"),
        Panel::Rows(v) => table(v, dark),
        Panel::Unauthorized => notice(
            "native-kv-slowlog-unavailable",
            "Slow log unavailable. Check whether the server supports SLOWLOG GET and your account is allowed to read it.",
        ),
        Panel::Failed => notice(
            "native-kv-slowlog-failed",
            "Could not read the slow log. Use Refresh to retry.",
        ),
    };
    let kit = crate::ui::kit::kit(dark);
    col()
        .key("native-kv-slowlog-panel")
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .child(
            row()
                .w_full()
                .px(12.0)
                .py(6.0)
                .fill(kit.c.layer_01)
                .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
                .child(button),
        )
        .child(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_never_turns_acl_or_transport_failure_into_empty() {
        let mut panel = Panel::default();
        assert!(matches!(panel, Panel::Idle));
        panel.begin();
        assert!(matches!(panel, Panel::Loading));
        panel.fail("NOPERM this user has no permissions to run the 'slowlog|get' command");
        assert!(matches!(panel, Panel::Unauthorized));
        panel.begin();
        panel.fail("connection closed");
        assert!(matches!(panel, Panel::Failed));
        panel.begin();
        panel.succeed(vec![]);
        assert!(matches!(panel, Panel::Rows(rows) if rows.is_empty()));
    }

    #[test]
    fn rows_keep_newest_ids_and_display_units() {
        let entry = |id| KvSlowLogEntry {
            id,
            timestamp: 0,
            duration_us: 40,
            command: "PING".into(),
            client_addr: None,
        };
        let mut panel = Panel::default();
        panel.succeed((1..=101).map(entry).collect());
        assert!(
            matches!(panel, Panel::Rows(rows) if rows.len() == 100 && rows[0].id == 101 && rows[99].id == 2)
        );
        assert_eq!(duration(999), "999 µs");
        assert_eq!(duration(1234), "1.23 ms");
        assert_eq!(duration(1_000_000), "1.00 s");
        assert_eq!(timestamp(0), "—");
        assert_eq!(summary(&"界".repeat(100)), format!("{}…", "界".repeat(95)));
    }
}
