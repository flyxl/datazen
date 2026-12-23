//! Groups are explicitly requested, never inferred from the Entries preview.
use super::{control, AppState, KvRead, KvReadKind, KvReply, KvWorkbench};
use datazen_ui_api::native_kv::{KvCollectionPreview, KvStreamGroup};
use rune::{col, row, text, tok, El};

#[derive(Default)]
pub(super) struct State {
    selection: u64,
    visible: bool,
    pending: Option<KvRead>,
    result: Option<Result<Vec<KvStreamGroup>, String>>,
}
impl State {
    pub(super) fn new(selection: u64) -> Self {
        Self {
            selection,
            ..Self::default()
        }
    }
    pub(super) fn cancel(&mut self) {
        self.visible = false;
        self.pending = None;
        self.result = None;
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Route {
    connection: String,
    generation: u32,
    db: u32,
    selection: u64,
    epoch: u64,
    key: String,
}

impl Route {
    fn current(vm: &KvWorkbench) -> Option<Self> {
        if !vm.lease_confirmed
            || vm.overview_visible
            || vm.tools.open
            || vm.slowlog_visible
            || vm.detail_request.is_some()
            || !matches!(
                vm.detail.as_ref()?.collection_preview.as_ref()?,
                KvCollectionPreview::Stream(_)
            )
        {
            return None;
        }
        Some(Self {
            connection: vm.connection_id.clone(),
            generation: vm.session_generation,
            db: vm.db_index?,
            selection: vm.groups.selection,
            epoch: vm.tool_view_epoch,
            key: vm.selected.clone()?,
        })
    }
    fn activate(&self, vm: &mut KvWorkbench, groups: bool) -> Option<KvRead> {
        if Self::current(vm).as_ref() != Some(self) {
            return None;
        }
        if !groups {
            vm.groups.cancel();
            return None;
        }
        if vm.groups.pending.is_some() {
            return None;
        }
        vm.groups.visible = true;
        vm.groups.result = None;
        let req = vm.request(KvReadKind::StreamGroups {
            key: self.key.clone(),
        });
        vm.groups.pending = Some(req.clone());
        Some(req)
    }
}
pub(super) fn receive(vm: &mut KvWorkbench, req: KvRead, reply: Result<KvReply, String>) {
    if vm.groups.pending.as_ref() != Some(&req) || !vm.groups.visible {
        return;
    }
    let Some(route) = Route::current(vm) else {
        return;
    };
    if req.db_index != Some(route.db)
        || req.connection_id != route.connection
        || req.session_generation != route.generation
        || !matches!(&req.kind, KvReadKind::StreamGroups { key } if key == &route.key)
    {
        return;
    }
    vm.groups.pending = None;
    vm.groups.result = Some(match reply {
        Ok(KvReply::StreamGroups(rows)) => Ok(rows),
        Ok(_) => Err("Unexpected stream groups response.".into()),
        Err(error) => Err(error),
    });
}

pub(super) fn view(
    vm: &KvWorkbench,
    entries: &KvCollectionPreview,
    theme: tok::Theme,
    dark: bool,
) -> El {
    let route = Route::current(vm);
    let kit = crate::ui::kit::kit(dark);
    let mut tabs = row().role("tablist").focus_group().gap(4.0);
    for (id, label, groups) in [
        ("native-kv-stream-entries", "Entries", false),
        ("native-kv-stream-groups", "Groups", true),
    ] {
        let route = route.clone();
        let selected = groups == vm.groups.visible;
        let mut button = control(id, label, theme)
            .role("tab")
            .focus_selected(selected);
        if selected {
            button = button.border(1.0, kit.c.border_focus);
        }
        let activate = move |s: &mut AppState, _: &mut rune::Tx| {
            let req = route
                .as_ref()
                .and_then(|r| s.native_kv.as_mut().and_then(|vm| r.activate(vm, groups)));
            if let Some(req) = req {
                s.dispatch_kv(req);
            }
        };
        tabs = tabs.child(crate::ui::dialog::focused_enter(
            button.on_press_tx(activate.clone()),
            id.to_owned(),
            activate,
        ));
    }
    let body = col().w_full().min_w(0.0).gap(4.0).child(tabs);
    if !vm.groups.visible {
        return body.child(super::collection_preview::view(entries, dark));
    }
    let rows = match &vm.groups.result {
        None => {
            return body
                .child(text("Loading stream groups…").key("native-kv-stream-groups-loading"));
        }
        Some(Err(error)) => {
            return body.child(
                text(error.clone())
                    .key("native-kv-stream-groups-error")
                    .wrap(),
            );
        }
        Some(Ok(rows)) if rows.is_empty() => {
            return body.child(text("No consumer groups").key("native-kv-stream-groups-empty"));
        }
        Some(Ok(rows)) => rows,
    };
    let line = |values: [String; 4], heading: bool| {
        let mut line = row()
            .role("row")
            .w_full()
            .min_w(0.0)
            .gap(6.0)
            .px(6.0)
            .py(4.0);
        for (i, value) in values.into_iter().enumerate() {
            let cell = text(value)
                .role(if heading { "columnheader" } else { "cell" })
                .wrap();
            line = line.child(if i == 1 || i == 2 {
                cell.w(76.0)
            } else {
                cell.min_w(0.0).grow(1.0)
            });
        }
        line
    };
    let mut table = col()
        .role("table")
        .key("native-kv-stream-group-table")
        .label("Consumer groups")
        .min_w(0.0)
        .w_full()
        .child(line(
            ["Group", "Consumers", "Pending", "Last delivered ID"].map(String::from),
            true,
        ));
    for r in rows {
        table = table.child(line(
            [
                r.name.clone(),
                r.consumers.to_string(),
                r.pending.to_string(),
                r.last_delivered_id.clone(),
            ],
            false,
        ));
    }
    body.child(table)
}
