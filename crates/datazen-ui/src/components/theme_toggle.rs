
use crate::ui::prelude::*;
use std::rc::Rc;

use rune_kit::{popover, Dismiss, Placement};

use crate::components::themed_icon::{default_resolver, IconResolver, ResolvedIcon, ThemedIcon};
use crate::ui::theme::{mode_key, ThemeMode};

pub struct ThemeOption {
    pub value: ThemeMode,
    pub key: &'static str,
    pub icon_id: &'static str,
}

impl ThemeOption {
    const fn new(value: ThemeMode) -> Self {
        let key = mode_key(value);
        Self {
            value,
            key,
            icon_id: key,
        }
    }
}

pub const OPTIONS: [ThemeOption; 3] = [
    ThemeOption::new(ThemeMode::Light),
    ThemeOption::new(ThemeMode::Dark),
    ThemeOption::new(ThemeMode::System),
];

pub fn current_option(mode: ThemeMode) -> &'static ThemeOption {
    OPTIONS
        .iter()
        .find(|option| option.value == mode)
        .unwrap_or(&OPTIONS[2])
}

pub fn theme_icon_resolver() -> IconResolver {
    Rc::new(|id| match id {
        "theme.light" => ResolvedIcon::Lucide("sun".to_owned()),
        "theme.dark" => ResolvedIcon::Lucide("moon".to_owned()),
        "theme.system" => ResolvedIcon::Lucide("monitor".to_owned()),
        _ => default_resolver(id),
    })
}

pub struct ThemeToggle<S: 'static> {
    mode: ThemeMode,
    open: bool,
    resolver: Option<IconResolver>,
    on_toggle: Option<Rc<dyn Fn(&mut S)>>,
    on_select: Option<Rc<dyn Fn(&mut S, ThemeMode)>>,
    on_close: Option<Rc<dyn Fn(&mut S)>>,
}

impl<S: 'static> ThemeToggle<S> {
    pub fn new(mode: ThemeMode, open: bool) -> Self {
        Self {
            mode,
            open,
            resolver: None,
            on_toggle: None,
            on_select: None,
            on_close: None,
        }
    }

    crate::ui::setters! {
        pub resolver: IconResolver => Some;
    }

    crate::ui::callbacks! {
        on_toggle(&mut S);
        on_select(&mut S, ThemeMode);
        on_close(&mut S);
    }

    pub fn build_root(self, k: &Kit) -> El {
        let mut layer = Vec::new();
        let root = self.build(k, &mut layer);
        rune_kit::root(root, layer)
    }

    pub fn build(self, k: &Kit, layer: &mut Vec<El>) -> El {
        let current = current_option(self.mode);

        let tooltip = t("theme.tooltip").replacen("{current}", t(current.key), 1);

        let icon_el = self.icon(current.icon_id, 16.0).a11y_hidden();
        let mut trigger = button::regular(t(current.key), ButtonVariant::Ghost)
            .help(tooltip.clone())
            .label_with(move |_, ink| icon_el.color(ink));
        if let Some(on_toggle) = &self.on_toggle {
            let action = Rc::clone(on_toggle);
            trigger = trigger.on_press(move |s: &mut S| action(s));
        }
        let trigger = trigger.build_keyed(k, "theme-toggle-button");

        let root = row().key("theme-toggle").child(trigger);

        if self.open {
            let close = self
                .on_close
                .clone()
                .unwrap_or_else(|| Rc::new(|_s: &mut S| {}));
            let dismiss = Dismiss::modal("theme-toggle-scrim", move |s: &mut S| close(s));
            let mut panel = col()
                .key("theme-toggle-menu")
                .min_w(144.0)
                .padding(4.0)
                .radius(k.radius.md);
            for option in &OPTIONS {
                panel = panel.child(self.option_row(k, option));
            }
            let panel = dismiss.mount(panel, layer);
            layer.push(popover::anchored(
                k,
                popover::raised(k, panel, k.radius.lg),
                "theme-toggle-button",
                Placement::BottomEnd,
                4.0,
            ));
        }
        root
    }

    fn option_row(&self, k: &Kit, option: &ThemeOption) -> El {
        let is_current = option.value == self.mode;
        let label = t(option.key);

        let mut row = crate::ui::layout::aligned_row(
            format!("theme-option-{}", option.value.as_str()),
            8.0,
        )
        .px(12.0)
        .py(8.0)
        .radius(k.radius.sm)
        .role("button")
        .focusable(true)
        .help(label.to_owned())
        .child(
            self.icon(option.icon_id, 14.0)
                .key(format!("theme-option-{}-icon", option.value.as_str()))
                .color(if is_current {
                    k.c.text_accent
                } else {
                    k.c.text_muted
                })
                .a11y_hidden(),
        )
        .child(
            text(label)
                .key(format!("theme-option-{}-text", option.value.as_str()))
                .font(k.ty.text_xsmall)
                .color(if is_current {
                    k.c.text_accent
                } else {
                    k.c.text_muted
                }),
        );
        if is_current {
            row = row.fill(k.alpha(k.c.bg_accent, 0.1));
        } else {
            row = row.hover(k.c.surface_raised);
        }
        if let Some(on_select) = &self.on_select {
            let action = Rc::clone(on_select);
            let value = option.value;
            row = row.on_press(move |s: &mut S| action(s, value));
        }
        row
    }

    fn icon(&self, icon_id: &str, size: f32) -> El {
        let mut icon = ThemedIcon::<S>::new("theme-toggle-icon", icon_id).size_pt(size);
        if let Some(resolver) = &self.resolver {
            let resolver = Rc::clone(resolver);
            icon = icon.resolver(resolver);
        }
        icon.build(true)
    }
}
