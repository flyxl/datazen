//! Read-only hash, set and sorted-set browsing. A detail pane owns one collection at a time.
use super::{collection_preview, control, AppState, KvWorkbench, TextField};
use crate::ui::layout::Flexible;
use datazen_ui_api::native_kv::{
    KvCollectionPreview, KvHashPage, KvMemberKind, KvMemberPage, KvMemberRows, KvRead, KvReadKind,
    KvReply,
};
use rune::{col, row, text, tok, El, Key, Mods, TextEdit};
use std::collections::BTreeMap;

// The detail body is inside a two-axis scroll area, where an intrinsic
// text width can expand the entire content. Keep browse actions in a
// bounded, left-aligned rail independent of the intrinsic table width.
const BROWSE_RAIL_WIDTH: f32 = 224.0;
const MAX_ROWS: usize = 1024;
const MAX_BYTES: usize = 256 * 1024;

#[derive(Default)]
pub(super) struct State {
    pub(super) owner: u64,
    pub(super) browsing: bool,
    draft: TextEdit,
    pending: Option<KvRead>,
    applied: Option<String>,
    cursor: u64,
    rows: BTreeMap<String, Option<String>>,
    error: Option<String>,
    revision: u64,
}

impl State {
    pub(super) fn cancel(&mut self) {
        self.pending = None;
    }
    fn accept_hash(
        &mut self,
        pattern: String,
        first: bool,
        page: KvHashPage,
    ) -> Result<(), String> {
        self.merge(
            pattern,
            first,
            page.cursor,
            page.rows.into_iter().map(|(k, v)| (k, Some(v))),
            "1,024-field",
        )
    }

    fn accept_members(
        &mut self,
        kind: KvMemberKind,
        pattern: String,
        first: bool,
        page: KvMemberPage,
    ) -> Result<(), String> {
        let cursor = page.cursor;
        match (kind, page.rows) {
            (KvMemberKind::Set, KvMemberRows::Set(rows)) => self.merge(
                pattern,
                first,
                cursor,
                rows.into_iter().map(|key| (key, None)),
                "1,024 member",
            ),
            (KvMemberKind::ZSet, KvMemberRows::ZSet(rows)) => {
                self.merge(pattern, first, cursor, rows, "1,024 member")
            }
            _ => Err("Unexpected member type; page was not applied.".into()),
        }
    }

    // Validate a complete page before replacing the visible rows or moving its cursor.
    fn merge(
        &mut self,
        pattern: String,
        first: bool,
        cursor: u64,
        page: impl IntoIterator<Item = (String, Option<String>)>,
        limit: &str,
    ) -> Result<(), String> {
        let mut rows = if first {
            BTreeMap::new()
        } else {
            self.rows.clone()
        };
        let len = |value: &Option<String>| value.as_ref().map_or(0, String::len);
        let mut bytes: usize = rows.iter().map(|(key, value)| key.len() + len(value)).sum();
        for (key, value) in page {
            if let Some(old) = rows.get(&key) {
                bytes -= len(old);
            } else {
                bytes = bytes.saturating_add(key.len());
            }
            bytes = bytes.saturating_add(len(&value));
            rows.insert(key, value);
            if rows.len() > MAX_ROWS || bytes > MAX_BYTES {
                return Err(format!("Page exceeds the {limit} or 256 KiB browse limit. Narrow the search; this page was not applied."));
            }
        }
        self.rows = rows;
        self.cursor = cursor;
        self.applied = Some(pattern);
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Hash,
    Members(KvMemberKind),
}

fn kind(vm: &KvWorkbench) -> Option<Kind> {
    match vm.detail.as_ref()?.collection_preview.as_ref()? {
        KvCollectionPreview::Hash { .. } => Some(Kind::Hash),
        KvCollectionPreview::Set(_) => Some(Kind::Members(KvMemberKind::Set)),
        KvCollectionPreview::ZSet(_) => Some(Kind::Members(KvMemberKind::ZSet)),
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
    kind: Kind,
}
impl Route {
    fn owns(&self, vm: &KvWorkbench) -> bool {
        vm.lease_confirmed
            && vm.connection_id == self.connection
            && vm.session_generation == self.session
            && vm.pane.db_index == self.db
            && self.db.is_some()
            && vm.selected.as_ref() == Some(&self.key)
            && vm.pane.collection_scan.owner == self.owner
            && self.owner != 0
            && vm.string_view_epoch == self.epoch
            && vm.pane.collection_scan.revision == self.rev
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
    let a = &mut vm.pane.collection_scan;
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
    let key = route.key.clone();
    let req = vm.request(match route.kind {
        Kind::Hash => KvReadKind::HashScan {
            key,
            cursor,
            pattern,
        },
        Kind::Members(kind) => KvReadKind::MemberScan {
            key,
            kind,
            cursor,
            pattern,
        },
    });
    vm.pane.collection_scan.pending = Some(req.clone());
    s.dispatch_kv(req);
}

pub(super) fn receive(vm: &mut KvWorkbench, req: KvRead, result: Result<KvReply, String>) {
    if vm.pane.collection_scan.pending.as_ref() != Some(&req) {
        return;
    }
    vm.pane.collection_scan.cancel();
    let (ty, key, cursor, pattern) = match req.kind {
        KvReadKind::HashScan {
            key,
            cursor,
            pattern,
        } => (Kind::Hash, key, cursor, pattern),
        KvReadKind::MemberScan {
            key,
            kind,
            cursor,
            pattern,
        } => (Kind::Members(kind), key, cursor, pattern),
        _ => return,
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
    let a = &mut vm.pane.collection_scan;
    if cursor != 0 && (a.cursor != cursor || a.applied.as_ref() != Some(&pattern)) {
        return;
    }
    a.error = match (ty, result) {
        (Kind::Hash, Ok(KvReply::HashScan(page))) => {
            a.accept_hash(pattern, cursor == 0, page).err()
        }
        (Kind::Members(k), Ok(KvReply::MemberScan(page))) => {
            a.accept_members(k, pattern, cursor == 0, page).err()
        }
        (Kind::Hash, Ok(_)) => Some("Unexpected Redis hash page.".into()),
        (_, Ok(_)) => Some("Unexpected Redis member page.".into()),
        (_, Err(e)) => Some(e),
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

fn sorted_preview(entries: &BTreeMap<String, Option<String>>) -> KvCollectionPreview {
    let score = |v: &Option<String>| v.as_ref()?.parse::<f64>().ok().filter(|v| v.is_finite());
    let mut rows: Vec<_> = entries.iter().collect();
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
    let a = &vm.pane.collection_scan;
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
    let hash = ty == Kind::Hash;
    let prefix = if hash { "hash" } else { "member" };
    let key = |part: &str| format!("native-kv-{prefix}-{part}");
    let field = TextField::standard(key("pattern"), &a.draft)
        .height(28.0)
        .width(BROWSE_RAIL_WIDTH)
        .placeholder("Redis glob (*)")
        .label(if hash {
            "Hash field pattern"
        } else {
            "Member pattern"
        })
        .on_edit(move |s: &mut AppState| {
            if let Some(vm) = s
                .native_kv
                .as_mut()
                .filter(|v| edit.owns(v) && v.pane.collection_scan.pending.is_none())
            {
                &mut vm.pane.collection_scan.draft
            } else {
                &mut s.detached_input
            }
        })
        .on_key(move |s: &mut AppState, ev, tx| {
            if ev.key != Key::Enter
                || ev.mods != Mods::default()
                || !s
                    .native_kv
                    .as_ref()
                    .is_some_and(|v| enter.owns(v) && !v.pane.collection_scan.draft.is_composing())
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
        let b = control(&key(id), label, theme);
        let r = route.clone();
        if enabled && available {
            b.on_press(move |s: &mut AppState| act(s, &r, action))
        } else {
            b.disabled(true).focusable(false)
        }
    };
    let actions = || row().gap(4.0).max_w(BROWSE_RAIL_WIDTH).flex_wrap();
    let mut controls = col()
        .gap(4.0)
        .min_w(0.0)
        .max_w(BROWSE_RAIL_WIDTH)
        .child(field)
        .child(
            actions()
                .child(button("search", "Search", Action::Search, true))
                .child(button("refresh", "Refresh", Action::Refresh, true)),
        );
    if a.browsing {
        controls = controls.child(
            actions()
                .child(button("more", "Load More", Action::More, a.cursor != 0))
                .child(button("back", "Back to detail", Action::Back, true)),
        );
    }
    let mut body = col().fit_width().gap(4.0).child(controls);
    if !a.browsing {
        return body.child(collection_preview::view(initial, dark));
    }
    if let Some(pattern) = &a.applied {
        let mut clipped = false;
        let preview = match ty {
            Kind::Hash => KvCollectionPreview::Hash {
                rows: a
                    .rows
                    .iter()
                    .map(|(key, value)| {
                        let value = value.as_deref().unwrap_or_default();
                        clipped |=
                            key.chars().nth(192).is_some() || value.chars().nth(192).is_some();
                        (clip(key), clip(value))
                    })
                    .collect(),
                partial: a.cursor != 0,
            },
            Kind::Members(KvMemberKind::Set) => {
                KvCollectionPreview::Set(a.rows.keys().map(|v| clip(v)).collect())
            }
            Kind::Members(KvMemberKind::ZSet) => sorted_preview(&a.rows),
        };
        let pattern = if !pattern.is_empty() {
            clip(pattern)
        } else if hash {
            "(all fields)".into()
        } else {
            "(all members)".into()
        };
        let progress = if a.cursor == 0 {
            "Scan complete"
        } else if hash {
            "More scan pages available"
        } else {
            "More pages available"
        };
        let scores = if ty == Kind::Members(KvMemberKind::ZSet) {
            " · Loaded scores only; unknown scores last"
        } else {
            ""
        };
        let status = text(format!("Pattern: {pattern} · {progress}{scores}"))
            .key(key("status"))
            .color(theme.text_secondary)
            .max_w(BROWSE_RAIL_WIDTH)
            .min_w(0.0);
        body = body
            .child(if hash {
                status.wrap_anywhere()
            } else {
                status.wrap()
            })
            .child(collection_preview::view(&preview, dark));
        if clipped {
            body = body.child(
                text("Long fields or values are shortened for display.")
                    .key("native-kv-hash-clipped")
                    .color(theme.text_secondary)
                    .max_w(BROWSE_RAIL_WIDTH)
                    .wrap(),
            );
        }
    }
    if a.pending.is_some() {
        body = body.child(
            text(if hash {
                "Scanning fields…"
            } else {
                "Scanning members…"
            })
            .color(theme.text_secondary)
            .key(key("loading"))
            .role("status"),
        );
    }
    if let Some(error) = &a.error {
        body = body.child(
            text(error.clone())
                .key(key("error"))
                .color(theme.text)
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
        let apply = |s: &mut State, first, page| {
            s.accept_members(KvMemberKind::Set, "Ab[*] ".into(), first, page)
        };
        apply(&mut state, true, set(u64::MAX, vec![])).unwrap();
        assert_eq!(state.cursor, u64::MAX);
        let prefix = "界".repeat(200);
        let a = format!("{prefix}a");
        let b = format!("{prefix}b");
        assert_eq!(clip(&a), clip(&b));
        apply(&mut state, false, set(0, vec![a.clone(), b.clone(), a])).unwrap();
        assert_eq!(state.rows.len(), 2);
        assert_eq!(state.cursor, 0);
        assert_eq!(state.applied.as_deref(), Some("Ab[*] "));
        assert!(state.rows.contains_key(&b));
    }

    #[test]
    fn size_limit_and_wrong_type_never_commit_partial_page() {
        let mut s = State::default();
        let set = |cursor, rows| KvMemberPage {
            cursor,
            rows: KvMemberRows::Set(rows),
        };
        s.accept_members(
            KvMemberKind::Set,
            "valid".into(),
            true,
            set(777, vec!["kept".into()]),
        )
        .unwrap();
        let before = s.rows.clone();
        assert!(s
            .accept_members(
                KvMemberKind::Set,
                "new".into(),
                true,
                set(0, vec!["partial".into(), "x".repeat(MAX_BYTES)])
            )
            .is_err());
        assert!(s
            .accept_members(KvMemberKind::ZSet, "new".into(), false, set(0, vec![]))
            .is_err());
        assert_eq!(s.rows, before);
        assert_eq!(s.cursor, 777);
        assert_eq!(s.applied.as_deref(), Some("valid"));
    }

    #[test]
    fn empty_cursor_and_exact_identity_survive_clipping() {
        let mut state = State::default();
        state
            .accept_hash(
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
            .accept_hash(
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
        assert_eq!(state.rows.len(), 2);
        assert_eq!(state.rows[&a].as_deref(), Some("3"));
        assert_eq!(state.rows[&b].as_deref(), Some("2"));
    }

    #[test]
    fn over_budget_page_preserves_prior_cursor_and_rows() {
        let mut state = State::default();
        state
            .accept_hash(
                "old".into(),
                true,
                KvHashPage {
                    cursor: 47,
                    rows: vec![("kept".into(), "ok".into())],
                },
            )
            .unwrap();
        let result = state.accept_hash(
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
        assert_eq!(state.rows["kept"].as_deref(), Some("ok"));
    }

    #[test]
    fn a_late_hash_page_cannot_clear_a_pending_set_scan_after_reselection() {
        use datazen_ui_api::native_kv::KvDetail;

        let mut vm = KvWorkbench::new("owner".into(), 7);
        vm.lease_confirmed = true;
        vm.pane.db_index = Some(3);
        vm.set_overview_visible(false);
        let hash = vm.select("hash".into());
        let stale = vm.request(KvReadKind::HashScan {
            key: "hash".into(),
            cursor: 0,
            pattern: "*".into(),
        });
        vm.pane.collection_scan.pending = Some(stale.clone());

        let active = vm.select("set".into());
        assert!(vm.pane.collection_scan.pending.is_none());
        assert_ne!(hash.request_id, active.request_id);
        vm.receive(
            active,
            Ok(KvReply::Detail(KvDetail {
                key_type: "set".into(),
                ttl: -1,
                preview: String::new(),
                string_hex: None,
                string_edit: None,
                hash_fields: vec![],
                list_has_next: false,
                collection_preview: Some(KvCollectionPreview::Set(vec![])),
                collection_edits: vec![],
            })),
        );
        let next = vm.request(KvReadKind::MemberScan {
            key: "set".into(),
            kind: KvMemberKind::Set,
            cursor: 0,
            pattern: "s*".into(),
        });
        vm.pane.collection_scan.pending = Some(next.clone());
        vm.receive(
            stale,
            Ok(KvReply::HashScan(KvHashPage {
                cursor: 17,
                rows: vec![("stale".into(), "value".into())],
            })),
        );
        assert_eq!(vm.pane.collection_scan.pending.as_ref(), Some(&next));
        assert!(vm.pane.collection_scan.rows.is_empty());
        vm.receive(
            next,
            Ok(KvReply::MemberScan(KvMemberPage {
                cursor: 0,
                rows: KvMemberRows::Set(vec!["selected".into()]),
            })),
        );
        let scan = &vm.pane.collection_scan;
        assert_eq!(scan.rows.len(), 1);
        assert!(scan.rows.contains_key("selected"));
        assert_eq!(scan.applied.as_deref(), Some("s*"));
        assert!(scan.pending.is_none());
    }

    #[test]
    fn scores_sort_numerically_and_nonfinite_values_stay_last() {
        let entries = BTreeMap::from([
            ("ten".into(), Some("10".into())),
            ("two".into(), Some("2".into())),
            ("empty".into(), None),
            ("invalid".into(), Some("NaN".into())),
        ]);
        let KvCollectionPreview::ZSet(rows) = sorted_preview(&entries) else {
            panic!("expected sorted members");
        };
        assert_eq!(
            rows,
            [
                ("two".into(), "2".into()),
                ("ten".into(), "10".into()),
                ("empty".into(), "Unknown".into()),
                ("invalid".into(), "Unknown".into()),
            ]
        );
    }
}
