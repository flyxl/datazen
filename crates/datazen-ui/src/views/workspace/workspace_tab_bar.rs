
use std::rc::Rc;

use crate::ui::prelude::*;

use crate::icons::ICON_X;
use crate::views::wapp_icon::{WappIcon, WappIconImages};
use crate::views::wapp_page_shell::WorkspaceTabVm;

pub type ActivateTabSlot<S> = Rc<dyn Fn(&mut S, &str)>;

pub type CloseTabSlot<S> = Rc<dyn Fn(&mut S, &str)>;

pub struct WorkspaceTabBar<'a, S: 'static> {
    tabs: &'a [WorkspaceTabVm],
    active_key: Option<&'a str>,
    on_activate: Option<ActivateTabSlot<S>>,
    on_close: Option<CloseTabSlot<S>>,
    images: Option<WappIconImages>,
}

impl<'a, S: 'static> WorkspaceTabBar<'a, S> {
    pub fn new(tabs: &'a [WorkspaceTabVm], active_key: Option<&'a str>) -> Self {
        Self {
            tabs,
            active_key,
            on_activate: None,
            on_close: None,
            images: None,
        }
    }

    crate::ui::setters! {
        pub on_activate: ActivateTabSlot<S> => Some;
        pub on_close: CloseTabSlot<S> => Some;
        pub images: WappIconImages => Some;
    }

    pub fn build(self, dark: bool) -> Option<El> {
        if self.tabs.is_empty() {
            return None;
        }
        let k = kit(dark);
        Some(
            layout::full_row("workspace-tabbar")
                .shrink()
                .items_center()
                .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
                .fill(k.c.layer_01)
                .child(
                    row()
                        .key("workspace-tabbar-strip")
                        .flex_width()
                        .scroll_x()
                        .children(self.tabs.iter().map(|tab| self.entry(&k, dark, tab))),
                ),
        )
    }

    fn entry(&self, k: &'static rune_kit::Kit, dark: bool, tab: &WorkspaceTabVm) -> El {
        let active = self.active_key == Some(tab.key.as_str());
        let entry_key = format!("workspace-tab-{}", tab.key);

        let mut wapp_icon = WappIcon::new(Some(&tab.wapp_id), tab.icon.as_deref())
            .key(format!("{entry_key}-icon"))
            .size_pt(14.0);
        if let Some(images) = &self.images {
            wapp_icon = wapp_icon.images(Rc::clone(images));
        }
        let mut activate = layout::control_group(format!("{entry_key}-activate"), 6.0)
            .role("button")
            .focusable(true)
            .child(wapp_icon.build(dark))
            .child(
                text(tab.title.clone())
                    .key(format!("{entry_key}-title"))
                    .font(TextStyle::new(12.0, 400.0))
                    .color(if active {
                        k.c.text_base
                    } else {
                        k.c.text_muted
                    })
                    .group_color(k.c.text_base)
                    .max_w(160.0)
                    .truncate(),
            );
        if let Some(slot) = &self.on_activate {
            let slot = Rc::clone(slot);
            let key = tab.key.clone();
            activate = activate.on_press(move |state: &mut S| slot(state, &key));
        }

        let mut close = crate::ui::button::action(
            format!("{entry_key}-close"),
            format!("{} {}", t("common.close"), tab.title),
        )
        .shrink()
        .padding(2.0)
        .radius(crate::ui::BUTTON_RADIUS)
        .group_opacity(0.0, 1.0)
        .hover_group_pointer()
        .hover(k.c.surface_raised)
        .child(
            icon(&ICON_X, 12.0)
                .key(format!("{entry_key}-close-x"))
                .group_color(k.c.text_base)
                .color(k.c.text_muted),
        );
        if let Some(slot) = &self.on_close {
            let slot = Rc::clone(slot);
            let key = tab.key.clone();
            close = close.on_press(move |state: &mut S| slot(state, &key));
        }

        let content = layout::control_group(format!("{entry_key}-content"), 6.0)
            .px(12.0)
            .py(8.0)
            .child(activate)
            .child(close);

        let underline = layout::full_row(format!("{entry_key}-underline"))
            .h(2.0)
            .shrink()
            .fill(if active {
                k.c.bg_accent
            } else {
                rune::Color::TRANSPARENT
            });

        let mut entry = col()
            .key(entry_key.clone())
            .shrink()
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
            .help(format!("{} · v{}", tab.title, tab.version))
            .hover_group()
            .child(content)
            .child(underline);
        if active {
            entry = entry.fill(k.c.bg_base);
        } else {
            entry = k.apply_hover_motion(entry.hover(k.c.surface_raised));
        }
        entry
    }
}
