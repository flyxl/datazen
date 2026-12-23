//! Explicit create-only review for one initial Redis value.
use super::{control, AppState, DatabaseToolRoute, KvTool, KvWorkbench, TextEdit, TextField};
use crate::ui::dialog::Dialog;
use datazen_ui_api::native_kv::{KvCreateKeyOutcome, KvCreateKeyValue, KvReadKind, KvReply};
use rune::{
    col, row, text,
    tok::{type_, Theme},
    El, Tx,
};

#[path = "native_kv_typed_create_overview.rs"]
pub(super) mod overview;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    String,
    Hash,
    List,
    Set,
    ZSet,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::String => "String",
            Self::Hash => "Hash",
            Self::List => "List",
            Self::Set => "Set",
            Self::ZSet => "ZSet",
        }
    }

    fn primary(self) -> &'static str {
        match self {
            Self::String => "Value",
            Self::Hash => "Field",
            Self::List => "Element",
            Self::Set | Self::ZSet => "Member",
        }
    }

    fn secondary(self) -> Option<&'static str> {
        match self {
            Self::Hash => Some("Value"),
            Self::ZSet => Some("Score"),
            Self::String | Self::List | Self::Set => None,
        }
    }
}

#[derive(PartialEq, Eq)]
enum Initial {
    String(String),
    Collection(KvCreateKeyValue),
}

impl Initial {
    fn valid_for(&self, key: &str) -> bool {
        match self {
            Self::String(value) => {
                !key.is_empty()
                    && key.len() <= 1024
                    && !key.chars().any(char::is_control)
                    && value.len() <= 4096
            }
            Self::Collection(value) => value.is_valid_for(key),
        }
    }
}

struct Draft {
    kind: Kind,
    route: DatabaseToolRoute,
    db: u32,
    epoch: u64,
    origin: &'static str,
    key: TextEdit,
    primary: TextEdit,
    secondary: TextEdit,
    reviewed: Option<(String, Initial)>,
    invalid: bool,
}

impl Draft {
    fn value(&self) -> Option<(String, Initial)> {
        let a = || self.primary.text.clone();
        let b = || self.secondary.text.clone();
        let initial = match self.kind {
            Kind::String => Initial::String(a()),
            Kind::Hash => Initial::Collection(KvCreateKeyValue::Hash {
                field: a(),
                value: b(),
            }),
            Kind::List => Initial::Collection(KvCreateKeyValue::List { element: a() }),
            Kind::Set => Initial::Collection(KvCreateKeyValue::Set { member: a() }),
            Kind::ZSet => Initial::Collection(KvCreateKeyValue::ZSet {
                member: a(),
                score: b(),
            }),
        };
        initial
            .valid_for(&self.key.text)
            .then(|| (self.key.text.clone(), initial))
    }
}

struct PendingString {
    id: u64,
    route: DatabaseToolRoute,
    db: u32,
}

#[derive(Default)]
pub(super) struct State {
    draft: Option<Draft>,
    epoch: u64,
    notice: Option<&'static str>,
    pending_string: Option<PendingString>,
    pending_overview: Option<overview::PendingOverview>,
}

impl State {
    pub(super) fn retire(&mut self) {
        self.draft = None;
        self.notice = None;
        self.pending_overview = None;
        // Keep a pending String ticket so a late, now stale modal reply is
        // swallowed rather than falling through to legacy tool output.
    }

    pub(super) fn finish(&mut self, result: &Result<KvReply, String>) -> bool {
        let (notice, created) = match result {
            Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::Created)) => ("Key created.", true),
            Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::AlreadyExists)) => (
                "A key with this name already exists. Nothing was changed.",
                false,
            ),
            Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::Conflict)) => (
                "The key changed during creation. Nothing was written by this request.",
                false,
            ),
            Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::Unsupported)) => (
                "Create-only collections are unavailable on this Redis route.",
                false,
            ),
            Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::Unknown)) => (
                "The outcome could not be verified. Refresh keys before trying again.",
                false,
            ),
            _ => (
                "Could not create the key. Check the connection and write permissions.",
                false,
            ),
        };
        self.notice = Some(notice);
        created
    }
}

impl KvWorkbench {
    /// Consume only the shared-dialog String acknowledgement. The legacy
    /// String buttons, console, and their original status path remain separate.
    pub(super) fn finish_dialog_string(
        &mut self,
        id: u64,
        result: &Result<KvReply, String>,
    ) -> Option<bool> {
        if self.typed_create.pending_string.as_ref()?.id != id {
            return None;
        }
        let pending = self.typed_create.pending_string.take()?;
        if route(self) != Some((pending.route, pending.db)) {
            return Some(false);
        }
        let (notice, created) = match result {
            Ok(KvReply::Tool(message)) if message == "Key created." => ("Key created.", true),
            Err(message) if message == "A key with that name already exists." => (
                "A key with this name already exists. Nothing was changed.",
                false,
            ),
            _ => (
                "The outcome could not be verified. Refresh keys before trying again.",
                false,
            ),
        };
        self.typed_create.notice = Some(notice);
        Some(created)
    }
}

fn route(vm: &KvWorkbench) -> Option<(DatabaseToolRoute, u32)> {
    if vm.overview_visible
        || !vm.lease_confirmed
        || !vm.writable
        || vm.cluster
        || !vm.pane.create_typed_keys
    {
        return None;
    }
    let (db, pane_id, _) = vm.database_tabs().find(|(_, _, active)| *active)?;
    let (connection, generation) = vm.tab_owner();
    Some((
        DatabaseToolRoute {
            connection: connection.into(),
            generation,
            pane_id: pane_id.into(),
            view_epoch: vm.tool_view_epoch,
        },
        db,
    ))
}

fn foreground(s: &AppState, vm: &KvWorkbench) -> bool {
    let (owner, generation) = vm.tab_owner();
    s.active == crate::types::Section::Workspace
        && s.connect_loading.is_none()
        && s.desktop_connection.as_deref() == Some(owner)
        && s.navigator_value_search_session_generation == Some(generation)
}

fn owned(s: &AppState, vm: &KvWorkbench) -> bool {
    foreground(s, vm) && route(vm).is_some()
}

fn current(s: &mut AppState) -> Option<&mut KvWorkbench> {
    if !s
        .native_kv
        .as_ref()
        .is_some_and(|vm| owned(s, vm) && vm.tools.request.is_none())
    {
        return None;
    }
    s.native_kv.as_mut()
}

fn action(
    key: &'static str,
    label: &str,
    theme: Theme,
    handler: impl Fn(&mut AppState, &mut Tx) + Clone + 'static,
) -> El {
    crate::ui::dialog::focused_enter(
        control(key, label, theme).on_press_tx(handler.clone()),
        key.into(),
        handler,
    )
}

fn editable_part(s: &mut AppState, part: u8) -> &mut TextEdit {
    s.native_kv
        .as_mut()
        .and_then(|vm| vm.typed_create.draft.as_mut())
        .map(|d| match part {
            0 => &mut d.key,
            1 => &mut d.primary,
            _ => &mut d.secondary,
        })
        .unwrap_or(&mut s.native_kv_unused_input)
}

fn confirmation(key: &str, initial: &Initial, db: u32) -> String {
    let seed = match initial {
        Initial::String(value) => format!("Value {value:?}"),
        Initial::Collection(initial) => match initial {
            KvCreateKeyValue::Hash { field, value } => format!("Field {field:?}\nValue {value:?}"),
            KvCreateKeyValue::List { element } => format!("Element {element:?}"),
            KvCreateKeyValue::Set { member } => format!("Member {member:?}"),
            KvCreateKeyValue::ZSet { member, score } => format!("Member {member:?}\nScore {score}"),
        },
    };
    format!("Create {key:?} in DB {db} only if absent?\n{seed}")
}

const LAUNCHER: &str = "native-kv-create-collection";

fn trigger(vm: &KvWorkbench, key: &'static str, label: &str, kind: Kind, theme: Theme) -> El {
    let expected = route(vm);
    action(key, label, theme, move |s, tx| {
        let Some(vm) = current(s) else { return };
        let Some((route, db)) = route(vm).filter(|value| expected.as_ref() == Some(value)) else {
            return;
        };
        open_draft(vm, route, db, key, kind, tx);
    })
}

fn open_draft(
    vm: &mut KvWorkbench,
    route: DatabaseToolRoute,
    db: u32,
    origin: &'static str,
    kind: Kind,
    tx: &mut Tx,
) {
    vm.typed_create.epoch = vm.typed_create.epoch.wrapping_add(1);
    vm.typed_create.notice = None;
    vm.typed_create.draft = Some(Draft {
        kind,
        route,
        db,
        epoch: vm.typed_create.epoch,
        origin,
        key: TextEdit::new(""),
        primary: TextEdit::new(""),
        secondary: TextEdit::new(if kind == Kind::ZSet { "0" } else { "" }),
        reviewed: None,
        invalid: false,
    });
    tx.focus("native-kv-typed-create-key", tx.by_keys());
}

pub(super) fn launcher(vm: &KvWorkbench, theme: Theme) -> Option<El> {
    route(vm)?;
    vm.tools
        .request
        .is_none()
        .then(|| trigger(vm, LAUNCHER, "New key", Kind::String, theme))
}

/// Keep the existing per-kind tools shortcuts; both entry points open the same modal.
pub(super) fn tools_entry(vm: &KvWorkbench, theme: Theme) -> Option<El> {
    route(vm)?;
    let mut root = col()
        .key("native-kv-typed-create")
        .w_full()
        .min_w(0.0)
        .gap(5.0);
    if vm.tools.request.is_some() {
        return Some(root);
    }
    let mut buttons = row().w_full().min_w(0.0).gap(6.0).flex_wrap();
    for (key, label, kind) in [
        ("native-kv-create-hash", "Create Hash", Kind::Hash),
        ("native-kv-create-list", "Create List", Kind::List),
        ("native-kv-create-set", "Create Set", Kind::Set),
        ("native-kv-create-zset", "Create ZSet", Kind::ZSet),
    ] {
        buttons = buttons.child(trigger(vm, key, label, kind, theme));
    }
    root = root.child(buttons);
    Some(root)
}

pub(super) fn status(vm: &KvWorkbench, theme: Theme) -> Option<El> {
    route(vm)?;
    vm.typed_create.notice.map(|notice| {
        text(notice)
            .key("native-kv-typed-create-status")
            .w_full()
            .min_w(0.0)
            .color(theme.text)
            .wrap()
    })
}

fn same_draft<'a>(
    s: &'a mut AppState,
    ticket: &(DatabaseToolRoute, u32),
    epoch: u64,
) -> Option<&'a mut KvWorkbench> {
    let vm = current(s)?;
    if route(vm).as_ref() != Some(ticket)
        || vm.typed_create.draft.as_ref().is_none_or(|draft| {
            draft.epoch != epoch || draft.route != ticket.0 || draft.db != ticket.1
        })
    {
        return None;
    }
    Some(vm)
}

pub(super) fn dialog(s: &AppState, theme: Theme, dark: bool) -> Option<Dialog> {
    let vm = s.native_kv.as_ref()?;
    if !owned(s, vm) || vm.tools.request.is_some() {
        return None;
    }
    let ticket = route(vm)?;
    let draft = vm.typed_create.draft.as_ref()?;
    if draft.route != ticket.0 || draft.db != ticket.1 {
        return None;
    }
    let epoch = draft.epoch;
    let origin = draft.origin;
    let kit = crate::ui::kit::kit(dark);
    let close_ticket = ticket.clone();
    let close = move |s: &mut AppState, tx: &mut Tx| {
        if let Some(vm) = same_draft(s, &close_ticket, epoch) {
            vm.typed_create.draft = None;
            tx.return_focus(origin, tx.by_keys() || tx.focus_visible());
        }
    };
    let base = Dialog::new(
        "native-kv-typed-create-dialog",
        format!("New key · DB {}", draft.db),
    )
    .description("Create a new key only if the name is not already in use.")
    .open(true)
    .open_epoch(epoch)
    .width(488.0)
    .fill_height()
    .max_height(424.0)
    .footer(action(
        "native-kv-typed-create-cancel",
        "Cancel",
        theme,
        close.clone(),
    ))
    .on_close_tx_with_focused_enter(close);
    if let Some((key, initial)) = &draft.reviewed {
        return Some(
            base.child(
                text(format!("Review {} creation", draft.kind.label()))
                    .font(type_::LABEL)
                    .color(kit.c.text_base),
            )
            .child(
                text(confirmation(key, initial, draft.db))
                    .key("native-kv-typed-create-summary")
                    .w_full()
                    .min_w(0.0)
                    .color(kit.c.text_base)
                    .wrap_anywhere(),
            )
            // No default action; only an explicit press or Enter on this
            // specifically focused control can confirm.
            .footer(action(
                "native-kv-typed-create-confirm",
                "Confirm create",
                theme,
                move |s, tx| {
                    let Some(vm) = same_draft(s, &ticket, epoch) else {
                        return;
                    };
                    let Some(d) = vm.typed_create.draft.as_ref() else {
                        return;
                    };
                    let Some((key, initial)) =
                        d.value().filter(|value| d.reviewed.as_ref() == Some(value))
                    else {
                        return;
                    };
                    if !vm.can_change_view() {
                        return;
                    }
                    vm.typed_create.retire();
                    match initial {
                        Initial::String(value) => {
                            // Reserve the exact modal ack before dispatch, including
                            // the case where the adapter rejects synchronously.
                            let request =
                                vm.request(KvReadKind::Tool(KvTool::CreateString { key, value }));
                            vm.tools.request = Some(request.request_id);
                            vm.typed_create.pending_string = Some(PendingString {
                                id: request.request_id,
                                route: ticket.0.clone(),
                                db: ticket.1,
                            });
                            vm.typed_create.notice = Some("Creating key…");
                            s.dispatch_kv(request);
                        }
                        Initial::Collection(initial) => {
                            s.kv_tool(KvTool::CreateTypedKey { key, initial })
                        }
                    }
                    tx.return_focus(origin, tx.by_keys() || tx.focus_visible());
                },
            )),
        );
    }
    let mut kinds = row().w_full().min_w(0.0).gap(6.0).flex_wrap();
    for (key, kind) in [
        ("native-kv-typed-kind-string", Kind::String),
        ("native-kv-typed-kind-hash", Kind::Hash),
        ("native-kv-typed-kind-list", Kind::List),
        ("native-kv-typed-kind-set", Kind::Set),
        ("native-kv-typed-kind-zset", Kind::ZSet),
    ] {
        let kind_ticket = ticket.clone();
        kinds = kinds.child(
            action(key, kind.label(), theme, move |s, _| {
                if let Some(d) =
                    same_draft(s, &kind_ticket, epoch).and_then(|vm| vm.typed_create.draft.as_mut())
                {
                    if d.reviewed.is_none() && d.kind != kind {
                        d.kind = kind;
                        d.primary = TextEdit::new("");
                        d.secondary = TextEdit::new(if kind == Kind::ZSet { "0" } else { "" });
                        d.invalid = false;
                    }
                }
            })
            .focus_selected(draft.kind == kind),
        );
    }
    let field = |key: &str, label: &str, value: &TextEdit, part| {
        // A bare TextField is intentionally embedded/plain. This modal needs
        // its own visible surface and focus outline against the dialog body.
        let (fill, outline) = if value.focused {
            (kit.c.surface_raised_base, kit.c.text_base)
        } else {
            (kit.c.surface_weak, kit.c.text_muted)
        };
        col()
            .w_full()
            .min_w(0.0)
            .gap(3.0)
            .child(
                text(label)
                    .key(format!("{key}-label"))
                    .font(type_::LABEL)
                    .color(kit.c.text_base)
                    .wrap(),
            )
            .child(
                TextField::new(key, value)
                    .label(label)
                    .placeholder(label)
                    .height(32.0)
                    .w_full()
                    .radius(6.0)
                    .pad_x(8.0)
                    .fill(fill)
                    .border(1.0, outline)
                    .on_edit(move |s: &mut AppState| editable_part(s, part))
                    .build(dark),
            )
    };
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .child(
            text("Type")
                .key("native-kv-typed-create-type-label")
                .font(type_::LABEL)
                .color(kit.c.text_base),
        )
        .child(kinds)
        .child(field(
            "native-kv-typed-create-key",
            "Key name",
            &draft.key,
            0,
        ))
        .child(field(
            "native-kv-typed-create-primary",
            draft.kind.primary(),
            &draft.primary,
            1,
        ));
    if let Some(label) = draft.kind.secondary() {
        body = body.child(field(
            "native-kv-typed-create-secondary",
            label,
            &draft.secondary,
            2,
        ));
    }
    if draft.invalid {
        body = body.child(
            text("Enter a valid key and bounded values. A ZSet score must be finite.")
                .key("native-kv-typed-create-validation")
                .color(kit.c.text_base)
                .wrap(),
        );
    }
    Some(base.child(body).footer(action(
        "native-kv-typed-create-review",
        "Review creation",
        theme,
        move |s, tx| {
            let Some(vm) = same_draft(s, &ticket, epoch) else {
                return;
            };
            if let Some(d) = vm
                .typed_create
                .draft
                .as_mut()
                .filter(|d| d.reviewed.is_none())
            {
                d.reviewed = d.value();
                d.invalid = d.reviewed.is_none();
                if !d.invalid {
                    tx.focus("native-kv-typed-create-cancel", tx.by_keys());
                }
            }
        },
    )))
}

#[cfg(test)]
mod tests {
    use super::overview::overview_target;
    use super::*;

    #[test]
    fn modal_string_review_preserves_exact_bounded_bytes() {
        let initial = Initial::String("  值  ".into());
        assert!(initial.valid_for(" exact key "));
        assert!(confirmation(" exact key ", &initial, 2).contains("Value \"  值  \""));
        assert!(Initial::String(String::new()).valid_for("key"));
        assert!(!initial.valid_for("bad\nkey"));
        assert!(!Initial::String("字".repeat(1366)).valid_for("key"));
    }

    #[test]
    fn only_the_matching_modal_string_ack_is_consumed_and_unknown_is_honest() {
        let mut vm = KvWorkbench::new(super::super::NativeKvDriver::Redis, "fixture".into(), 2);
        vm.lease_confirmed = true;
        vm.writable = true;
        vm.overview_visible = false;
        vm.pane.db_index = Some(2);
        vm.pane.create_typed_keys = true;
        vm.database_tabs.push(super::super::DatabaseTab {
            database: 2,
            id: "same-db2".into(),
            incarnation: 2,
        });
        let (route, db) = route(&vm).unwrap();
        let success = Ok(KvReply::Tool("Key created.".into()));
        assert_eq!(vm.finish_dialog_string(3, &success), None);
        vm.typed_create.pending_string = Some(PendingString {
            id: 4,
            route: route.clone(),
            db,
        });
        assert_eq!(vm.finish_dialog_string(3, &success), None);
        assert_eq!(
            vm.finish_dialog_string(4, &Err("private failure".into())),
            Some(false)
        );
        assert!(vm.typed_create.notice.unwrap().contains("Refresh keys"));
        vm.typed_create.pending_string = Some(PendingString {
            id: 5,
            route: route.clone(),
            db,
        });
        assert_eq!(vm.finish_dialog_string(5, &success), Some(true));
        assert_eq!(vm.finish_dialog_string(5, &success), None);
        vm.typed_create.pending_string = Some(PendingString { id: 6, route, db });
        vm.retire_database_picker();
        assert_eq!(vm.finish_dialog_string(6, &success), Some(false));
        assert!(vm.typed_create.notice.is_none());
    }

    #[test]
    fn overview_launcher_requires_exact_acknowledged_current_tab() {
        let mut vm = KvWorkbench::new(super::super::NativeKvDriver::Redis, "fixture".into(), 2);
        vm.lease_confirmed = true;
        vm.writable = true;
        vm.pane.db_index = Some(2);
        vm.databases = vec![0, 2];
        vm.pane.started = true;
        vm.pane.create_typed_keys = true;
        assert!(overview_target(&vm).is_none()); // bootstrap only
        vm.pane.scoped_scan_accepted = true;
        assert!(overview_target(&vm).is_none()); // no real tab
        vm.database_tabs.push(super::super::DatabaseTab {
            database: 0,
            id: "wrong".into(),
            incarnation: 1,
        });
        assert!(overview_target(&vm).is_none());
        vm.database_tabs.push(super::super::DatabaseTab {
            database: 2,
            id: "same-db2".into(),
            incarnation: 2,
        });
        let original = overview_target(&vm).expect("real exact DB2 route");
        assert_eq!(original.db, 2);
        assert_eq!(original.route.pane_id, "same-db2");
        vm.overview_epoch += 1;
        assert!(overview_target(&vm).as_ref() != Some(&original));
        vm.pane.scan_error = Some("fixture refusal".into());
        assert!(overview_target(&vm).is_none());
        vm.pane.scan_error = None;
        vm.pane.scan_request = Some(3);
        assert!(overview_target(&vm).is_none());
        vm.pane.scan_request = None;
        vm.writable = false;
        assert!(overview_target(&vm).is_none());
    }

    #[test]
    fn validation_preserves_exact_text_and_rejects_unbounded_or_nonfinite_values() {
        let field = KvCreateKeyValue::Hash {
            field: " f ".into(),
            value: "".into(),
        };
        assert!(field.is_valid_for(" exact key "));
        assert!(!field.is_valid_for(""));
        assert!(!field.is_valid_for(&"字".repeat(400)));
        assert!(!KvCreateKeyValue::Set {
            member: "\n".into()
        }
        .is_valid_for("key"));
        for score in ["NaN", "-inf", "1e999", " 1", ""] {
            assert!(!KvCreateKeyValue::ZSet {
                member: "member".into(),
                score: score.into()
            }
            .is_valid_for("key"));
        }
        let zset = KvCreateKeyValue::ZSet {
            member: "".into(),
            score: "-2.125".into(),
        };
        assert!(zset.is_valid_for("key"));
        assert_eq!(serde_json::to_value(zset).unwrap()["kind"], "zset");
    }

    #[test]
    fn conflict_or_unknown_never_claims_success() {
        let mut state = State::default();
        assert!(!state.finish(&Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::Conflict))));
        assert!(!state.finish(&Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::Unknown))));
        assert!(state.notice.unwrap().contains("could not be verified"));
        assert!(state.finish(&Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::Created))));
    }
}
