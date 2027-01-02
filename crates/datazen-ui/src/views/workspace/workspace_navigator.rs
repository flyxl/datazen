
use std::rc::Rc;

use crate::ui::prelude::*;
use rune::{ScrollSpec, TextCase};

use crate::views::wapp_icon::{WappIcon, WappIconImages};

pub const DEFAULT_WIDTH_PT: f32 = 180.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspacePageEntry {
    pub key: String,
    pub wapp_id: String,
    pub page_id: String,
    pub title: String,
    pub icon: Option<String>,
    pub version: String,
    pub author: Option<String>,
    pub description: Option<String>,
}

pub type OpenExtensionsSlot<S> = Rc<dyn Fn(&mut S)>;

pub type OpenWappPageSlot<S> = Rc<dyn Fn(&mut S, &str, &str)>;

pub struct WorkspaceNavigator<'a, S: 'static> {
    pages: &'a [WorkspacePageEntry],
    active_key: Option<&'a str>,
    width: Option<f32>,
    on_open_extensions: Option<OpenExtensionsSlot<S>>,
    on_open_page: Option<OpenWappPageSlot<S>>,
    images: Option<WappIconImages>,
}

impl<'a, S: 'static> WorkspaceNavigator<'a, S> {
    pub fn new(pages: &'a [WorkspacePageEntry], active_key: Option<&'a str>) -> Self {
        Self {
            pages,
            active_key,
            width: None,
            on_open_extensions: None,
            on_open_page: None,
            images: None,
        }
    }

    crate::ui::setters! {
        pub width: f32 => Some;
        pub on_open_extensions: OpenExtensionsSlot<S> => Some;
        pub on_open_page: OpenWappPageSlot<S> => Some;
        pub images: WappIconImages => Some;
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        col()
            .key("workspace-navigator")
            .h_full()
            .shrink()
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
            .fill(k.c.layer_01)
            .w(self.width.filter(|w| *w != 0.0).unwrap_or(DEFAULT_WIDTH_PT))
            .child(self.header_label(&k))
            .child(if self.pages.is_empty() {
                self.empty_state(&k)
            } else {
                self.nav_list(&k, dark)
            })
    }

    fn header_label(&self, k: &'static rune_kit::Kit) -> El {
        text(t("nav.workspacePages"))
            .key("workspace-navigator-label")
            .font(TextStyle::new(11.0, 600.0).tracking(0.3))
            .color(k.c.text_muted)
            .text_case(TextCase::Uppercase)
            .px(12.0)
            .pt(12.0)
            .pb(4.0)
    }

    fn empty_state(&self, k: &'static rune_kit::Kit) -> El {
        let mut empty = crate::ui::layout::pane("workspace-navigator-empty")
            .center()
            .gap(12.0)
            .px(12.0)
            .pb(24.0)
            .child(
                text(t("workspace.emptyHint"))
                    .key("workspace-navigator-empty-hint")
                    .font(TextStyle::new(12.0, 400.0).lh(19.5))
                    .color(k.c.text_muted)
                    .w_full()
                    .wrap()
                    .align(rune::Align::Center),
            );
        if let Some(slot) = &self.on_open_extensions {
            let slot = Rc::clone(slot);
            let button = button::large(t("workspace.openExtensions"), ButtonVariant::Outline)
                .on_press(move |state: &mut S| slot(state))
                .build_keyed(k, "workspace-open-extensions")
                .shrink();
            empty = empty.child(button);
        }
        empty
    }

    fn nav_list(&self, k: &'static rune_kit::Kit, dark: bool) -> El {
        col()
            .key("workspace-navigator-nav")
            .role("navigation")
            .flex_height()
            .scroll(ScrollSpec::default())
            .px(8.0)
            .pb(8.0)
            .children(self.pages.iter().map(|page| self.item(k, dark, page)))
    }

    fn item(&self, k: &'static rune_kit::Kit, dark: bool, page: &WorkspacePageEntry) -> El {
        let active = self.active_key == Some(page.key.as_str());
        let item_key = format!("workspace-nav-item-{}", page.key);
        let title_color = if active {
            k.c.text_accent
        } else {
            k.c.text_muted
        };

        let mut icon = WappIcon::new(Some(&page.wapp_id), page.icon.as_deref())
            .key(format!("{item_key}-icon"))
            .size_pt(16.0);
        if let Some(images) = &self.images {
            icon = icon.images(Rc::clone(images));
        }
        let icon = icon.build(dark).mt(2.0);

        let mut lines = col().flex_width().child(
            text(page.title.clone())
                .key(format!("{item_key}-title"))
                .font(TextStyle::new(12.0, 500.0))
                .color(title_color)
                .truncate(),
        );
        lines.push_some(
            page.description.as_deref().filter(|d| !d.is_empty()),
            |description| {
                k.muted_text(description.to_owned(), TextStyle::new(10.0, 400.0))
                    .key(format!("{item_key}-desc"))
                    .truncate()
            },
        );

        let mut item = crate::ui::layout::full_row(item_key)
            .items_start()
            .gap(8.0)
            .radius(k.radius.md)
            .px(8.0)
            .py(6.0)
            .mb(2.0)
            .help(
                page.description
                    .clone()
                    .unwrap_or_else(|| page.title.clone()),
            )
            .role("button")
            .disabled(self.on_open_page.is_none())
            .focusable(self.on_open_page.is_some())
            .child(icon)
            .child(lines);
        if active {
            item = item.fill(k.alpha(k.c.bg_accent, 0.2));
        } else if self.on_open_page.is_some() {
            item = item.hover(k.c.surface_raised);
        }
        if let Some(slot) = &self.on_open_page {
            let slot = Rc::clone(slot);
            let wapp_id = page.wapp_id.clone();
            let page_id = page.page_id.clone();
            item = item.on_press(move |state: &mut S| slot(state, &wapp_id, &page_id));
        }
        item
    }
}
