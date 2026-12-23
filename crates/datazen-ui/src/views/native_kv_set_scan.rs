//! An explicit read-only member scan, separate from the editable initial detail.
use super::{collection_preview, control, AppState, KvWorkbench, TextField};
use datazen_ui_api::native_kv::{
    KvCollectionPreview, KvMemberKind, KvMemberPage, KvMemberRows, KvRead, KvReadKind, KvReply,
};
use rune::{col, row, text, tok, El, Key, Mods, TextEdit};
use std::collections::BTreeMap;

// The detail body is inside a two-axis scroll area, where an intrinsic
// text width can expand the entire content. Keep browse actions in a
// bounded, left-aligned rail independent of the intrinsic table width.
const BROWSE_RAIL_WIDTH: f32 = 224.0;
const MAX_MEMBERS: usize = 1024;
const MAX_BYTES: usize = 256 * 1024;

#[derive(Default)]
pub(super) struct State {
    pub(super) owner: u64,
    pub(super) browsing: bool,
    draft: TextEdit,
    pending: Option<KvRead>,
    applied: Option<String>,
    cursor: u64,
    members: BTreeMap<String, Option<String>>,
    error: Option<String>,
    revision: u64,
}

impl State {
    pub(super) fn cancel(&mut self) {
        self.pending = None;
    }
    fn accept(
        &mut self,
        kind: KvMemberKind,
        pattern: String,
        first: bool,
        page: KvMemberPage,
    ) -> Result<(), String> {
        let mut members = if first {
            BTreeMap::new()
        } else {
            self.members.clone()
        };
        let mut bytes: usize = members
            .iter()
            .map(|(m, s): (&String, &Option<String>)| m.len() + s.as_ref().map_or(0, String::len))
            .sum();
        let mut append = |m: String, s: Option<String>| -> Result<(), String> {
            if let Some(old) = members.get(&m) {
                bytes -= old.as_ref().map_or(0, String::len);
            } else {
                bytes = bytes.saturating_add(m.len());
            }
            bytes = bytes.saturating_add(s.as_ref().map_or(0, String::len));
            members.insert(m, s);
            if members.len() > MAX_MEMBERS || bytes > MAX_BYTES {
                return Err("Page exceeds the 1,024 member or 256 KiB browse limit. Narrow the search; this page was not applied.".into());
            }
            Ok(())
        };
        match (kind, page.rows) {
            (KvMemberKind::Set, KvMemberRows::Set(rows)) => {
                for m in rows {
                    append(m, None)?;
                }
            }
            (KvMemberKind::ZSet, KvMemberRows::ZSet(rows)) => {
                for (m, s) in rows {
                    append(m, s)?;
                }
            }
            _ => return Err("Unexpected member type; page was not applied.".into()),
        }
        self.members = members;
        self.cursor = page.cursor;
        self.applied = Some(pattern);
        Ok(())
    }
}

fn kind(vm: &KvWorkbench) -> Option<KvMemberKind> {
    match vm.detail.as_ref()?.collection_preview.as_ref()? {
        KvCollectionPreview::Set(_) => Some(KvMemberKind::Set),
        KvCollectionPreview::ZSet(_) => Some(KvMemberKind::ZSet),
        _ => None,
    }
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
    kind: KvMemberKind,
}
impl Route {
    fn owns(&self, vm: &KvWorkbench) -> bool {
        vm.lease_confirmed
            && vm.connection_id == self.connection
            && vm.session_generation == self.session
            && vm.pane.db_index == self.db
            && self.db.is_some()
            && vm.selected.as_ref() == Some(&self.key)
            && vm.pane.member_scan.owner == self.owner
            && self.owner != 0
            && vm.string_view_epoch == self.epoch
            && vm.pane.member_scan.revision == self.rev
            && kind(vm) == Some(self.kind)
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
    let a = &mut vm.pane.member_scan;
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
    let req = vm.request(KvReadKind::MemberScan {
        key: route.key.clone(),
        kind: route.kind,
        cursor,
        pattern,
    });
    vm.pane.member_scan.pending = Some(req.clone());
    s.dispatch_kv(req);
}

pub(super) fn receive(vm: &mut KvWorkbench, req: KvRead, result: Result<KvReply, String>) {
    if vm.pane.member_scan.pending.as_ref() != Some(&req) {
        return;
    }
    vm.pane.member_scan.cancel();
    let KvReadKind::MemberScan {
        key,
        kind: ty,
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
        || kind(vm) != Some(ty)
    {
        return;
    }
    let a = &mut vm.pane.member_scan;
    if cursor != 0 && (a.cursor != cursor || a.applied.as_ref() != Some(&pattern)) {
        return;
    }
    a.error = match result {
        Ok(KvReply::MemberScan(page)) => a.accept(ty, pattern, cursor == 0, page).err(),
        Ok(_) => Some("Unexpected Redis member page.".into()),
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
    let Some(ty) = kind(vm) else {
        return collection_preview::view(initial, dark);
    };
    let a = &vm.pane.member_scan;
    let route = Route {
        connection: vm.connection_id.clone(),
        session: vm.session_generation,
        db: vm.pane.db_index,
        key: vm.selected.clone().unwrap_or_default(),
        owner: a.owner,
        epoch: vm.string_view_epoch,
        rev: a.revision,
        kind: ty,
    };
    let enabled = route.owns(vm) && a.pending.is_none();
    let edit = route.clone();
    let enter = route.clone();
    let field = TextField::new("native-kv-member-pattern", &a.draft)
        .height(28.0)
        .width(BROWSE_RAIL_WIDTH)
        .placeholder("Redis glob (*)")
        .label("Member pattern")
        .on_edit(move |s: &mut AppState| {
            if let Some(vm) = s
                .native_kv
                .as_mut()
                .filter(|v| edit.owns(v) && v.pane.member_scan.pending.is_none())
            {
                &mut vm.pane.member_scan.draft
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
                    .is_some_and(|v| enter.owns(v) && !v.pane.member_scan.draft.is_composing())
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
                    "native-kv-member-search",
                    "Search",
                    Action::Search,
                    true,
                ))
                .child(button(
                    "native-kv-member-refresh",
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
                    "native-kv-member-more",
                    "Load More",
                    Action::More,
                    a.cursor != 0,
                ))
                .child(button(
                    "native-kv-member-back",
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
        let preview = if ty == KvMemberKind::Set {
            KvCollectionPreview::Set(a.members.keys().map(|v| clip(v)).collect())
        } else {
            let score =
                |v: &Option<String>| v.as_ref()?.parse::<f64>().ok().filter(|v| v.is_finite());
            let mut rows: Vec<_> = a.members.iter().collect();
            rows.sort_by(|(ma, sa), (mb, sb)| match (score(sa), score(sb)) {
                (Some(x), Some(y)) => x.total_cmp(&y).then_with(|| ma.cmp(mb)),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                _ => ma.cmp(mb),
            });
            KvCollectionPreview::ZSet(
                rows.into_iter()
                    .map(|(m, s)| {
                        (
                            clip(m),
                            if score(s).is_some() {
                                clip(s.as_deref().unwrap_or_default())
                            } else {
                                "Unknown".into()
                            },
                        )
                    })
                    .collect(),
            )
        };
        body = body
            .child(
                text(format!(
                    "Pattern: {} · {}{}",
                    if pattern.is_empty() {
                        "(all members)".into()
                    } else {
                        clip(pattern)
                    },
                    if a.cursor == 0 {
                        "Scan complete"
                    } else {
                        "More pages available"
                    },
                    if ty == KvMemberKind::ZSet {
                        " · Loaded scores only; unknown scores last"
                    } else {
                        ""
                    }
                ))
                .key("native-kv-member-status")
                .max_w(BROWSE_RAIL_WIDTH)
                .min_w(0.0)
                .wrap(),
            )
            .child(collection_preview::view(&preview, dark));
    }
    if a.pending.is_some() {
        body = body.child(
            text("Scanning members…")
                .key("native-kv-member-loading")
                .role("status"),
        );
    }
    if let Some(error) = &a.error {
        body = body.child(
            text(error.clone())
                .key("native-kv-member-error")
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
    fn empty_intermediate_and_exact_colliding_display_labels() {
        let mut state = State::default();
        let set = |cursor, rows| KvMemberPage {
            cursor,
            rows: KvMemberRows::Set(rows),
        };
        let apply =
            |s: &mut State, first, page| s.accept(KvMemberKind::Set, "Ab[*] ".into(), first, page);
        apply(&mut state, true, set(u64::MAX, vec![])).unwrap();
        assert_eq!(state.cursor, u64::MAX);
        let prefix = "界".repeat(200);
        let a = format!("{prefix}a");
        let b = format!("{prefix}b");
        assert_eq!(clip(&a), clip(&b));
        apply(&mut state, false, set(0, vec![a.clone(), b.clone(), a])).unwrap();
        assert_eq!(state.members.len(), 2);
        assert_eq!(state.cursor, 0);
        assert_eq!(state.applied.as_deref(), Some("Ab[*] "));
        assert!(state.members.contains_key(&b));
    }

    #[test]
    fn size_limit_and_wrong_type_never_commit_partial_page() {
        let mut s = State::default();
        let set = |cursor, rows| KvMemberPage {
            cursor,
            rows: KvMemberRows::Set(rows),
        };
        s.accept(
            KvMemberKind::Set,
            "valid".into(),
            true,
            set(777, vec!["kept".into()]),
        )
        .unwrap();
        let before = s.members.clone();
        assert!(s
            .accept(
                KvMemberKind::Set,
                "new".into(),
                true,
                set(0, vec!["partial".into(), "x".repeat(MAX_BYTES)])
            )
            .is_err());
        assert!(s
            .accept(KvMemberKind::ZSet, "new".into(), false, set(0, vec![]))
            .is_err());
        assert_eq!(s.members, before);
        assert_eq!(s.cursor, 777);
        assert_eq!(s.applied.as_deref(), Some("valid"));
    }
}
