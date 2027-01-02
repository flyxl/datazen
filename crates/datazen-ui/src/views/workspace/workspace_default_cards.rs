
use std::rc::Rc;

use crate::ui::prelude::*;

use crate::views::wapp_icon::{WappIcon, WappIconImages};
use crate::views::workspace_navigator::{OpenExtensionsSlot, OpenWappPageSlot, WorkspacePageEntry};

pub const CARD_MIN_PT: f32 = 240.0;

pub type OpenPageSlot<S> = OpenWappPageSlot<S>;

pub struct WorkspaceDefaultCards<'a, S: 'static> {
    pages: &'a [WorkspacePageEntry<'a>],
    on_open: Option<OpenPageSlot<S>>,
    on_open_extensions: Option<OpenExtensionsSlot<S>>,
    images: Option<WappIconImages>,
}

impl<'a, S: 'static> WorkspaceDefaultCards<'a, S> {
    pub fn new(pages: &'a [WorkspacePageEntry<'a>]) -> Self {
        Self {
            pages,
            on_open: None,
            on_open_extensions: None,
            images: None,
        }
    }

    crate::ui::setters! {
        pub on_open: OpenPageSlot<S> => Some;
        pub on_open_extensions: OpenExtensionsSlot<S> => Some;
        pub images: WappIconImages => Some;
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        if self.pages.is_empty() {
            self.empty_state(&k)
        } else {
            self.cards_root(&k, dark)
        }
    }

    fn cards_root(&self, k: &'static rune_kit::Kit, dark: bool) -> El {
        layout::scroll_pane("workspace-default-cards").child(self.cards_body(k, dark))
    }

    fn cards_body(&self, k: &'static rune_kit::Kit, dark: bool) -> El {
        col()
            .key("workspace-default-cards-body")
            .px(24.0)
            .py(24.0)
            .child(
                text(t("workspace.defaultTitle"))
                    .key("workspace-default-cards-title")
                    .font(TextStyle::new(16.0, 600.0))
                    .color(k.c.text_base),
            )
            .child(
                text(t("workspace.defaultHint"))
                    .key("workspace-default-cards-hint")
                    .font(TextStyle::new(12.0, 400.0))
                    .color(k.c.text_muted)
                    .mt(4.0)
                    .mb(20.0),
            )
            .child(
                layout::full_row("workspace-default-cards-grid")
                    .flex_wrap()
                    .gap(14.0)
                    .children(self.pages.iter().map(|page| self.card(k, dark, page))),
            )
    }

    fn card(&self, k: &'static rune_kit::Kit, dark: bool, page: &WorkspacePageEntry<'_>) -> El {
        let card_key = format!("workspace-default-card-{}", page.key);

        let mut icon = WappIcon::new(Some(page.wapp_id), page.icon)
            .key(format!("{card_key}-icon"))
            .size_pt(20.0);
        if let Some(images) = &self.images {
            icon = icon.images(Rc::clone(images));
        }
        let icon_well = row()
            .key(format!("{card_key}-icon-slot"))
            .size(40.0, 40.0)
            .shrink()
            .center()
            .radius(k.radius.md)
            .fill(k.c.layer_02)
            .child(icon.build(dark));

        let mut lines = layout::flexible_column(format!("{card_key}-lines")).child(
            text(page.title.to_owned())
                .key(format!("{card_key}-title"))
                .font(TextStyle::new(14.0, 600.0))
                .color(k.c.text_base)
                .truncate(),
        );
        if let Some(description) = page.description.filter(|d| !d.is_empty()) {
            lines = lines.child(
                text(description.to_owned())
                    .key(format!("{card_key}-desc"))
                    .font(TextStyle::new(12.0, 400.0).lh(19.5))
                    .color(k.c.text_muted)
                    .mt(4.0)
                    .wrap(),
            );
        }

        let byline = match page.author {
            Some(author) if !author.is_empty() => format!(" · {author}"),
            _ => String::new(),
        };
        let meta = layout::full_row(format!("{card_key}-meta"))
            .pt(8.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .child(
                text(format!("v{}{}", page.version, byline))
                    .key(format!("{card_key}-meta-text"))
                    .font(TextStyle::new(11.0, 400.0))
                    .color(k.c.text_muted),
            );

        let mut card = col()
            .key(card_key.clone())
            .w(CARD_MIN_PT)
            .gap(10.0)
            .radius(k.radius.lg)
            .border(1.0, k.c.border_base)
            .fill(k.c.layer_01)
            .padding(16.0)
            .child(icon_well)
            .child(lines)
            .child(col().key(format!("{card_key}-spacer")).flex_height())
            .child(meta)
            .role("button")
            .disabled(self.on_open.is_none())
            .focusable(self.on_open.is_some());
        if let Some(slot) = &self.on_open {
            let slot = Rc::clone(slot);
            let wapp_id = page.wapp_id.to_owned();
            let page_id = page.page_id.to_owned();
            card = card
                .hover(k.c.surface_raised)
                .on_press(move |state: &mut S| slot(state, &wapp_id, &page_id));
        }
        card
    }

    fn empty_state(&self, k: &'static rune_kit::Kit) -> El {
        let mut empty = layout::vertical_pane("workspace-empty")
            .center()
            .gap(12.0)
            .padding(32.0)
            .child(
                text(t("workspace.emptyTitle"))
                    .key("workspace-empty-title")
                    .font(TextStyle::new(14.0, 600.0))
                    .color(k.c.text_base),
            )
            .child(
                text(t("workspace.emptyHint"))
                    .key("workspace-empty-hint")
                    .font(TextStyle::new(12.0, 400.0).lh(19.5))
                    .color(k.c.text_muted)
                    .w_full()
                    .max_w(320.0)
                    .wrap()
                    .align(rune::Align::Center),
            );
        if let Some(slot) = &self.on_open_extensions {
            let slot = Rc::clone(slot);
            empty = empty.child(
                button::large(t("workspace.openExtensions"), ButtonVariant::Outline)
                    .on_press(move |state: &mut S| slot(state))
                    .build_keyed(k, "workspace-open-extensions")
                    .shrink(),
            );
        }
        empty
    }
}
