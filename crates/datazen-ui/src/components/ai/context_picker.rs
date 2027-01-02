

use std::rc::Rc;

use crate::ui::prelude::*;
use rune::{Key, KeyEvent, ScrollSpec};

use super::ai_egress_notice::{ContextItem, ContextKind};
use crate::icons::{ICON_CHEVRON_LEFT, ICON_FILE, ICON_FOLDER, ICON_LAYERS, ICON_TABLE};
use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone};

pub const MAX_RECENT: usize = 8;

const W: f32 = 288.0;
const MAX_H: f32 = 240.0;
const ICON_PT: f32 = 14.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickerView {
    #[default]
    Root,
    Tables,
    Files,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerCategory {
    Tables,
    Files,
}

impl PickerCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            PickerCategory::Tables => "tables",
            PickerCategory::Files => "files",
        }
    }

    fn view(self) -> PickerView {
        match self {
            PickerCategory::Tables => PickerView::Tables,
            PickerCategory::Files => PickerView::Files,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickerPosition {
    #[default]
    Above,
    Below,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerRow {
    Category { id: PickerCategory, label: String },
    Section { label: String },
    Item(ContextItem),
}

#[derive(Clone, Debug, PartialEq)]
pub enum PickerKeyOutcome {
    Ignored,
    Consumed,
    Selected(ContextItem),
    Close,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContextEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub children: Vec<ContextEntry>,
}

pub fn matches_query(item: &ContextItem, q: &str) -> bool {
    let lower = q.to_lowercase();
    item.name.to_lowercase().contains(lower.as_str())
        || item.id.to_lowercase().contains(lower.as_str())
}

pub fn is_ctx_yaml(name: &str) -> bool {
    name.ends_with(".ctx.yaml") || name.ends_with(".ctx.yml")
}

pub fn item_icon(item: &ContextItem) -> &'static rune::Icon {
    match item.kind {
        ContextKind::Table => &ICON_TABLE,
        ContextKind::Dir => &ICON_FOLDER,
        ContextKind::File if is_ctx_yaml(&item.name) => &ICON_LAYERS,
        ContextKind::File => &ICON_FILE,
    }
}

pub fn table_label(schema: Option<&str>, name: &str) -> String {
    match schema {
        Some(schema) if !schema.is_empty() => format!("{schema}.{name}"),
        _ => name.to_owned(),
    }
}

pub fn entry_to_item(entry: &ContextEntry) -> ContextItem {
    ContextItem {
        kind: if entry.is_dir {
            ContextKind::Dir
        } else {
            ContextKind::File
        },
        id: entry.path.clone(),
        name: entry.name.clone(),
    }
}

pub fn flatten_file_entries(entries: &[ContextEntry]) -> Vec<ContextItem> {
    let mut result = Vec::new();
    for entry in entries {
        result.push(entry_to_item(entry));
        result.extend(flatten_file_entries(&entry.children));
    }
    result
}

#[derive(Clone, Debug, Default)]
pub struct ContextPickerState {
    view: PickerView,
    recent: Vec<ContextItem>,
    tables: Vec<ContextItem>,
    files: Vec<ContextItem>,
    loading_tables: bool,
    loading_files: bool,
    active_index: usize,
}

impl ContextPickerState {
    pub fn new() -> Self {
        Self::default()
    }

    crate::state_macros::getters! {
        pub view: PickerView;
        pub recent: &[ContextItem] => borrow;
        pub tables: &[ContextItem] => borrow;
        pub files: &[ContextItem] => borrow;
        pub loading_tables: bool;
        pub loading_files: bool;
        pub active_index: usize;
    }

    pub fn set_recent(&mut self, recent: Vec<ContextItem>) {
        self.recent = recent;
    }

    pub fn set_tables(&mut self, tables: Vec<ContextItem>) {
        self.tables = tables;
        self.loading_tables = false;
    }

    pub fn set_files(&mut self, files: Vec<ContextItem>) {
        self.files = files;
        self.loading_files = false;
    }

    pub fn set_loading_tables(&mut self, loading: bool) {
        self.loading_tables = loading;
    }

    pub fn set_loading_files(&mut self, loading: bool) {
        self.loading_files = loading;
    }

    pub fn set_view(&mut self, view: PickerView) {
        self.view = view;
        self.active_index = 0;
    }

    pub fn rows(&self, query: &str, show_tables_category: bool) -> Vec<PickerRow> {
        match self.view {
            PickerView::Tables => filter_rows(&self.tables, query),
            PickerView::Files => filter_rows(&self.files, query),
            PickerView::Root => {
                let mut result = Vec::new();
                if show_tables_category {
                    result.push(PickerRow::Category {
                        id: PickerCategory::Tables,
                        label: t("context.tables").to_owned(),
                    });
                }
                result.push(PickerRow::Category {
                    id: PickerCategory::Files,
                    label: t("context.files").to_owned(),
                });
                let recent_rows: Vec<ContextItem> = if query.is_empty() {
                    self.recent.clone()
                } else {
                    self.recent
                        .iter()
                        .filter(|item| matches_query(item, query))
                        .cloned()
                        .collect()
                };
                if !recent_rows.is_empty() {
                    result.push(PickerRow::Section {
                        label: t("context.recent").to_owned(),
                    });
                    result.extend(recent_rows.into_iter().map(PickerRow::Item));
                }
                result
            }
        }
    }

    pub fn clamp_active(&mut self, rows_len: usize) {
        self.active_index = self.active_index.min(rows_len.saturating_sub(1));
    }

    pub fn reset_active_index(&mut self) {
        self.active_index = 0;
    }

    pub fn push_recent(&mut self, item: ContextItem) {
        self.recent
            .retain(|existing| !(existing.kind == item.kind && existing.id == item.id));
        self.recent.insert(0, item);
        self.recent.truncate(MAX_RECENT);
    }

    pub fn handle_key(&mut self, event: &KeyEvent, rows: &[PickerRow]) -> PickerKeyOutcome {
        match &event.key {
            Key::Down => {
                self.active_index = (self.active_index + 1).min(rows.len().saturating_sub(1));
                PickerKeyOutcome::Consumed
            }
            Key::Up => {
                self.active_index = self.active_index.saturating_sub(1);
                PickerKeyOutcome::Consumed
            }
            Key::Enter => match rows.get(self.active_index) {
                None => PickerKeyOutcome::Consumed,
                Some(PickerRow::Category { id, .. }) => {
                    self.set_view(id.view());
                    PickerKeyOutcome::Consumed
                }
                Some(PickerRow::Section { .. }) => PickerKeyOutcome::Consumed,
                Some(PickerRow::Item(item)) => {
                    let item = item.clone();
                    self.push_recent(item.clone());
                    PickerKeyOutcome::Selected(item)
                }
            },
            Key::Escape => {
                if self.view != PickerView::Root {
                    self.set_view(PickerView::Root);
                    PickerKeyOutcome::Consumed
                } else {
                    PickerKeyOutcome::Close
                }
            }
            _ => PickerKeyOutcome::Ignored,
        }
    }
}

fn filter_rows(items: &[ContextItem], query: &str) -> Vec<PickerRow> {
    let list: Vec<ContextItem> = if query.is_empty() {
        items.to_vec()
    } else {
        items
            .iter()
            .filter(|item| matches_query(item, query))
            .cloned()
            .collect()
    };
    list.into_iter().map(PickerRow::Item).collect()
}

pub struct ContextPicker<'a, S: 'static> {
    state: &'a ContextPickerState,
    query: String,
    position: PickerPosition,
    db_session: Option<&'a str>,
    show_tables: Option<bool>,
    state_access: Option<Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut ContextPickerState>>,
    on_select: Option<Rc<dyn Fn(&mut S, ContextItem) + 'static>>,
    on_select_tx: Option<Rc<dyn Fn(&mut S, ContextItem, &mut rune::Tx) + 'static>>,
    on_close: Option<Rc<dyn Fn(&mut S) + 'static>>,
}

impl<'a, S: 'static> ContextPicker<'a, S> {
    pub fn new(state: &'a ContextPickerState) -> Self {
        Self {
            state,
            query: String::new(),
            position: PickerPosition::Above,
            db_session: None,
            show_tables: None,
            state_access: None,
            on_select: None,
            on_select_tx: None,
            on_close: None,
        }
    }

    crate::ui::setters! {
        pub query: impl Into<String> => Into::into;
        pub position: PickerPosition;
        pub db_session: Option<&'a str>;
        pub show_tables: bool => Some;
    }

    pub fn state_access(
        mut self,
        access: impl for<'b> Fn(&'b mut S) -> &'b mut ContextPickerState + Clone + 'static,
    ) -> Self {
        self.state_access = Some(Rc::new(access));
        self
    }

    crate::ui::callbacks! {
        on_select(&mut S, ContextItem);
        on_select_tx(&mut S, ContextItem, &mut rune::Tx);
        on_close(&mut S);
    }

    fn loading(&self) -> bool {
        let needs_tables = self.state.view() == PickerView::Tables
            && self.show_tables.unwrap_or(self.db_session.is_some());
        let needs_files = self.state.view() == PickerView::Files;
        (needs_tables && self.state.loading_tables()) || (needs_files && self.state.loading_files())
    }

    fn empty_label(&self) -> &'static str {
        if self.state.view() == PickerView::Tables {
            t("context.noTables")
        } else if !self.query.is_empty() {
            t("context.noResults")
        } else {
            t("context.noFiles")
        }
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let show_tables = self.show_tables.unwrap_or(self.db_session.is_some());
        let rows = self.state.rows(&self.query, show_tables);
        let active = self.state.active_index().min(rows.len().saturating_sub(1));

        let mut root = col()
            .key("context-picker")
            .w(W)
            .max_h(MAX_H)
            .scroll(ScrollSpec::default())
            .framed(k, k.radius.lg, k.c.layer_01);

        root.push_if(self.state.view() != PickerView::Root, || self.back_row(&k));

        if self.loading() {
            root = root.child(self.loading_row(dark, &k));
        } else if rows.is_empty() {
            root = root.child(self.empty_row(&k));
        } else {
            for (index, row) in rows.iter().enumerate() {
                root = root.child(self.render_row(index, row, active, &rows, &k));
            }
        }
        root
    }

    fn back_row(&self, k: &rune_kit::Kit) -> El {
        let mut back = row()
            .role("button")
            .key("context-picker-back")
            .w_full()
            .items_center()
            .gap(6.0)
            .px(12.0)
            .py(6.0)
            .hover(k.c.layer_02)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .child(
                icon(&ICON_CHEVRON_LEFT, ICON_PT)
                    .key("context-picker-back-icon")
                    .color(k.c.text_muted)
                    .a11y_hidden(),
            )
            .child(
                typography::caption(k, t("context.back"))
                    .key("context-picker-back-label")
                    .truncate(),
            );
        if let Some(access) = self.state_access.clone() {
            back = back.focusable(true).on_press(move |s: &mut S| {
                access(s).set_view(PickerView::Root);
            });
        }
        back
    }

    fn loading_row(&self, dark: bool, k: &rune_kit::Kit) -> El {
        crate::ui::layout::control_group("context-picker-loading", 8.0)
            .px(12.0)
            .py(12.0)
            .child(
                Spinner::new("context-picker-loading-spinner")
                    .size(SpinnerSize::Md)
                    .tone(SpinnerTone::Muted)
                    .label(t("common.loading"))
                    .build(dark),
            )
            .child(
                typography::faint_caption(k, t("common.loading"))
                    .key("context-picker-loading-label"),
            )
    }

    fn empty_row(&self, k: &rune_kit::Kit) -> El {
        crate::ui::layout::full_column("context-picker-empty")
            .px(12.0)
            .py(12.0)
            .child(
                typography::faint_caption(k, self.empty_label()).key("context-picker-empty-label"),
            )
    }

    fn render_row(
        &self,
        index: usize,
        row: &PickerRow,
        active: usize,
        rows: &[PickerRow],
        k: &rune_kit::Kit,
    ) -> El {
        match row {
            PickerRow::Category { id, label } => {
                self.category_row(index, *id, label, index == active, rows, k)
            }
            PickerRow::Section { label } => self.section_row(label, k),
            PickerRow::Item(item) => self.item_row(index, item, index == active, rows, k),
        }
    }

    fn category_row(
        &self,
        _index: usize,
        id: PickerCategory,
        label: &str,
        active: bool,
        rows: &[PickerRow],
        k: &rune_kit::Kit,
    ) -> El {
        let source = match id {
            PickerCategory::Tables => &ICON_TABLE,
            PickerCategory::Files => &ICON_FOLDER,
        };
        let mut el = row()
            .role("button")
            .key(format!("context-cat-{}", id.as_str()))
            .w_full()
            .items_center()
            .gap(8.0)
            .px(12.0)
            .py(6.0)
            .fill(if active {
                k.alpha(k.c.bg_accent, 0.15)
            } else {
                rune::Color::TRANSPARENT
            })
            .hover(k.c.layer_02)
            .child(
                icon(source, ICON_PT)
                    .key(format!("context-cat-{}-icon", id.as_str()))
                    .color(if active {
                        k.c.text_accent
                    } else {
                        k.c.text_muted
                    })
                    .a11y_hidden(),
            )
            .child(
                text(label.to_owned())
                    .key(format!("context-cat-{}-label", id.as_str()))
                    .font(k.ty.text_xsmall)
                    .color(if active {
                        k.c.text_accent
                    } else {
                        k.c.text_muted
                    })
                    .truncate(),
            );
        if let Some(access) = self.state_access.clone() {
            let rows_snapshot = rows.to_vec();
            el = el
                .focusable(true)
                .focus_selected(active)
                .on_press(move |s: &mut S| {
                    access(s).set_view(id.view());
                })
                .on_key(self.key_router(rows_snapshot));
        }
        el
    }

    fn section_row(&self, label: &str, k: &rune_kit::Kit) -> El {
        crate::ui::layout::full_row(format!("context-section-{label}"))
            .px(12.0)
            .pb(2.0)
            .pt(8.0)
            .child(
                k.faint_text(label.to_owned(), k.ty.text_xsmall_medium)
                    .key(format!("context-section-{label}-label"))
                    .truncate(),
            )
    }

    fn item_row(
        &self,
        _index: usize,
        item: &ContextItem,
        active: bool,
        rows: &[PickerRow],
        k: &rune_kit::Kit,
    ) -> El {
        let key = format!("context-item-{:?}:{}", item.kind, item.id);
        let mut el = row()
            .role("button")
            .key(key.clone())
            .w_full()
            .items_center()
            .gap(8.0)
            .px(12.0)
            .py(6.0)
            .fill(if active {
                k.alpha(k.c.bg_accent, 0.15)
            } else {
                rune::Color::TRANSPARENT
            })
            .hover(k.c.layer_02)
            .child(
                icon(item_icon(item), ICON_PT)
                    .key(format!("{key}-icon"))
                    .color(if active {
                        k.c.text_accent
                    } else {
                        k.c.text_muted
                    })
                    .a11y_hidden(),
            )
            .child(
                text(item.name.clone())
                    .key(format!("{key}-name"))
                    .font(k.ty.text_xsmall)
                    .color(if active {
                        k.c.text_accent
                    } else {
                        k.c.text_muted
                    })
                    .truncate(),
            );
        if let Some(access) = self.state_access.clone() {
            let picked = item.clone();
            let on_select = self.on_select.clone();
            let on_select_tx = self.on_select_tx.clone();
            let rows_snapshot = rows.to_vec();
            el = el
                .focusable(true)
                .focus_selected(active)
                .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                    access(s).push_recent(picked.clone());
                    if let Some(on_select_tx) = &on_select_tx {
                        on_select_tx(s, picked.clone(), tx);
                    } else if let Some(on_select) = &on_select {
                        on_select(s, picked.clone());
                    }
                })
                .on_key(self.key_router(rows_snapshot));
        }
        el
    }

    fn key_router(
        &self,
        rows: Vec<PickerRow>,
    ) -> impl Fn(&mut S, &KeyEvent, &mut rune::Tx) -> bool + 'static {
        let access = self.state_access.clone();
        let on_select = self.on_select.clone();
        let on_select_tx = self.on_select_tx.clone();
        let on_close = self.on_close.clone();
        move |s: &mut S, event: &KeyEvent, _tx: &mut rune::Tx| {
            let Some(access) = &access else {
                return false;
            };
            let outcome = access(s).handle_key(event, &rows);
            match outcome {
                PickerKeyOutcome::Ignored => false,
                PickerKeyOutcome::Consumed => true,
                PickerKeyOutcome::Selected(item) => {
                    if let Some(on_select_tx) = &on_select_tx {
                        on_select_tx(s, item, _tx);
                    } else if let Some(on_select) = &on_select {
                        on_select(s, item);
                    }
                    true
                }
                PickerKeyOutcome::Close => {
                    if let Some(on_close) = &on_close {
                        on_close(s);
                    }
                    true
                }
            }
        }
    }
}
