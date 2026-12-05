//! An explicit, bounded sample of already-loaded keys. No scan is requested here.
use super::{control, AppState, KvRead, KvReadKind, KvReply, KvWorkbench};
use datazen_ui_api::native_kv::{KvOverviewBigKeys, KvOverviewBigKeysSeed, KV_OVERVIEW_BIG_KEYS_LIMIT};
use rune::{col, row, text, tok::{self, type_}, El};

#[derive(Default)]
pub(super) struct State {
    pending: Option<(u64, KvRead)>,
    result: Option<Result<KvOverviewBigKeys, String>>,
}

fn can_measure(vm: &KvWorkbench) -> bool {
    vm.overview_visible && !vm.cluster && vm.pane.started
        && vm.db_index.is_some_and(|db| vm.databases.contains(&db))
}

fn key_valid(key: &str) -> bool {
    !key.is_empty() && key.len() <= 1024 && !key.chars().any(char::is_control)
}

fn seed(vm: &KvWorkbench) -> Vec<String> {
    // The scan reducer already deduplicates the loaded page by exact key.
    vm.pane.keys.iter().filter(|item| key_valid(&item.key))
        .take(KV_OVERVIEW_BIG_KEYS_LIMIT).map(|item| item.key.clone()).collect()
}

fn active_overview(app: &AppState, owner: (&str, u32)) -> bool {
    app.active == crate::types::Section::Workspace && app.connect_loading.is_none()
        && app.desktop_connection.as_deref() == Some(owner.0)
        && app.navigator_value_search_session_generation == Some(owner.1)
        && app.native_kv.as_ref().is_some_and(|vm| vm.tab_owner() == owner && vm.overview_visible)
}

impl AppState {
    fn kv_measure_overview_big_keys(&mut self, owner: (&str, u32), db: u32, epoch: u64) {
        if !active_overview(self, owner) { return }
        let Some(vm) = self.native_kv.as_mut() else { return };
        if !can_measure(vm) || vm.db_index != Some(db) || vm.overview_epoch != epoch
            || vm.overview_big_keys.pending.is_some()
        {
            return;
        }
        let keys = seed(vm);
        if keys.is_empty() { return }
        let request = vm.request(KvReadKind::OverviewBigKeys(KvOverviewBigKeysSeed { keys }));
        vm.overview_big_keys.pending = Some((vm.overview_epoch, request.clone()));
        vm.overview_big_keys.result = None;
        self.dispatch_kv(request);
    }


}

pub(super) fn receive(vm: &mut KvWorkbench, request: &KvRead, result: Result<KvReply, String>) {
    let Some((epoch, pending)) = vm.overview_big_keys.pending.as_ref() else { return };
    if pending != request { return }
    let matches = *epoch == vm.overview_epoch && vm.overview_visible
        && request.db_index == vm.db_index;
    vm.overview_big_keys.pending = None;
    if !matches { return }
    vm.overview_big_keys.result = Some(match result {
        Ok(KvReply::OverviewBigKeys(sample)) if Some(sample.db_index) == request.db_index => Ok(sample),
        Err(error) => Err(error),
        _ => Err("Unexpected Redis Big Keys reply.".into()),
    });
}

pub(super) fn view(vm: &KvWorkbench, theme: tok::Theme, dark: bool) -> El {
    let k = crate::ui::kit::kit(dark);
    let mut body = col().key("native-kv-overview-big-keys").w_full().min_w(0.0).gap(4.0)
        .child(text("Big Keys").font(type_::LABEL).color(theme.text));
    if vm.cluster {
        return body.child(text("Overview sampling is available on standalone databases.")
            .color(k.c.text_muted).wrap());
    }
    let Some(db) = vm.db_index.filter(|_| can_measure(vm)) else {
        return body.child(text("Open a database to load keys, then return to Overview.")
            .key("native-kv-overview-big-keys-no-page").color(k.c.text_muted).wrap());
    };
    if !vm.pane.keys.iter().any(|item| key_valid(&item.key)) {
        return body.child(text("No eligible keys loaded. Open this database to browse keys, then return.")
            .key("native-kv-overview-big-keys-no-page").color(k.c.text_muted).wrap());
    }
    let (owner, generation) = vm.tab_owner();
    let epoch = vm.overview_epoch;
    body = body.child(text(format!("DB {db}: sample up to five loaded keys, not the whole database."))
        .key("native-kv-overview-big-keys-scope").color(k.c.text_muted).wrap());
    if vm.overview_big_keys.pending.is_some() {
        return body.child(text("Measuring loaded keys…").key("native-kv-overview-big-keys-pending")
            .color(theme.text));
    }
    let trigger = "native-kv-overview-big-keys-measure";
    let scope_owner = owner.to_owned();
    let measure = move |app: &mut AppState, _: &mut rune::Tx| {
        app.kv_measure_overview_big_keys((&scope_owner, generation), db, epoch);
    };
    body = body.child(row().child(crate::ui::dialog::focused_enter(
        control(trigger, "Measure loaded keys", theme).on_press_tx(measure.clone()), trigger.to_owned(), measure,
    )));
    match &vm.overview_big_keys.result {
        None => body,
        Some(Err(error)) => body.child(text(error.as_str()).key("native-kv-overview-big-keys-error")
            .color(theme.text).wrap()),
        Some(Ok(sample)) => {
            let count = if sample.checked == sample.requested {
                format!("{} nonzero sizes from {} loaded keys.", sample.rows.len(), sample.requested)
            } else {
                format!("Partial sample: {} nonzero sizes, {} of {} probes completed.",
                    sample.rows.len(), sample.checked, sample.requested)
            };
            body = body.child(text(count)
                .key("native-kv-overview-big-keys-count").color(k.c.text_muted).wrap());
            if sample.rows.is_empty() {
                return body.child(text("No readable nonzero sizes in this sample.")
                    .key("native-kv-overview-big-keys-unavailable").color(k.c.text_muted).wrap());
            }
            for (index, row) in sample.rows.iter().enumerate() {
                let key = row.key.clone();
                let owner = owner.to_owned();
                let meta = format!("{} B{}", row.bytes,
                    row.key_type.as_deref().map_or(String::new(), |kind| format!(" · {kind}")));
                let id = format!("native-kv-overview-big-key-{index}");
                let jump = move |app: &mut AppState, tx: &mut rune::Tx| {
                    if app.kv_jump_overview_key((&owner, generation), db, key.clone()) {
                        tx.focus("native-kv-tab-details", tx.by_keys());
                    }
                };
                body = body.child(crate::ui::dialog::focused_enter(
                    col().key(id.clone()).role("button").focusable(true)
                        .label(format!("Open {} in DB {db}", row.key)).min_w(0.0).padding(4.0)
                        .child(text(row.key.as_str()).color(theme.text).wrap())
                        .child(text(meta).color(k.c.text_muted))
                        .on_press_tx(jump.clone()), id, jump,
                ));
            }
            body
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::NativeKvDriver;

    #[test]
    fn rejects_unowned_request_and_drops_a_superseded_overview_epoch() {
        let mut vm = KvWorkbench::new(NativeKvDriver::Redis, "fixture".into(), 1);
        vm.pane.db_index = Some(2);
        let request = vm.request(KvReadKind::OverviewBigKeys(KvOverviewBigKeysSeed { keys: vec!["fixture".into()] }));
        vm.overview_big_keys.pending = Some((vm.overview_epoch, request.clone()));
        let mut other = request.clone();
        other.db_index = Some(0);
        receive(&mut vm, &other, Err("wrong db".into()));
        assert!(vm.overview_big_keys.pending.is_some());
        vm.overview_epoch += 1;
        receive(&mut vm, &request, Err("late".into()));
        assert!(vm.overview_big_keys.pending.is_none());
        assert!(vm.overview_big_keys.result.is_none());
    }
}
