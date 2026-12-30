//! Only a dedicated Pub/Sub tab owns the subscription form and message lane.
use super::{
    control, event, pubsub_filter_needle, pubsub_matches, tool_header, tool_input, AppState,
    KvTool, KvWorkbench, TextField,
};
use crate::ui::button::KeyedButton;
use crate::ui::layout;
use rune::{col, row, text, tok::Theme, El};
pub(super) fn heading(theme: Theme) -> El {
    text("Pub/Sub: comma-separated channels or patterns")
        .color(theme.text)
        .wrap()
}

pub(super) fn view(root: El, state: &KvWorkbench, theme: Theme, dark: bool) -> El {
    let panel = &state.tools;
    let [width, height] = rune::memo::layout_size("native-kv-right-pane").unwrap_or([280.0, 440.0]);
    let pubsub_wide = width >= PUBSUB_SPLIT_MIN;
    let pubsub_field = |preferred: f32| {
        if pubsub_wide {
            PUBSUB_FORM_WIDTH - 24.0
        } else {
            preferred.min((width - 24.0).max(1.0))
        }
    };
    let channel = tool_input("native-kv-channel", &panel.channel, |p| &mut p.channel)
        .label("Channels")
        .width(pubsub_field(200.0))
        .build(dark);
    let patterns = tool_input("native-kv-channel-patterns", &panel.patterns, |p| {
        &mut p.patterns
    })
    .label("Patterns")
    .width(pubsub_field(160.0))
    .build(dark);
    let fields = if pubsub_wide {
        col().w_full().gap(8.0)
    } else {
        row().w_full().gap(8.0).flex_wrap()
    };

    let labeled = |label: &'static str, input: El| {
        col()
            .gap(4.0)
            .child(text(label).color(theme.text))
            .child(input)
    };
    let inputs = fields
        .child(labeled("Channels", channel))
        .child(labeled("Patterns", patterns));
    let mut pubsub = row()
        .gap(6.0)
        .center_y()
        .flex_wrap()
        .child(
            control("native-kv-subscribe", "Subscribe", theme).on_press(|s: &mut AppState| {
                let Some(vm) = &s.native_kv else {
                    return;
                };
                let channels = vm.tools.channel.text.clone();
                let patterns = vm.tools.patterns.text.clone();
                s.kv_pubsub(super::super::KvPubSubAction::Add { channels, patterns });
            }),
        )
        .child(
            control("native-kv-read-messages", "Read messages", theme).on_press(
                |s: &mut AppState| {
                    s.kv_pubsub(super::super::KvPubSubAction::Read);
                },
            ),
        );
    if state.writable {
        let message = tool_input("native-kv-message", &panel.message, |p| &mut p.message)
            .label("Message")
            .width(pubsub_field(200.0))
            .build(dark);
        pubsub =
            pubsub
                .child(message)
                .child(control("native-kv-publish", "Publish", theme).on_press(
                    |s: &mut AppState| {
                        event(s, |p| KvTool::Publish {
                            channel: p.channel.text.clone(),
                            message: p.message.text.clone(),
                        })
                    },
                ));
    }
    let groups = state
        .pubsub
        .groups
        .iter()
        .fold(col().gap(4.0).w_full(), |list, group| {
            let id = group.id;
            let label = group
                .channels
                .iter()
                .map(|name| format!("Channel: {name}"))
                .chain(group.patterns.iter().map(|name| format!("Pattern: {name}")))
                .collect::<Vec<_>>()
                .join(", ");
            let key = format!("native-kv-unsubscribe-{id}");
            list.child(
                col()
                    .w_full()
                    .gap(3.0)
                    .child(text(label).color(theme.text).wrap())
                    .child(control(&key, "Unsubscribe", theme).on_press(
                        move |s: &mut AppState| {
                            s.kv_pubsub(super::super::KvPubSubAction::Remove { group: id });
                        },
                    )),
            )
        });
    let form = tool_header("native-kv-pubsub-toolbar", dark)
        .child(heading(theme))
        .child(inputs)
        .child(pubsub)
        .child(groups);
    root.gap(0.0)
        .child(pubsub_layout(state, form, pubsub_wide, height, theme, dark))
}
const PUBSUB_FORM_WIDTH: f32 = 360.0;
// Select by the measured right pane, so dragging the workspace split also
// switches layout. Leave at least 248 logical pixels for the message lane.
const PUBSUB_SPLIT_MIN: f32 = PUBSUB_FORM_WIDTH + 248.0;

fn pubsub_layout(
    state: &KvWorkbench,
    form: El,
    wide: bool,
    height: f32,
    theme: Theme,
    dark: bool,
) -> El {
    let scroll = rune::ScrollSpec {
        stick_bottom: false,
    };
    let panel = &state.tools;
    let live = &state.pubsub;
    let kit = crate::ui::kit::kit(dark);
    let needle = pubsub_filter_needle(&live.filter.text);
    let shown: Vec<_> = live
        .rows
        .iter()
        .filter(|message| pubsub_matches(message, &needle))
        .collect();
    let count = if needle.is_empty() {
        format!("{} messages", live.rows.len())
    } else {
        format!("{} of {} messages", shown.len(), live.rows.len())
    };
    let search = TextField::new("native-kv-pubsub-filter", &live.filter)
        .label("Filter messages")
        .placeholder("Filter messages")
        .height(28.0)
        .width(144.0)
        .on_edit(|s: &mut AppState| {
            s.native_kv
                .as_mut()
                .map(|vm| &mut vm.pubsub.filter)
                .unwrap_or(&mut s.detached_input)
        })
        .build(dark);
    let clear = rune_kit::Button::new("Clear")
        .control_size(rune_kit::ControlSize::Small)
        .disabled(live.rows.is_empty())
        .on_press(|s: &mut AppState| {
            if let Some(vm) = &mut s.native_kv {
                vm.pubsub.clear();
            }
        })
        .build_keyed(kit, "native-kv-pubsub-clear");
    let heading = tool_header("native-kv-pubsub-messages-heading", dark)
        .child(
            row()
                .gap(8.0)
                .flex_wrap()
                .child(
                    text(if !live.groups.is_empty() {
                        "Messages · Subscribed"
                    } else {
                        "Messages"
                    })
                    .color(theme.text),
                )
                .child(
                    text(count)
                        .key("native-kv-pubsub-count")
                        .color(kit.c.text_muted),
                ),
        )
        .child(
            row()
                .center_y()
                .gap(6.0)
                .flex_wrap()
                .child(search)
                .child(clear),
        );
    let status = if panel.request.is_some() {
        Some("Working…")
    } else if panel.output.is_empty() {
        None
    } else {
        Some(panel.output.as_str())
    };
    let mut output = layout::pane("native-kv-pubsub-output-scroll")
        .padding(12.0)
        .gap(6.0)
        .scroll_xy()
        .children(status.map(|status| {
            text(status)
                .key("native-kv-pubsub-action-status")
                .color(theme.text)
                .wrap()
        }))
        .children(live.error.as_deref().map(|error| {
            text(error)
                .key("native-kv-pubsub-error")
                .color(theme.text)
                .wrap()
        }));
    if shown.is_empty() {
        let empty = if !live.rows.is_empty() {
            "No matching messages."
        } else if !live.groups.is_empty() {
            "Waiting for messages…"
        } else {
            "Subscribe to channels or patterns to see messages."
        };
        output = output.child(
            text(empty)
                .key("native-kv-pubsub-empty")
                .color(kit.c.text_muted)
                .wrap(),
        );
    } else {
        for message in shown {
            let time = i64::try_from(message.timestamp_ms)
                .ok()
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map_or_else(
                    || "Time unavailable".into(),
                    |time| time.format("%H:%M:%S%.3f UTC").to_string(),
                );
            output = output.child(
                layout::flexible_stack(format!("native-kv-pubsub-row-{}", message.id), 3.0)
                    .padding(6.0)
                    .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
                    .child(
                        row()
                            .gap(8.0)
                            .flex_wrap()
                            .child(text(time).color(kit.c.text_muted))
                            .child(text(message.channel.as_str()).color(theme.text).wrap()),
                    )
                    .child(text(message.payload.as_str()).color(theme.text).wrap()),
            );
        }
    }
    let messages = col()
        .key("native-kv-pubsub-messages")
        .min_w(0.0)
        .min_h(0.0)
        .grow(1.0)
        .child(heading)
        .child(output);
    if wide {
        let kit = crate::ui::kit::kit(dark);
        layout::full_row("native-kv-pubsub-split")
            .min_h(0.0)
            .grow(1.0)
            .items_stretch()
            .child(
                col()
                    .key("native-kv-pubsub-form-scroll")
                    .w(PUBSUB_FORM_WIDTH)
                    .min_h(0.0)
                    .border_sides([0.0, 1.0, 0.0, 0.0], kit.c.border_base)
                    .scroll(scroll)
                    .child(form),
            )
            .child(messages)
    } else {
        // Keep controls scrollable when the pane is short or the writable
        // Publish controls wrap. The shared section strip is 40 pixels high.
        let controls_max = ((height - 40.0) * 0.54).max(0.0);
        layout::pane("native-kv-pubsub-stack")
            .child(
                layout::full_column("native-kv-pubsub-form-scroll")
                    .max_h(controls_max)
                    .scroll(scroll)
                    .child(form),
            )
            .child(messages)
    }
}
