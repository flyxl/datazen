//! Redis overview key sample, rendered from the host's bounded memory report.
use super::{AppState, KvWorkbench};
use datazen_ui_api::native_kv::{KvOverviewBigKey, KvOverviewBigKeysStatus};
use rune::{
    col, row, text,
    tok::{self, type_},
    El,
};

fn format_size(bytes: u64) -> String {
    if bytes == 0 {
        "—".into()
    } else if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn ttl_text(sample: &KvOverviewBigKey) -> String {
    if sample.missing {
        return "Key disappeared".into();
    }
    match sample.ttl_ms {
        Some(-1) => "No expiry".into(),
        Some(ttl) if ttl >= 0 => format!("{}s", (ttl as f64 / 1000.0).round() as u64),
        _ => "—".into(),
    }
}

fn row_view(
    state: &KvWorkbench,
    sample: &KvOverviewBigKey,
    rank: usize,
    db: u32,
    theme: tok::Theme,
    dark: bool,
) -> El {
    let k = crate::ui::kit::kit(dark);
    let (owner, generation) = state.tab_owner();
    let owner = owner.to_owned();
    let key = sample.key.clone();
    let id = format!("native-kv-overview-big-key-{rank}");
    let activate = move |app: &mut AppState, tx: &mut rune::Tx| {
        if app.kv_jump_overview_key((&owner, generation), db, key.clone()) {
            tx.focus("native-kv-tab-details", tx.by_keys());
        }
    };
    crate::ui::dialog::focused_enter(
        row()
            .key(id.clone())
            .role("button")
            .focusable(true)
            .label(format!("Open {} in DB {db}", sample.key))
            .w_full()
            .min_w(0.0)
            .gap(6.0)
            .center_y()
            .padding(3.0)
            .child(text(rank.to_string()).color(k.c.text_muted))
            .child(
                text(sample.key.as_str())
                    .color(theme.text)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(
                text(sample.key_type.as_deref().unwrap_or("unknown"))
                    .font(type_::LABEL)
                    .color(k.c.text_muted)
                    .px(4.0)
                    .border(1.0, k.c.border_base)
                    .radius(3.0),
            )
            .child(text(format_size(sample.bytes)).color(theme.text_secondary))
            .child(text(ttl_text(sample)).color(k.c.text_muted))
            .on_press_tx(activate.clone()),
        id,
        activate,
    )
}

pub(super) fn view(state: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    let k = crate::ui::kit::kit(dark);
    let mut body = col()
        .key("native-kv-overview-big-keys")
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(text("Top 5 Big Keys").font(type_::LABEL).color(theme.text));
    let report = state
        .overview_result
        .as_ref()
        .and_then(|value| value.as_ref().ok());
    let Some(report) = report else {
        return body.child(
            text("Big-key sample unavailable.")
                .key("native-kv-overview-big-keys-unavailable")
                .color(k.c.text_muted)
                .wrap(),
        );
    };
    match &report.big_keys {
        KvOverviewBigKeysStatus::Ready(sample) => {
            body = body.child(
                text(format!("Sampled DB {}", sample.db_index))
                    .key("native-kv-overview-big-keys-db")
                    .color(k.c.text_muted),
            );
            if sample.truncated {
                body = body.child(
                    text("More keys exist; showing a bounded sample.")
                        .key("native-kv-overview-big-keys-truncated")
                        .color(k.c.warning.fg)
                        .wrap(),
                );
            }
            if sample.rows.is_empty() {
                return body.child(
                    text("No big keys found in this sample.")
                        .key("native-kv-overview-big-keys-empty")
                        .color(k.c.text_muted)
                        .wrap(),
                );
            }
            for (rank, row) in sample.rows.iter().enumerate() {
                body = body.child(row_view(state, row, rank + 1, sample.db_index, theme, dark));
            }
            body
        }
        KvOverviewBigKeysStatus::Unauthorized => body.child(
            text("Big-key sampling is unavailable with this connection's permissions.")
                .key("native-kv-overview-big-keys-unauthorized")
                .color(k.c.warning.fg)
                .wrap(),
        ),
        KvOverviewBigKeysStatus::Failed => body.child(
            text("Could not load the big-key sample. Refresh the overview to retry.")
                .key("native-kv-overview-big-keys-failed")
                .color(k.c.danger.fg)
                .wrap(),
        ),
        KvOverviewBigKeysStatus::Unavailable => body.child(
            text("Big-key sample unavailable.")
                .key("native-kv-overview-big-keys-unavailable")
                .color(k.c.text_muted)
                .wrap(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{format_size, ttl_text};
    use datazen_ui_api::native_kv::KvOverviewBigKey;

    #[test]
    fn matches_react_size_and_ttl_display_rules() {
        assert_eq!(format_size(0), "—");
        assert_eq!(format_size(42), "42 B");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(1_572_864), "1.5 MB");
        let sample = |ttl_ms, missing| KvOverviewBigKey {
            key: "fixture".into(),
            bytes: 32,
            key_type: None,
            ttl_ms,
            missing,
        };
        assert_eq!(ttl_text(&sample(Some(-1), false)), "No expiry");
        assert_eq!(ttl_text(&sample(Some(1499), false)), "1s");
        assert_eq!(ttl_text(&sample(Some(-2), false)), "—");
        assert_eq!(ttl_text(&sample(Some(500), true)), "Key disappeared");
    }
}
