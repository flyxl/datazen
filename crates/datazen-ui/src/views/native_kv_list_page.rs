//! List-only browsing for the selected key. Later pages are never edit inputs.
use super::{collection_preview, control, AppState, KvWorkbench};
use datazen_ui_api::native_kv::{
    KvCollectionPreview, KvListPage, KvRead, KvReadKind, KvReply, KV_LIST_PAGE_SIZE,
};
use rune::{col, row, text, tok, El};

#[derive(Default)]
pub(super) struct State {
    pending: Option<KvRead>,
    current: Option<(usize, KvCollectionPreview, bool)>,
    error: Option<String>,
}

impl State {
    pub(super) fn cancel(&mut self) {
        self.pending = None;
    }

    pub(super) fn browse_only(&self) -> bool {
        self.pending.is_some() || self.current.is_some()
    }

    fn location(&self, first_has_next: bool) -> (usize, bool) {
        self.current
            .as_ref()
            .map_or((0, first_has_next), |(offset, _, next)| (*offset, *next))
    }
}

impl KvWorkbench {
    pub(super) fn receive_list_page(&mut self, request: KvRead, result: Result<KvReply, String>) {
        let KvReadKind::ListPage { ref key, offset } = request.kind else {
            return;
        };
        if self.pane.list_pager.pending.as_ref() != Some(&request) {
            return;
        }
        self.pane.list_pager.cancel();
        if request.db_index != self.pane.db_index
            || self.selected.as_ref() != Some(key)
            || self.overview_visible
            || self.slowlog_visible
            || self.tools.open
            || self.detail_request.is_some()
        {
            return;
        }
        let pager = &mut self.pane.list_pager;
        match result {
            Ok(KvReply::ListPage(KvListPage {
                offset: returned,
                rows,
                has_next,
            })) if returned == offset => {
                pager.current = Some((offset, KvCollectionPreview::List(rows), has_next));
            }
            Err(error) => pager.error = Some(error),
            _ => pager.error = Some("Unexpected list page response.".into()),
        }
    }
}

impl AppState {
    fn kv_browse_list(
        &mut self,
        owner: &(&str, u32),
        key: Option<&str>,
        epoch: u64,
        expected: usize,
        next: bool,
    ) {
        if self.connect_loading.is_some() {
            return;
        }
        let Some(vm) = self.native_kv.as_mut() else {
            return;
        };
        if vm.tab_owner() != *owner
            || vm.selected.as_deref() != key
            || vm.string_view_epoch != epoch
        {
            return;
        }
        let Some(detail) = vm.detail.as_ref() else {
            return;
        };
        if !matches!(
            detail.collection_preview.as_ref(),
            Some(KvCollectionPreview::List(_))
        ) || vm.detail_request.is_some()
            || vm.overview_visible
            || vm.slowlog_visible
            || vm.tools.open
            || vm.pane.list_pager.pending.is_some()
            || vm.pane.db_index.is_none()
        {
            return;
        }
        let (offset, has_next) = vm.pane.list_pager.location(detail.list_has_next);
        if offset != expected || !vm.can_change_view() {
            return;
        }
        let Some(key) = vm.selected.clone() else {
            return;
        };
        let target = if next && has_next {
            offset.checked_add(KV_LIST_PAGE_SIZE)
        } else if !next {
            offset.checked_sub(KV_LIST_PAGE_SIZE)
        } else {
            None
        };
        let Some(target) = target else { return };
        vm.draft = None;
        vm.edit_notice = None;
        let request = if target == 0 {
            vm.select(key)
        } else {
            let request = vm.request(KvReadKind::ListPage {
                key,
                offset: target,
            });
            vm.pane.list_pager.error = None;
            vm.pane.list_pager.pending = Some(request.clone());
            request
        };
        self.dispatch_kv(request);
    }
}

pub(super) fn view(
    vm: &KvWorkbench,
    first: &KvCollectionPreview,
    first_has_next: bool,
    theme: tok::Theme,
    dark: bool,
) -> El {
    let pager = &vm.pane.list_pager;
    let (offset, has_next) = pager.location(first_has_next);
    let preview = pager
        .current
        .as_ref()
        .map_or(first, |(_, preview, _)| preview);
    let pending = pager.pending.is_some();
    let disabled = pending
        || vm.edit_request.is_some()
        || vm
            .draft
            .as_ref()
            .is_some_and(|draft| draft.value.text != draft.original);
    let button = |next: bool, enabled: bool| {
        let (key, label) = if next {
            ("native-kv-list-next", "Next")
        } else {
            ("native-kv-list-prev", "Prev")
        };
        let b = control(key, label, theme);
        if enabled {
            let (id, session) = vm.tab_owner();
            let id = id.to_owned();
            let selected = vm.selected.clone();
            let epoch = vm.string_view_epoch;
            b.on_press(move |s: &mut AppState| {
                s.kv_browse_list(&(&id, session), selected.as_deref(), epoch, offset, next)
            })
        } else {
            b.disabled(true).focusable(false)
        }
    };
    let kit = crate::ui::kit::kit(dark);
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(collection_preview::view(preview, dark))
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(6.0)
                .center_y()
                .flex_wrap()
                .child(button(false, !disabled && offset > 0))
                .child(
                    text(format!("Page {}", offset / KV_LIST_PAGE_SIZE + 1))
                        .key("native-kv-list-page-number")
                        .color(kit.c.text_muted),
                )
                .child(button(true, !disabled && has_next)),
        );
    if pending {
        body = body.child(
            text("Loading list page…")
                .key("native-kv-list-page-loading")
                .role("status")
                .color(kit.c.text_muted),
        );
    }
    if let Some(error) = &pager.error {
        body = body.child(
            text(error.clone())
                .key("native-kv-list-page-error")
                .role("status")
                .wrap()
                .color(kit.c.text_base),
        );
    }
    body
}
