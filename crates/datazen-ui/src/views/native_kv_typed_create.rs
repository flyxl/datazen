//! Explicit create-only review for one initial collection entry.
use super::{control, tools, AppState, DatabaseToolRoute, KvTool, KvWorkbench, TextEdit, TextField};
use datazen_ui_api::native_kv::{KvCreateKeyOutcome, KvCreateKeyValue, KvReply};
use rune::{col, row, text, tok::Theme, El, Tx};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Hash,
    List,
    Set,
    ZSet,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Hash => "Hash",
            Self::List => "List",
            Self::Set => "Set",
            Self::ZSet => "ZSet",
        }
    }

    fn primary(self) -> &'static str {
        match self {
            Self::Hash => "Field",
            Self::List => "Element",
            Self::Set | Self::ZSet => "Member",
        }
    }

    fn secondary(self) -> Option<&'static str> {
        match self {
            Self::Hash => Some("Value"),
            Self::ZSet => Some("Score"),
            Self::List | Self::Set => None,
        }
    }
}

struct Draft {
    kind: Kind,
    route: DatabaseToolRoute,
    db: u32,
    key: TextEdit,
    primary: TextEdit,
    secondary: TextEdit,
    reviewed: Option<(String, KvCreateKeyValue)>,
    invalid: bool,
}

impl Draft {
    fn value(&self) -> Option<(String, KvCreateKeyValue)> {
        let a = || self.primary.text.clone();
        let b = || self.secondary.text.clone();
        let initial = match self.kind {
            Kind::Hash => KvCreateKeyValue::Hash { field: a(), value: b() },
            Kind::List => KvCreateKeyValue::List { element: a() },
            Kind::Set => KvCreateKeyValue::Set { member: a() },
            Kind::ZSet => KvCreateKeyValue::ZSet { member: a(), score: b() },
        };
        initial.is_valid_for(&self.key.text).then(|| (self.key.text.clone(), initial))
    }
}

#[derive(Default)]
pub(super) struct State {
    draft: Option<Draft>,
    notice: Option<&'static str>,
}

impl State {
    pub(super) fn finish(&mut self, result: &Result<KvReply, String>) -> bool {
        let (notice, created) = match result {
            Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::Created)) => ("Key created.", true),
            Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::AlreadyExists)) =>
                ("A key with this name already exists. Nothing was changed.", false),
            Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::Conflict)) =>
                ("The key changed during creation. Nothing was written by this request.", false),
            Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::Unsupported)) =>
                ("Create-only collections are unavailable on this Redis route.", false),
            Ok(KvReply::CreatedTypedKey(KvCreateKeyOutcome::Unknown)) =>
                ("The outcome could not be verified. Refresh keys before trying again.", false),
            _ => ("Could not create the key. Check the connection and write permissions.", false),
        };
        self.notice = Some(notice);
        created
    }
}

fn route(vm: &KvWorkbench) -> Option<(DatabaseToolRoute, u32)> {
    if !vm.lease_confirmed || !vm.writable || vm.cluster || !vm.pane.create_typed_keys
        || vm.tools.section != tools::Section::All
    {
        return None;
    }
    Some((vm.database_tool_route()?, vm.pane.db_index?))
}

fn current(s: &mut AppState) -> Option<&mut KvWorkbench> {
    let vm = s.native_kv.as_mut()?;
    let (owner, generation) = vm.tab_owner();
    if s.active != crate::types::Section::Workspace || s.connect_loading.is_some()
        || s.desktop_connection.as_deref() != Some(owner)
        || s.navigator_value_search_session_generation != Some(generation)
        || vm.tools.request.is_some()
    {
        return None;
    }
    route(vm)?;
    Some(vm)
}

fn action(
    key: &'static str, label: &str, theme: Theme, handler: impl Fn(&mut AppState, &mut Tx) + Copy + 'static,
) -> El {
    crate::ui::dialog::focused_enter(control(key, label, theme).on_press_tx(handler), key.into(), handler)
}

fn editable_part(s: &mut AppState, part: u8) -> &mut TextEdit {
    s.native_kv.as_mut().and_then(|vm| vm.typed_create.draft.as_mut()).map(|d| match part {
        0 => &mut d.key,
        1 => &mut d.primary,
        _ => &mut d.secondary,
    }).unwrap_or(&mut s.native_kv_unused_input)
}

fn confirmation(key: &str, initial: &KvCreateKeyValue, db: u32) -> String {
    let seed = match initial {
        KvCreateKeyValue::Hash { field, value } => format!("Field {field:?}\nValue {value:?}"),
        KvCreateKeyValue::List { element } => format!("Element {element:?}"),
        KvCreateKeyValue::Set { member } => format!("Member {member:?}"),
        KvCreateKeyValue::ZSet { member, score } => format!("Member {member:?}\nScore {score}"),
    };
    format!("Create {key:?} in DB {db} only if absent?\n{seed}")
}

pub(super) fn view(vm: &KvWorkbench, width: f32, theme: Theme, dark: bool) -> Option<El> {
    let visible = route(vm)?;
    let mut root = col().key("native-kv-typed-create").w_full().min_w(0.0).gap(5.0);
    if let Some(notice) = vm.typed_create.notice {
        root = root.child(text(notice).key("native-kv-typed-create-status").color(theme.text).wrap());
    }
    if vm.tools.request.is_some() {
        return Some(root);
    }
    if let Some(draft) = vm.typed_create.draft.as_ref().filter(|d| d.route == visible.0 && d.db == visible.1) {
        let cancel = action("native-kv-typed-create-cancel", "Cancel", theme, |s, tx| {
            if let Some(vm) = current(s) {
                vm.typed_create.draft = None;
                tx.focus("native-kv-create", tx.by_keys());
            }
        });
        let header = text(format!("Create {} · DB {}", draft.kind.label(), draft.db)).wrap().color(theme.text);
        root = root.child(header);
        if let Some((key, initial)) = &draft.reviewed {
            return Some(root
                .child(text(confirmation(key, initial, draft.db)).key("native-kv-typed-create-summary").wrap())
                .child(row().gap(6.0).flex_wrap().child(cancel)
                    .child(action("native-kv-typed-create-confirm", "Confirm create", theme, |s, tx| {
                        let Some(vm) = current(s) else { return };
                        let Some((owner, db)) = route(vm) else { return };
                        let Some(d) = vm.typed_create.draft.as_ref() else { return };
                        if d.route != owner || d.db != db { return; }
                        let Some((key, initial)) = d.value().filter(|value| d.reviewed.as_ref() == Some(value)) else {
                            return;
                        };
                        if !vm.can_change_view() { return; }
                        vm.typed_create = State::default();
                        s.kv_tool(KvTool::CreateTypedKey { key, initial });
                        tx.focus("native-kv-create", tx.by_keys());
                    }))));
        }
        let field = |key, label, value: &TextEdit, part| {
            col().min_w(0.0).gap(3.0).child(text(label).wrap())
                .child(TextField::new(key, value).label(label).height(28.0).width(width)
                    .on_edit(move |s: &mut AppState| editable_part(s, part)).build(dark))
        };
        root = root.child(field("native-kv-typed-create-key", "Key name", &draft.key, 0))
            .child(field("native-kv-typed-create-primary", draft.kind.primary(), &draft.primary, 1));
        if let Some(label) = draft.kind.secondary() {
            root = root.child(field("native-kv-typed-create-secondary", label, &draft.secondary, 2));
        }
        if draft.invalid {
            root = root.child(text("Enter a valid key and bounded values. A ZSet score must be finite.").wrap());
        }
        return Some(root.child(row().gap(6.0).flex_wrap().child(cancel)
            .child(action("native-kv-typed-create-review", "Review creation", theme, |s, tx| {
                let Some(vm) = current(s) else { return };
                let Some((owner, db)) = route(vm) else { return };
                if let Some(d) = vm.typed_create.draft.as_mut().filter(|d| d.route == owner && d.db == db) {
                    d.reviewed = d.value();
                    d.invalid = d.reviewed.is_none();
                    if !d.invalid {
                        // Leave initial keyboard focus on the safer choice.
                        tx.focus("native-kv-typed-create-cancel", tx.by_keys());
                    }
                }
            }))));
    }
    let mut buttons = row().w_full().min_w(0.0).gap(6.0).flex_wrap();
    for (key, label, kind) in [
        ("native-kv-create-hash", "Create Hash", Kind::Hash),
        ("native-kv-create-list", "Create List", Kind::List),
        ("native-kv-create-set", "Create Set", Kind::Set),
        ("native-kv-create-zset", "Create ZSet", Kind::ZSet),
    ] {
        buttons = buttons.child(action(key, label, theme, move |s, tx| {
            let Some(vm) = current(s) else { return };
            let Some((route, db)) = route(vm) else { return };
            vm.typed_create.notice = None;
            vm.typed_create.draft = Some(Draft {
                kind, route, db, key: TextEdit::new(""), primary: TextEdit::new(""),
                secondary: TextEdit::new(if kind == Kind::ZSet { "0" } else { "" }),
                reviewed: None, invalid: false,
            });
            tx.focus("native-kv-typed-create-key", tx.by_keys());
        }));
    }
    Some(root.child(buttons))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_preserves_exact_text_and_rejects_unbounded_or_nonfinite_values() {
        let field = KvCreateKeyValue::Hash { field: " f ".into(), value: "".into() };
        assert!(field.is_valid_for(" exact key "));
        assert!(!field.is_valid_for(""));
        assert!(!field.is_valid_for(&"字".repeat(400)));
        assert!(!KvCreateKeyValue::Set { member: "\n".into() }.is_valid_for("key"));
        for score in ["NaN", "-inf", "1e999", " 1", ""] {
            assert!(!KvCreateKeyValue::ZSet { member: "member".into(), score: score.into() }.is_valid_for("key"));
        }
        let zset = KvCreateKeyValue::ZSet { member: "".into(), score: "-2.125".into() };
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
