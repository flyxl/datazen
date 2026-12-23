//! An explicit read-only hash-field scan, separate from the editable initial detail.
use super::{collection_preview, control, AppState, KvWorkbench, TextField};
use datazen_ui_api::native_kv::{KvCollectionPreview, KvHashPage, KvRead, KvReadKind, KvReply};
use rune::{col, row, text, tok, El, Key, Mods, TextEdit};
use std::collections::BTreeMap;

// The detail body is inside a two-axis scroll area, where an intrinsic
// text width can expand the entire content. Keep browse actions in a
// bounded, left-aligned rail independent of the intrinsic table width.
const BROWSE_RAIL_WIDTH: f32 = 224.0;
const MAX_FIELDS: usize = 1024;
const MAX_BYTES: usize = 256 * 1024;

#[derive(Default)]
pub(super) struct State {
    pub(super) owner: u64,
    pub(super) browsing: bool,
    draft: TextEdit,
    pending: Option<KvRead>,
    applied: Option<String>,
    cursor: u64,
    fields: BTreeMap<String, String>,
    error: Option<String>,
    revision: u64,
}

impl State {
    pub(super) fn cancel(&mut self) {
        self.pending = None;
    }
    fn accept(&mut self, pattern: String, first: bool, page: KvHashPage) -> Result<(), String> {
        let mut fields = if first {
            BTreeMap::new()
        } else {
            self.fields.clone()
        };
        let mut bytes: usize = fields
            .iter()
            .map(|(key, value)| key.len() + value.len())
            .sum();
        for (key, value) in page.rows {
            if let Some(old) = fields.get(&key) {
                bytes -= old.len();
            } else {
                bytes = bytes.saturating_add(key.len());
            }
            bytes = bytes.saturating_add(value.len());
            fields.insert(key, value);
            if fields.len() > MAX_FIELDS || bytes > MAX_BYTES {
                return Err("Page exceeds the 1,024-field or 256 KiB browse limit. Narrow the search; this page was not applied.".into());
            }
        }
        self.fields = fields;
        self.cursor = page.cursor;
        self.applied = Some(pattern);
        Ok(())
    }
}

fn is_hash(vm: &KvWorkbench) -> bool {
    matches!(
        vm.detail
            .as_ref()
            .and_then(|d| d.collection_preview.as_ref()),
        Some(KvCollectionPreview::Hash { .. })
    )
}

#[derive(Clone)]
struct Route {
    connection: String,
    session: u32,
    db: Option<u32>,
    key: String,
    owner: u64,
    epoch: u64,
    rev: u64,
}
impl Route {
    fn owns(&self, vm: &KvWorkbench) -> bool {
        vm.lease_confirmed
            && vm.connection_id == self.connection
            && vm.session_generation == self.session
            && vm.pane.db_index == self.db
            && self.db.is_some()
            && vm.selected.as_ref() == Some(&self.key)
            && vm.pane.hash_scan.owner == self.owner
            && self.owner != 0
            && vm.string_view_epoch == self.epoch
            && vm.pane.hash_scan.revision == self.rev
            && is_hash(vm)
            && vm.detail_request.is_none()
            && !vm.overview_visible
            && !vm.slowlog_visible
            && !vm.tools.open
            && vm.edit_request.is_none()
            && vm.draft.is_none()
    }
}
#[derive(Clone, Copy)]
enum Action {
    Search,
    Refresh,
    More,
    Back,
}
fn act(s: &mut AppState, route: &Route, action: Action) {
    if s.connect_loading.is_some() {
        return;
    }
    let Some(vm) = s.native_kv.as_mut() else {
        return;
    };
    if !route.owns(vm) {
        return;
    }
    let a = &mut vm.pane.hash_scan;
    if a.pending.is_some() {
        return;
    }
    let (cursor, pattern) = match action {
        Action::Search if !a.draft.is_composing() => (0, a.draft.text.clone()),
        Action::Refresh => (0, a.applied.clone().unwrap_or_default()),
        Action::More if a.cursor != 0 => (
            a.cursor,
            match a.applied.clone() {
                Some(p) => p,
                None => return,
            },
        ),
        Action::Back => {
            let rev = a.revision.wrapping_add(1);
            *a = State {
                owner: route.owner,
                revision: rev,
                ..Default::default()
            };
            return;
        }
        _ => return,
    };
    a.browsing = true;
    a.error = None;
    a.revision = a.revision.wrapping_add(1);
    let req = vm.request(KvReadKind::HashScan {
        key: route.key.clone(),
        cursor,
        pattern,
    });
    vm.pane.hash_scan.pending = Some(req.clone());
    s.dispatch_kv(req);
}

pub(super) fn receive(vm: &mut KvWorkbench, req: KvRead, result: Result<KvReply, String>) {
    if vm.pane.hash_scan.pending.as_ref() != Some(&req) {
        return;
    }
    vm.pane.hash_scan.cancel();
    let KvReadKind::HashScan {
        key,
        cursor,
        pattern,
    } = req.kind
    else {
        return;
    };
    if !vm.lease_confirmed
        || vm.selected.as_ref() != Some(&key)
        || vm.pane.db_index != req.db_index
        || vm.overview_visible
        || vm.slowlog_visible
        || vm.tools.open
        || vm.detail_request.is_some()
        || !is_hash(vm)
    {
        return;
    }
    let a = &mut vm.pane.hash_scan;
    if cursor != 0 && (a.cursor != cursor || a.applied.as_ref() != Some(&pattern)) {
        return;
    }
    a.error = match result {
        Ok(KvReply::HashScan(page)) => a.accept(pattern, cursor == 0, page).err(),
        Ok(_) => Some("Unexpected Redis hash page.".into()),
        Err(e) => Some(e),
    };
}

fn clip(s: &str) -> String {
    let mut it = s.chars();
    let mut out: String = it.by_ref().take(192).collect();
    if it.next().is_some() {
        out.push('…');
    }
    out
}

pub(super) fn view(
    vm: &KvWorkbench,
    initial: &KvCollectionPreview,
    theme: tok::Theme,
    dark: bool,
) -> El {
    let a = &vm.pane.hash_scan;
    let route = Route {
        connection: vm.connection_id.clone(),
        session: vm.session_generation,
        db: vm.pane.db_index,
        key: vm.selected.clone().unwrap_or_default(),
        owner: a.owner,
        epoch: vm.string_view_epoch,
        rev: a.revision,
    };
    let enabled = route.owns(vm) && a.pending.is_none();
    let edit = route.clone();
    let enter = route.clone();
    let field = TextField::new("native-kv-hash-pattern", &a.draft)
        .height(28.0)
        .width(BROWSE_RAIL_WIDTH)
        .placeholder("Redis glob (*)")
        .label("Hash field pattern")
        .on_edit(move |s: &mut AppState| {
            if let Some(vm) = s
                .native_kv
                .as_mut()
                .filter(|v| edit.owns(v) && v.pane.hash_scan.pending.is_none())
            {
                &mut vm.pane.hash_scan.draft
            } else {
                &mut s.native_kv_unused_input
            }
        })
        .on_key(move |s: &mut AppState, ev, tx| {
            if ev.key != Key::Enter
                || ev.mods != Mods::default()
                || !s
                    .native_kv
                    .as_ref()
                    .is_some_and(|v| enter.owns(v) && !v.pane.hash_scan.draft.is_composing())
            {
                return false;
            }
            if !tx.key_repeat() {
                act(s, &enter, Action::Search);
            }
            true
        })
        .build(dark)
        .max_w(BROWSE_RAIL_WIDTH)
        .min_w(0.0)
        .disabled(!enabled);
    let button = |id: &'static str, label: &'static str, action: Action, available: bool| {
        let b = control(id, label, theme);
        let r = route.clone();
        if enabled && available {
            b.on_press(move |s: &mut AppState| act(s, &r, action))
        } else {
            b.disabled(true).focusable(false)
        }
    };
    let mut controls = col()
        .gap(4.0)
        .min_w(0.0)
        .max_w(BROWSE_RAIL_WIDTH)
        .child(field)
        .child(
            row()
                .gap(4.0)
                .max_w(BROWSE_RAIL_WIDTH)
                .flex_wrap()
                .child(button(
                    "native-kv-hash-search",
                    "Search",
                    Action::Search,
                    true,
                ))
                .child(button(
                    "native-kv-hash-refresh",
                    "Refresh",
                    Action::Refresh,
                    true,
                )),
        );
    if a.browsing {
        controls = controls.child(
            row()
                .gap(4.0)
                .max_w(BROWSE_RAIL_WIDTH)
                .flex_wrap()
                .child(button(
                    "native-kv-hash-more",
                    "Load More",
                    Action::More,
                    a.cursor != 0,
                ))
                .child(button(
                    "native-kv-hash-back",
                    "Back to detail",
                    Action::Back,
                    true,
                )),
        );
    }
    let mut body = col().w_full().min_w(0.0).gap(4.0).child(controls);
    if !a.browsing {
        return body.child(collection_preview::view(initial, dark));
    }
    if let Some(pattern) = &a.applied {
        let clipped = a
            .fields
            .iter()
            .any(|(key, value)| key.chars().nth(192).is_some() || value.chars().nth(192).is_some());
        let preview = KvCollectionPreview::Hash {
            rows: a
                .fields
                .iter()
                .map(|(key, value)| (clip(key), clip(value)))
                .collect(),
            partial: a.cursor != 0,
        };
        body = body
            .child(
                text(format!(
                    "Pattern: {} · {}",
                    if pattern.is_empty() {
                        "(all fields)".into()
                    } else {
                        clip(pattern)
                    },
                    if a.cursor == 0 {
                        "Scan complete"
                    } else {
                        "More scan pages available"
                    }
                ))
                .key("native-kv-hash-status")
                .max_w(BROWSE_RAIL_WIDTH)
                .min_w(0.0)
                .wrap_anywhere(),
            )
            .child(collection_preview::view(&preview, dark));
        if clipped {
            body = body.child(
                text("Long fields or values are shortened for display.")
                    .key("native-kv-hash-clipped")
                    .max_w(BROWSE_RAIL_WIDTH)
                    .wrap(),
            );
        }
    }
    if a.pending.is_some() {
        body = body.child(
            text("Scanning fields…")
                .key("native-kv-hash-loading")
                .role("status"),
        );
    }
    if let Some(error) = &a.error {
        body = body.child(
            text(error.clone())
                .key("native-kv-hash-error")
                .role("status")
                .max_w(BROWSE_RAIL_WIDTH)
                .min_w(0.0)
                .wrap(),
        );
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_cursor_and_exact_identity_survive_clipping() {
        let mut state = State::default();
        state
            .accept(
                "x*".into(),
                true,
                KvHashPage {
                    cursor: u64::MAX,
                    rows: vec![],
                },
            )
            .unwrap();
        assert_eq!(state.cursor, u64::MAX);
        let prefix = "界".repeat(193);
        let a = format!("{prefix}a");
        let b = format!("{prefix}b");
        assert_eq!(clip(&a), clip(&b));
        state
            .accept(
                "x*".into(),
                false,
                KvHashPage {
                    cursor: 0,
                    rows: vec![
                        (a.clone(), "1".into()),
                        (b.clone(), "2".into()),
                        (a.clone(), "3".into()),
                    ],
                },
            )
            .unwrap();
        assert_eq!(state.fields.len(), 2);
        assert_eq!(state.fields[&a], "3");
        assert_eq!(state.fields[&b], "2");
    }

    #[test]
    fn over_budget_page_preserves_prior_cursor_and_rows() {
        let mut state = State::default();
        state
            .accept(
                "old".into(),
                true,
                KvHashPage {
                    cursor: 47,
                    rows: vec![("kept".into(), "ok".into())],
                },
            )
            .unwrap();
        let result = state.accept(
            "new".into(),
            true,
            KvHashPage {
                cursor: 0,
                rows: vec![("oversized".into(), "x".repeat(MAX_BYTES))],
            },
        );
        assert!(result.is_err());
        assert_eq!(state.cursor, 47);
        assert_eq!(state.applied.as_deref(), Some("old"));
        assert_eq!(state.fields["kept"], "ok");
    }
}
