
use crate::ui::prelude::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use rune::TextEdit;

use crate::icons::ICON_TRASH;
use crate::ui::select::Select;
use crate::ui::toggle::Checkbox;


const PAGE_GAP: f32 = 16.0;
const COMPACT_GAP: f32 = 8.0;
const PAD_3: f32 = 12.0;
const PAGE_PAD_X: f32 = 24.0;
const PAGE_PAD_TOP: f32 = 24.0;
const PAGE_MAX_W: f32 = 768.0;
const INPUT_H: f32 = 32.0;
const SQL_FRAME_H: f32 = 144.0;

fn label_style(k: &Kit) -> TextStyle {
    k.ty.text_xsmall
}

fn hint_style(k: &Kit) -> TextStyle {
    TextStyle {
        size: 11.0,
        ..k.ty.ui
    }
}

mod command;
mod draft;
mod rows;

pub use draft::*;
mod page;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkflowFormSelect {
    Connection,
    Database,
    VariableType(usize),
    StepType(usize),
    StepConnection(usize),
    StepDatabase(usize),
    StepCommand(usize),
}

impl<S: 'static> Clone for WorkflowFormSlots<S> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<S: 'static> Copy for WorkflowFormSlots<S> {}

pub struct WorkflowFormSlots<S: 'static> {
    pub draft: fn(&S) -> &WorkflowDraft,
    pub draft_mut: fn(&mut S) -> &mut WorkflowDraft,
    pub open: fn(&S) -> Option<WorkflowFormSelect>,
    pub set_open: fn(&mut S, Option<WorkflowFormSelect>),
    pub input_edits: fn(&mut S) -> &mut BTreeMap<String, TextEdit>,
    pub input_edits_read: fn(&S) -> &BTreeMap<String, TextEdit>,
    pub commands: for<'a> fn(&'a S, &str) -> &'a [WorkflowCommandDefinition],
    pub databases: fn(&S) -> &BTreeMap<String, Vec<String>>,
    pub databases_loading: fn(&S) -> &BTreeSet<String>,
}

impl<S: 'static> WorkflowFormSlots<S> {
    fn database_names<'a>(self, s: &'a S, connection: &str) -> &'a [String] {
        (self.databases)(s)
            .get(connection)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}

pub enum WorkflowFormVariant<S: 'static> {
    Page,
    Compact {
        on_save: fn(&mut S),
        on_cancel: fn(&mut S),
    },
}

pub(crate) struct SavedWorkflowRules {
    pub(crate) step_ids: Rc<[String]>,
    pub(crate) variable_count: usize,
    pub(crate) can_edit_variable_metadata: bool,
    pub(crate) renamable_variables: Vec<usize>,
    pub(crate) removable_variables: Vec<usize>,
    pub(crate) can_append_variable: bool,
    pub(crate) schedule_enabled: bool,
    pub(crate) schedule_interval_secs: Option<u64>,
}

pub struct WorkflowForm<'a, S: 'static> {
    editing_id: Option<&'a str>,
    native_create: bool,
    saved_rules: Option<&'a SavedWorkflowRules>,
    connections: &'a [WorkflowConnectionOption],
    variant: WorkflowFormVariant<S>,
    query_key_owner: Option<fn(&S) -> bool>,
    query_format_key: Option<fn(&mut S, usize, &rune::KeyEvent, &mut Tx) -> bool>,
    query_field_changed: Option<fn(&mut S, usize)>,
    slots: WorkflowFormSlots<S>,
}

impl<'a, S: 'static> WorkflowForm<'a, S> {
    pub fn new(connections: &'a [WorkflowConnectionOption], slots: WorkflowFormSlots<S>) -> Self {
        Self {
            editing_id: None,
            native_create: false,
            saved_rules: None,
            connections,
            variant: WorkflowFormVariant::Page,
            query_key_owner: None,
            query_format_key: None,
            query_field_changed: None,
            slots,
        }
    }

    crate::ui::setters! {
        pub editing_id: Option<&'a str>;
        pub variant: WorkflowFormVariant<S>;
        pub(super) native_create: bool;
        pub(super) saved_rules: Option<&'a SavedWorkflowRules>;
    }

    fn has_saved_steps(&self) -> bool {
        self.saved_rules
            .is_some_and(|rules| !rules.step_ids.is_empty())
    }

    pub(super) fn query_keys(
        mut self,
        owner: fn(&S) -> bool,
        format: fn(&mut S, usize, &rune::KeyEvent, &mut Tx) -> bool,
        changed: fn(&mut S, usize),
    ) -> Self {
        self.query_key_owner = Some(owner);
        self.query_format_key = Some(format);
        self.query_field_changed = Some(changed);
        self
    }

    pub fn build(&self, s: &S, dark: bool) -> El {
        let mut layer = Vec::new();
        let form = self.build_into_layer(s, dark, &mut layer);
        rune_kit::root(form, layer)
    }

    pub(super) fn build_into_layer(&self, s: &S, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let draft = (self.slots.draft)(s);
        let compact = matches!(&self.variant, WorkflowFormVariant::Compact { .. });
        let mut root = if compact {
            crate::ui::layout::full_column("workflow-form-root")
                .shrink()
                .gap(COMPACT_GAP)
                .framed(k, k.radius.md, k.c.bg_base)
                .padding(PAD_3)
        } else {
            crate::ui::layout::full_column("workflow-form-root")
                .max_w(PAGE_MAX_W)
                .gap(PAGE_GAP)
                .px(PAGE_PAD_X)
                .pt(PAGE_PAD_TOP)
                .self_center()
        };

        if compact {
            root = root.child(
                k.base_text(
                    if self.editing_id.is_some() {
                        t("workflows.edit")
                    } else {
                        t("workflows.create")
                    },
                    k.ty.ui_medium,
                )
                .key("workflow-form-compact-title"),
            );
        }

        let slots = self.slots;
        let field = |label: &str, hint: &str, input: TextField<'_>| {
            col()
                .gap(4.0)
                .flex_width()
                .child(muted_label(k, label))
                .child(
                    input
                        .height(INPUT_H)
                        .placeholder(if compact { hint } else { "" })
                        .build(dark),
                )
        };
        let id_field = field(
            if compact {
                t("workflows.form.id")
            } else {
                "ID"
            },
            t("workflows.form.idPlaceholder"),
            TextField::standard("workflow-form-id", &draft.id)
                .disabled(self.editing_id.is_some())
                .on_edit(move |s: &mut S| &mut (slots.draft_mut)(s).id),
        );
        let name_field = field(
            if compact {
                t("workflows.form.name")
            } else {
                t("workflows.name")
            },
            t("workflows.form.namePlaceholder"),
            TextField::standard("workflow-form-name", &draft.name)
                .on_edit(move |s: &mut S| &mut (slots.draft_mut)(s).name),
        );
        if compact {
            root = root.child(id_field).child(name_field);
        } else {
            root = root.child(
                crate::ui::layout::full_row("workflow-form-id-name")
                    .gap(PAGE_GAP)
                    .child(id_field)
                    .child(name_field),
            );
        }

        root = root.child(
            col()
                .gap(4.0)
                .child(muted_label(
                    k,
                    if compact {
                        t("workflows.form.description")
                    } else {
                        t("workflows.description")
                    },
                ))
                .child(
                    TextField::standard("workflow-form-description", &draft.description)
                        .height(INPUT_H)
                        .placeholder(if compact {
                            t("workflows.form.descriptionPlaceholder")
                        } else {
                            ""
                        })
                        .on_edit(move |s: &mut S| &mut (slots.draft_mut)(s).description)
                        .build(dark),
                ),
        );

        if !compact {
            root = root.child(self.page_connection_section(s, k, dark, layer));
            root.push_if(!self.native_create, || self.schedule_box(s, k, dark));
        }

        root = root.child(self.variables_section(s, k, dark, layer));
        root = root.child(self.steps_section(s, k, dark, layer));

        if let WorkflowFormVariant::Compact { on_save, on_cancel } = &self.variant {
            root = root.child(Self::compact_footer(
                k,
                compact_save_disabled(draft),
                *on_save,
                *on_cancel,
            ));
        }
        root
    }

    fn compact_footer(
        k: &Kit,
        save_disabled: bool,
        on_save: fn(&mut S),
        on_cancel: fn(&mut S),
    ) -> El {
        crate::ui::layout::full_row("workflow-form-footer")
            .shrink()
            .justify_end()
            .gap(8.0)
            .pt(4.0)
            .child(
                button::small(t("common.save").to_owned(), ButtonVariant::Contrast)
                    .disabled(save_disabled)
                    .on_press(on_save)
                    .build_keyed(k, "workflow-form-save"),
            )
            .child(
                button::small(t("common.cancel").to_owned(), ButtonVariant::Outline)
                    .on_press(on_cancel)
                    .build_keyed(k, "workflow-form-cancel"),
            )
    }
}


fn muted_label(k: &Kit, label: &str) -> El {
    k.muted_text(label.to_owned(), label_style(k))
}

fn accent_text_button<S: 'static>(
    k: &Kit,
    key: &'static str,
    label: &str,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let on_press = std::rc::Rc::new(on_press);
    let pointer_or_space = on_press.clone();
    crate::ui::button::action(key, label.to_owned())
        .radius(crate::ui::BUTTON_RADIUS)
        .focus_ring(2.0, 2.0, k.c.border_focus)
        .hover(k.c.hover)
        .px(2.0)
        .on_press(move |s: &mut S| pointer_or_space(s))
        .on_key(move |s: &mut S, event, tx| {
            if event.key != rune::Key::Enter
                || event.mods != rune::Mods::default()
                || !tx.by_keys()
                || tx.focused() != Some(key)
            {
                return false;
            }
            if !tx.key_repeat() {
                on_press(s);
            }
            true
        })
        .child(k.accent_text(label.to_owned(), label_style(k)))
}

fn new_protected_query_step(
    steps: &[WorkflowStepDraft],
    original_ids: &[String],
) -> WorkflowStepDraft {
    let mut index = steps.len() + 1;
    loop {
        let id = format!("step{index}");
        if !original_ids.contains(&id) && !steps.iter().any(|step| step.id.text == id) {
            return WorkflowStepDraft::query(&id);
        }
        index += 1;
    }
}

pub(super) fn input_edit_at<'a, S: 'static>(
    s: &'a mut S,
    slots: WorkflowFormSlots<S>,
    key: &str,
) -> &'a mut TextEdit {
    (slots.input_edits)(s)
        .entry(key.to_owned())
        .or_insert_with(|| TextEdit::new(String::new()))
}

pub(super) fn input_edit_view<'a, S: 'static>(
    s: &'a S,
    slots: WorkflowFormSlots<S>,
    key: &str,
    seed: impl FnOnce() -> String,
) -> std::borrow::Cow<'a, TextEdit> {
    match (slots.input_edits_read)(s).get(key) {
        Some(edit) => std::borrow::Cow::Borrowed(edit),
        None => std::borrow::Cow::Owned(TextEdit::new(seed())),
    }
}

pub(super) fn input_edit_text<'a, S: 'static>(
    s: &'a S,
    slots: WorkflowFormSlots<S>,
    key: &str,
) -> &'a str {
    (slots.input_edits_read)(s)
        .get(key)
        .map(|edit| edit.text.as_str())
        .unwrap_or_default()
}

fn clear_step_input_edits<S: 'static>(s: &mut S, slots: WorkflowFormSlots<S>, i: usize) {
    let prefix = format!("step{i}.");
    (slots.input_edits)(s).retain(|key, _| !key.starts_with(&prefix));
}

fn trash_button<S: 'static>(
    k: &Kit,
    key: String,
    label: &str,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    crate::ui::button::action(key, label.to_owned())
        .radius(crate::ui::BUTTON_RADIUS)
        .focus_ring(2.0, 2.0, k.c.border_focus)
        .hover(k.c.hover)
        .padding(4.0)
        .center_y()
        .on_press(on_press)
        .child(icon(&ICON_TRASH, 14.0).color(k.c.danger.fg))
}

pub(crate) struct WorkflowQueryStepOwner {
    mount: WorkflowEditLease,
    step: WorkflowEditLease,
    row: usize,
    sql: String,
    anchor: usize,
    focus: usize,
}

impl WorkflowQueryStepOwner {
    pub(crate) fn capture(draft: &WorkflowDraft, row: usize) -> Option<Self> {
        let step = draft.steps.get(row)?;
        if step.kind != WorkflowStepKind::Query || step.sql.is_composing() {
            return None;
        }
        let owner = Self {
            mount: draft.visual_mount.clone(),
            step: step.edit_lease.clone(),
            row,
            sql: step.sql.text.clone(),
            anchor: step.sql.anchor,
            focus: step.sql.focus,
        };
        owner.owns(draft).then_some(owner)
    }

    pub(crate) fn owns(&self, draft: &WorkflowDraft) -> bool {
        if !self.mount.same_opening(&draft.visual_mount) {
            return false;
        }
        let mut matching = draft
            .steps
            .iter()
            .enumerate()
            .filter(|(_, step)| self.step.same_opening(&step.edit_lease));
        let Some((row, step)) = matching.next() else {
            return false;
        };
        matching.next().is_none()
            && row == self.row
            && step.kind == WorkflowStepKind::Query
            && !step.sql.is_composing()
            && step.sql.text == self.sql
            && step.sql.anchor == self.anchor
            && step.sql.focus == self.focus
    }
}

#[cfg(test)]
mod query_step_owner_tests {
    use super::*;

    #[test]
    fn ordinal_and_editable_id_alone_never_select_a_workflow_query() {
        let mut draft = WorkflowDraft::empty();
        draft.steps.push(WorkflowStepDraft::query("step1"));
        let target = WorkflowQueryStepOwner::capture(&draft, 1).unwrap();
        assert!(target.owns(&draft));

        draft.steps.swap(0, 1);
        assert!(!target.owns(&draft));
        draft.steps.swap(0, 1);
        let duplicate = draft.steps[1].clone();
        draft.steps.push(duplicate);
        assert!(!target.owns(&draft));
        assert!(WorkflowQueryStepOwner::capture(&draft, 1).is_none());
        draft.steps.pop();

        draft.steps.remove(1);
        draft.steps.push(WorkflowStepDraft::query("step1"));
        assert!(!target.owns(&draft));
    }

    #[test]
    fn mount_and_text_selection_must_still_be_exact() {
        let mut draft = WorkflowDraft::empty();
        draft.steps[0].sql = TextEdit::new("SELECT '多隆';");
        let len = draft.steps[0].sql.text.len();
        draft.steps[0].sql.set_selection(len, 0);
        let target = WorkflowQueryStepOwner::capture(&draft, 0).unwrap();
        draft.steps[0].sql.set_selection(0, len);
        assert!(
            !target.owns(&draft),
            "selection direction identifies the snapshot"
        );
        draft.steps[0].sql.set_selection(len, 0);
        draft.steps[0].sql.text.push(' ');
        assert!(!target.owns(&draft));
        draft.steps[0].sql.text.pop();
        assert!(target.owns(&draft));
        draft.retire_visual_mount();
        assert!(
            !target.owns(&draft),
            "returning to an identical body is still a fresh mount"
        );
    }

    #[test]
    fn ime_preedit_refuses_existing_and_new_step_requests() {
        let mut draft = WorkflowDraft::empty();
        let old = WorkflowQueryStepOwner::capture(&draft, 0).unwrap();
        let _ = draft.steps[0]
            .sql
            .ime(&rune::Ime::Preedit("候補".into(), None, Vec::new()));
        assert!(draft.steps[0].sql.is_composing());
        assert!(!old.owns(&draft));
        assert!(WorkflowQueryStepOwner::capture(&draft, 0).is_none());
    }
}

#[cfg(test)]
#[test]
fn protected_saved_add_produces_query_with_non_reserved_id() {
    let draft = [WorkflowStepDraft::query("step2")];
    let original = vec!["step3".to_owned()];
    let added = new_protected_query_step(&draft, &original);
    assert_eq!(added.kind, WorkflowStepKind::Query);
    assert_eq!(added.id.text, "step4");
}
