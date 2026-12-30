//! The standalone terminal and the embedded command line share input and history.
use super::{
    console_completions, control, event, terminal_submit, tool_input, AppState, KvTool,
    KvWorkbench, TextEdit,
};
use crate::ui::layout::Flexible;
use rune::{row, text, tok::Theme, El};

pub(super) fn view(
    root: El,
    state: &KvWorkbench,
    theme: Theme,
    dark: bool,
    max_width: Option<f32>,
) -> El {
    let panel = &state.tools;
    let layout_console = max_width.is_none();
    let command = tool_input("native-kv-console-input", &panel.command, |p| {
        &mut p.command
    });
    let command = if let Some(width) = max_width {
        command.width(width.min(380.0))
    } else {
        command
            .grow()
            .min_width(64.0)
            .placeholder("Enter a Redis command…")
            .label("Redis command")
    };
    let command = command
        .on_submit(|s: &mut AppState, _| terminal_submit(s))
        .on_key(|s: &mut AppState, event: &rune::KeyEvent, _| {
            if event.mods.shift || event.mods.alt || event.mods.cmd || event.mods.ctrl {
                return false;
            }
            let Some(vm) = s.native_kv.as_mut() else {
                return false;
            };
            match event.key {
                rune::Key::Tab => {
                    let first = console_completions::suggestions(vm).into_iter().next();
                    if let Some(first) = first {
                        vm.tools.command.replace_text(first.text);
                        true
                    } else {
                        false
                    }
                }
                rune::Key::Up | rune::Key::Down if !vm.tools.console_history.is_empty() => {
                    vm.tools.recall(event.key == rune::Key::Up);
                    true
                }
                _ => false,
            }
        })
        .build(dark);
    let mut suggestions = row()
        .gap(4.0)
        .flex_wrap()
        .key("native-kv-completion-options");
    for candidate in console_completions::suggestions(state) {
        suggestions = suggestions.child(control(&candidate.id, &candidate.label, theme).on_press(
            move |s: &mut AppState| {
                if let Some(vm) = s.native_kv.as_mut() {
                    vm.tools.command.replace_text(candidate.text.clone());
                }
            },
        ));
    }
    let console = row().gap(6.0);
    let console = if layout_console {
        console.w_full().center_y()
    } else {
        console.flex_wrap()
    };
    let mut console = console
        .child(
            text(format!("db{}>", state.db_index.unwrap_or(0)))
                .key("native-kv-console-prompt")
                .color(theme.text),
        )
        .child(command)
        .child(
            control("native-kv-console-run", "Run", theme).on_press(|s: &mut AppState| {
                event(s, |p| KvTool::Console(p.command.text.clone()));
            }),
        );
    let mut footer_actions = row().w_full().gap(6.0).flex_wrap();
    if !panel.console_history.is_empty() {
        for (key, label, older) in [
            ("native-kv-console-older", "Older", true),
            ("native-kv-console-newer", "Newer", false),
        ] {
            let recall = control(key, label, theme).on_press(move |s: &mut AppState| {
                if let Some(vm) = s.native_kv.as_mut() {
                    vm.tools.recall(older);
                }
            });
            if layout_console {
                footer_actions = footer_actions.child(recall);
            } else {
                console = console.child(recall);
            }
        }
    }
    let queue = control("native-kv-console-queue", "Queue", theme).on_press(|s: &mut AppState| {
        if let Some(vm) = s.native_kv.as_mut() {
            let command = vm.tools.command.text.trim();
            if !command.is_empty() && command.len() <= 4096 && vm.tools.console_queue.len() < 8 {
                vm.tools.console_queue.push(command.to_owned());
                vm.tools.command = TextEdit::new("");
            }
        }
    });
    if layout_console {
        footer_actions = footer_actions.child(queue);
    } else {
        console = console.child(queue);
    }
    let mut queued = row().gap(6.0).flex_wrap();
    if !panel.console_queue.is_empty() {
        queued = queued
            .child(
                text(format!("{} queued", panel.console_queue.len()))
                    .key("native-kv-console-count")
                    .color(theme.text),
            )
            .child(
                control("native-kv-console-run-batch", "Run queued commands", theme).on_press(
                    |s: &mut AppState| event(s, |p| KvTool::ConsoleBatch(p.console_queue.clone())),
                ),
            )
            .child(
                control("native-kv-console-clear-queue", "Clear queue", theme).on_press(
                    |s: &mut AppState| {
                        if let Some(vm) = s.native_kv.as_mut() {
                            vm.tools.console_queue.clear();
                        }
                    },
                ),
            );
    }
    if layout_console {
        let kit = crate::ui::kit::kit(dark);
        let header = crate::ui::layout::flexible_aligned_row("native-kv-console-toolbar", 6.0)
            .px(12.0)
            .py(6.0)
            .fill(kit.c.layer_01)
            .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
            .child(
                text("Enter: run · ↑/↓: history · Tab: complete")
                    .key("native-kv-console-shortcuts")
                    .color(kit.c.text_muted)
                    .flex_width()
                    .wrap(),
            )
            .child(
                text("Read-only console")
                    .key("native-kv-console-heading")
                    .color(kit.c.text_base),
            );
        let mut footer = crate::ui::layout::flexible_stack("native-kv-console-footer", 4.0)
            .px(12.0)
            .py(6.0)
            .fill(kit.c.layer_01)
            .border_sides([1.0, 0.0, 0.0, 0.0], kit.c.border_base);
        footer = footer.child(suggestions);
        if !panel.console_queue.is_empty() {
            footer = footer.child(queued);
        }
        if panel.console_set_review.is_some() {
            footer = footer.child(console_completions::set_review(state, theme));
        }
        return root
            .child(header)
            .child(super::super::transcript::view(state, theme))
            .child(footer.child(footer_actions).child(console));
    }
    root.child(text("Read-only console").color(theme.text))
        .child(console)
        .child(suggestions)
        .child(queued)
        .child(console_completions::set_review(state, theme))
}
