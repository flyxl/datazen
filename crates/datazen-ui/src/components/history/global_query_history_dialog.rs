
use crate::ui::prelude::*;
use std::rc::Rc;

use rune::TextEdit;
use rune_kit::{IconButton, IconButtonVariant};

use crate::components::history::history_filter_bar::HistoryStatus;
use crate::components::history::{
    HistoryConnectionOption, HistoryEntryAction, HistoryEntryCard, HistoryFilterBar,
    HistoryFilterOpen, HistoryQueryState, HistoryRange, HistorySort,
};
use crate::icons::{ICON_CHEVRON_LEFT, ICON_CHEVRON_RIGHT, ICON_CLOCK, ICON_TRASH, ICON_X};
use crate::ui::banner::Banner;
use crate::ui::dialog::Dialog;

pub use datazen_ui_api::GlobalQueryHistoryEntry as GlobalHistoryEntry;

#[derive(Clone, Debug)]
pub struct HistoryPageVm {
    pub entries: Vec<GlobalHistoryEntry>,
    pub total: usize,
    pub page: usize,
    pub page_size: usize,
}

impl Default for HistoryPageVm {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            total: 0,
            page: 0,
            page_size: 200,
        }
    }
}

crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug)]
    pub struct GlobalHistoryVm {
        pub open: bool,
        pub open_epoch: u64,
        pub query: HistoryQueryState = HistoryQueryState::default(),
        pub page: HistoryPageVm = HistoryPageVm::default(),
        pub loading: bool,
        pub error: Option<String>,
        pub error_key: Option<&'static str>,
        pub selected: Vec<String>,
        pub copied_id: Option<String>,
        pub notice: Option<String>,
        pub exported_count: Option<usize>,
        pub notice_key: Option<&'static str>,
        pub confirm_clear: bool,
        pub filter_open: HistoryFilterOpen = HistoryFilterOpen::None,
        pub connections: Vec<HistoryConnectionOption>,
        pub can_open: bool,
    }
}

pub struct GlobalQueryHistoryDialog<'a, S: 'static> {
    key: &'a str,
    vm: &'a GlobalHistoryVm,
    search_edit: &'a TextEdit,
    focused_enter_close: bool,
    export: Option<Rc<dyn Fn(&mut S, &mut Tx)>>,
    export_busy: bool,
    read_only: bool,
    compact_connections_panel: bool,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for GlobalQueryHistoryDialog<'_, S> {
        on_close(&mut S);
        on_select_query(&mut S, String);
        on_query(&mut S, HistoryQueryState);
        on_filter_open(&mut S, HistoryFilterOpen);
        on_toggle_select(&mut S, String);
        on_toggle_all(&mut S);
        on_action(&mut S, HistoryEntryAction, String);
        on_copy(&mut S, String, &mut Tx);
        on_clear(&mut S);
        on_confirm_clear_tx(&mut S, &mut Tx);
        on_cancel_clear_tx(&mut S, &mut Tx);
        on_dismiss_notice(&mut S);
        on_page_change(&mut S, usize);
        on_search_edit<'b>(&'b mut S) -> &'b mut TextEdit;
    }
}

impl<'a, S: 'static> GlobalQueryHistoryDialog<'a, S> {
    pub fn new(key: &'a str, vm: &'a GlobalHistoryVm, search_edit: &'a TextEdit) -> Self {
        Self {
            callbacks: Callbacks::default(),
            key,
            vm,
            search_edit,
            focused_enter_close: false,
            export: None,
            export_busy: false,
            read_only: false,
            compact_connections_panel: false,
        }
    }

    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    pub(crate) fn compact_connections_panel(mut self) -> Self {
        self.compact_connections_panel = true;
        self
    }

    pub(crate) fn close_on_focused_enter(mut self) -> Self {
        self.focused_enter_close = true;
        self
    }

    pub fn on_export(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_export_tx(false, move |s, _| f(s))
    }

    pub fn on_export_tx(mut self, busy: bool, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.export = Some(Rc::new(f));
        self.export_busy = busy;
        self
    }

    pub fn on_confirm_clear(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_confirm_clear_tx(move |s, _| f(s))
    }

    pub fn on_cancel_clear(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_cancel_clear_tx(move |s, _| f(s))
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        if !self.vm.open {
            return;
        }
        let k = kit(dark);

        let mut overlay = Vec::new();
        let filter_bar = self.filter_bar(dark, &mut overlay);

        let key = self.key;
        let mut dialog = Dialog::new(key, t("query.historyTitle"))
            .open_at(self.vm.open_epoch)
            .width(768.0)
            .fill_height()
            .max_height(if self.compact_connections_panel {
                511.0
            } else {
                720.0
            })
            .header_pad((20.0, 14.0))
            .body_pad((20.0, 16.0))
            .footer_pad((16.0, 8.0))
            .footer_height(48.0)
            .child(filter_bar);

        if let Some(notice) = self.vm.notice_key.map(t).or(self.vm.notice.as_deref()) {
            dialog = dialog.child(self.notice_bar(k, notice));
        } else if let Some(count) = self.vm.exported_count {
            let message = t("query.historyExported").replace("{count}", &count.to_string());
            dialog = dialog.child(self.notice_bar(k, &message));
        }
        if let Some((shown, total)) = truncation(&self.vm.page) {
            dialog = dialog.child(self.truncation_bar(k, shown, total));
        }
        if !self.read_only || self.export.is_some() {
            dialog = dialog.child(self.selection_bar(dark));
        } else if self.callbacks.on_clear.is_some() || self.vm.confirm_clear {
            dialog = dialog.child(row().w_full().justify_end().child(self.clear_controls(k)));
        }
        dialog = dialog.child(self.entry_list(dark));
        if !self.read_only || self.callbacks.on_page_change.is_some() {
            dialog = dialog.footer(self.pagination(k));
        }

        match self.callbacks.on_close.clone() {
            Some(close) if self.focused_enter_close => {
                dialog = dialog.on_close_tx_with_focused_enter(move |s: &mut S, _| close(s));
            }
            Some(close) => dialog = dialog.on_close(move |s: &mut S| close(s)),
            None => dialog = dialog.on_close(|_: &mut S| {}),
        }

        dialog.build(k, layer);
        layer.extend(overlay);
    }

    fn filter_bar(&self, dark: bool, layer: &mut Vec<El>) -> El {
        let mut bar = HistoryFilterBar::<S>::new(self.vm.query.clone(), self.search_edit)
            .connections(self.vm.connections.clone())
            .open(self.vm.filter_open);

        if let Some(edit) = self.callbacks.on_search_edit.clone() {
            bar = bar.on_search_edit(move |s: &mut S| edit(s));
        }

        if let Some(query) = self.callbacks.on_query.clone() {
            {
                let (q, cb) = (self.vm.query.clone(), query.clone());
                bar = bar.on_set_connection(move |s: &mut S, id| {
                    let mut next = q.clone();
                    next.connection_id = id;
                    next.database.clear();
                    next.schema.clear();
                    cb(s, next);
                });
            }
            {
                let (q, cb) = (self.vm.query.clone(), query.clone());
                bar = bar.on_set_database(move |s: &mut S, db| {
                    let mut next = q.clone();
                    next.database = db;
                    cb(s, next);
                });
            }
            {
                let (q, cb) = (self.vm.query.clone(), query.clone());
                bar = bar.on_set_schema(move |s: &mut S, schema| {
                    let mut next = q.clone();
                    next.schema = schema;
                    cb(s, next);
                });
            }
            {
                let (q, cb) = (self.vm.query.clone(), query.clone());
                bar = bar.on_set_status(move |s: &mut S, status: HistoryStatus| {
                    let mut next = q.clone();
                    next.status = status;
                    cb(s, next);
                });
            }
            {
                let (q, cb) = (self.vm.query.clone(), query.clone());
                bar = bar.on_set_range(move |s: &mut S, range: HistoryRange| {
                    let mut next = q.clone();
                    next.range = range;
                    cb(s, next);
                });
            }
            {
                let (q, cb) = (self.vm.query.clone(), query.clone());
                bar = bar.on_set_sort(move |s: &mut S, sort: HistorySort| {
                    let mut next = q.clone();
                    next.sort = sort;
                    cb(s, next);
                });
            }
            bar = bar.on_reset(move |s: &mut S| query(s, HistoryQueryState::default()));
        }

        if let Some(open) = self.callbacks.on_filter_open.clone() {
            let close = open.clone();
            bar = bar.on_toggle_open(move |s: &mut S, which| open(s, which));
            bar = bar.on_close(move |s: &mut S| close(s, HistoryFilterOpen::None));
        } else {
            bar = bar
                .on_toggle_open(|_: &mut S, _: HistoryFilterOpen| {})
                .on_close(|_: &mut S| {});
        }

        bar.build(dark, layer)
    }

    fn notice_bar(&self, k: &Kit, notice: &str) -> El {
        let key = self.key;
        let dismiss = IconButton::new(&ICON_X)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .label(t("common.close"))
            .build_keyed(k, format!("{key}-notice-dismiss"))
            .on_optional_press(&self.callbacks.on_dismiss_notice);
        row()
            .key(format!("{key}-notice"))
            .role(match self.vm.notice_key {
                Some(
                    "query.historyOpenConnectionUnavailable" | "query.historyOpenTargetUnsupported",
                ) => "alert",
                _ => "status",
            })
            .w_full()
            .items_center()
            .justify_between()
            .gap(8.0)
            .radius(4.0)
            .fill(k.alpha(k.c.bg_accent, 0.1))
            .px(8.0)
            .py(4.0)
            .child(typography::accent_caption(k, notice.to_owned()).min_w(0.0))
            .child(dismiss)
    }

    fn truncation_bar(&self, k: &Kit, shown: usize, total: usize) -> El {
        let label = t("query.historyShowingOf")
            .replace("{shown}", &shown.to_string())
            .replace("{total}", &total.to_string());
        layout::full_row(format!("{}-truncation", self.key))
            .radius(4.0)
            .fill(k.c.layer_01)
            .px(8.0)
            .py(4.0)
            .child(typography::caption(k, label))
    }

    fn selection_bar(&self, dark: bool) -> El {
        let k = kit(dark);
        let key = self.key;
        let selected_count = visible_entries(self.vm)
            .filter(|row| self.vm.selected.iter().any(|id| id == &row.record.id))
            .count();

        let select_all = button::small(t("query.historySelectAll"), ButtonVariant::Ghost)
            .on_optional_press(&self.callbacks.on_toggle_all);

        let export_label = if selected_count > 0 {
            t("query.historyExportSelected").replace("{count}", &selected_count.to_string())
        } else {
            t("query.historyExport").to_owned()
        };
        let mut export = button::small(export_label, ButtonVariant::Ghost)
            .disabled(selected_count == 0 || self.export_busy)
            .help(t("query.historyExport"));
        if let Some(handler) = self.export.clone() {
            export = export.on_press(move |s: &mut S, tx: &mut rune::Tx| handler(s, tx));
        }

        layout::flexible_row(format!("{key}-selection-bar"))
            .items_center()
            .gap(8.0)
            .child(select_all.build_keyed(k, format!("{key}-select-all")))
            .child(export.build_keyed(k, format!("{key}-export")))
            .child(
                row().flex_width().justify_end().children(
                    (!self.read_only || self.callbacks.on_clear.is_some() || self.vm.confirm_clear)
                        .then(|| self.clear_controls(k)),
                ),
            )
    }

    fn clear_controls(&self, k: &Kit) -> El {
        let key = self.key;
        if self.vm.confirm_clear {
            let mut confirm = button::small(t("query.historyConfirm"), ButtonVariant::Danger)
                .disabled(self.callbacks.on_confirm_clear_tx.is_none());
            if let Some(handler) = self.callbacks.on_confirm_clear_tx.clone() {
                confirm = confirm.on_press(move |s: &mut S, tx: &mut rune::Tx| handler(s, tx));
            }
            let mut cancel = button::small(t("query.historyCancel"), ButtonVariant::Ghost);
            if let Some(handler) = self.callbacks.on_cancel_clear_tx.clone() {
                cancel = cancel.on_press(move |s: &mut S, tx: &mut rune::Tx| handler(s, tx));
            }
            layout::control_group(format!("{key}-clear-confirm-row"), 4.0)
                .child(
                    typography::error_caption(k, t("query.historyClearConfirm"))
                        .key(format!("{key}-clear-confirm-text")),
                )
                .child(confirm.build_keyed(k, format!("{key}-clear-confirm")))
                .child(cancel.build_keyed(k, format!("{key}-clear-cancel")))
        } else {
            let clear = button::small(t("query.historyClear"), ButtonVariant::Ghost)
                .icon(&ICON_TRASH)
                .help(t("query.historyClearTitle"))
                .on_optional_press(&self.callbacks.on_clear);
            clear.build_keyed(k, format!("{key}-clear"))
        }
    }

    fn entry_list(&self, dark: bool) -> El {
        let k = kit(dark);
        let key = self.key;
        let mut visible = visible_entries(self.vm).peekable();

        let mut list = layout::flexible_stack(format!("{key}-list"), 8.0)
            .max_h(360.0)
            .scroll(rune::ScrollSpec::default());

        if let Some(error) = self.vm.error_key.map(t).or(self.vm.error.as_deref()) {
            let message = if error.is_empty() {
                t("common.error").to_owned()
            } else {
                error.to_owned()
            };
            return layout::full_column(format!("{key}-list"))
                .children(Banner::new(format!("{key}-error"), message).build(k));
        }

        if self.vm.loading && visible.peek().is_none() {
            return layout::full_column(format!("{key}-list"))
                .h(192.0)
                .center()
                .child(
                    typography::secondary(k, t("query.historyLoading"))
                        .key(format!("{key}-loading")),
                );
        }

        if visible.peek().is_none() {
            let no_history = self.vm.page.total == 0 && self.vm.page.entries.is_empty();
            let message = if no_history {
                t("query.noHistory")
            } else {
                t("query.noHistoryMatch")
            };
            return layout::full_column(format!("{key}-list"))
                .h(192.0)
                .center()
                .child(
                    col()
                        .key(format!("{key}-empty"))
                        .items_center()
                        .gap(8.0)
                        .child(
                            icon(&ICON_CLOCK, 32.0)
                                .key(format!("{key}-empty-icon"))
                                .color(k.c.text_faint),
                        )
                        .child(typography::secondary(k, message).key(format!("{key}-empty-text"))),
                );
        }

        let names = connection_names(&self.vm.connections);
        for row in visible {
            let id = &row.record.id;
            let name = names
                .get(row.connection_id.as_str())
                .copied()
                .unwrap_or(row.connection_id.as_str());
            let mut card = HistoryEntryCard::<S>::borrowed(row, name)
                .selected(self.vm.selected.iter().any(|selected| selected == id))
                .copied(self.vm.copied_id.as_deref() == Some(id.as_str()))
                .can_open(self.vm.can_open || self.callbacks.on_select_query.is_some());
            if self.read_only {
                card = card.read_only();
            }
            if let Some(toggle) = self.callbacks.on_toggle_select.clone() {
                card = card.on_toggle_select(move |s: &mut S, clicked| toggle(s, clicked));
            }
            let forwarded_action = self.callbacks.on_action.clone();
            let open_action = self.callbacks.on_select_query.clone();
            if forwarded_action.is_some() || open_action.is_some() {
                card = card.on_action(move |s: &mut S, action_kind, action_id| {
                    if action_kind == HistoryEntryAction::Open {
                        if let Some(open) = &open_action {
                            open(s, action_id);
                            return;
                        }
                    }
                    if let Some(action) = &forwarded_action {
                        action(s, action_kind, action_id);
                    }
                });
            }
            if let Some(copy) = self.callbacks.on_copy.clone() {
                card = card.on_copy(move |s: &mut S, copied_id, tx| copy(s, copied_id, tx));
            }
            list = list.child(card.build(dark));
        }
        list
    }

    fn pagination(&self, k: &Kit) -> El {
        let key = self.key;
        let page = &self.vm.page;
        let page_size = page.page_size.max(1);
        let total_pages = (page.total + page_size - 1) / page_size.max(1);
        let total_pages = total_pages.max(1);
        let current = page.page.min(total_pages.saturating_sub(1));
        let label = t("pagination.pageOnly").replace("{page}", &(current + 1).to_string());

        let mut prev = button::small(t("pagination.prev"), ButtonVariant::Neutral)
            .icon(&ICON_CHEVRON_LEFT)
            .disabled(self.vm.loading || current == 0);
        if let Some(change) = self.callbacks.on_page_change.clone() {
            prev = prev.on_press(move |s: &mut S| change(s, current.saturating_sub(1)));
        }
        let mut next = button::small(t("pagination.next"), ButtonVariant::Neutral)
            .icon(&ICON_CHEVRON_RIGHT)
            .disabled(self.vm.loading || current + 1 >= total_pages);
        if let Some(change) = self.callbacks.on_page_change.clone() {
            next = next.on_press(move |s: &mut S| change(s, current + 1));
        }

        row()
            .key(format!("{key}-pagination"))
            .flex_width()
            .items_center()
            .justify_between()
            .gap(8.0)
            .child(typography::caption(k, label).key(format!("{key}-page-label")))
            .child(
                row()
                    .gap(8.0)
                    .center_y()
                    .child(prev.build_keyed(k, format!("{key}-page-prev")))
                    .child(next.build_keyed(k, format!("{key}-page-next"))),
            )
    }
}

pub(crate) fn visible_entries(vm: &GlobalHistoryVm) -> impl Iterator<Item = &GlobalHistoryEntry> {
    visible_rows(&vm.page.entries, vm.query.status)
}

pub(crate) fn visible_rows(
    entries: &[GlobalHistoryEntry],
    status: HistoryStatus,
) -> impl Iterator<Item = &GlobalHistoryEntry> {
    entries
        .iter()
        .filter(move |row| super::history_query::status_matches(status, || row.record.success))
}

fn truncation(page: &HistoryPageVm) -> Option<(usize, usize)> {
    super::history_query::truncation_notice(page.entries.len(), page.total)
}

fn connection_names(options: &[HistoryConnectionOption]) -> std::collections::HashMap<&str, &str> {
    options
        .iter()
        .map(|option| (option.id.as_str(), option.name.as_str()))
        .collect()
}
