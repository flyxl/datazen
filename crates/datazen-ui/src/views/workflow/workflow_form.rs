//! Port of `packages/frontend/src/windows/workflow/WorkflowForm.tsx` (T070's
//! split scope: the visual workflow editor form — the draft model it exports,
//! the field/variable/step editors, the command-input schema editor and the
//! two footer variants).
//!
//! React renders one controlled form over a [`WorkflowDraft`]: every edit
//! rebuilds the draft and calls `onDraftChange`. In immediate mode the draft
//! lives in the host's `S` and every control mutates it through
//! [`WorkflowFormSlots::draft_mut`] — the whole-draft replacement and the
//! partial mutation are the same single-owner edit.
//!
//! # What landed with which task (honest seams)
//!
//! - **The page mount** (`WorkflowPage.tsx`) is T147. This task wires the
//!   state (`AppState::workflow_draft` + the form caches + the slots
//!   constructor in `schema_workflows_state.rs`) and proves it with probes
//!   that drive the real `AppState`. The pre-parity lite editor keeps the
//!   `workflow-form` / `step-up-*` / `step-down-*` keys the workspace-tabs
//!   tests pin, so this form roots at `workflow-form-root` — T147 swaps the
//!   whole edit pane and may reclaim the shorter key then.
//! - **SQL editing**: the query frame binds a plain multiline Native
//!   text control to the draft. SQL-language tooling and the command
//!   input frame remain separate from this query editing path.
//! - **The loaders** React drives through effects — `driverCommands` per
//!   command connection, `listDatabasesDedicated` per multi-db connection
//!   (T467), the `aiCommands.workflowGet` hydrate for editing a saved
//!   workflow — are host-side seams: the host fills
//!   `workflow_form_commands` / `workflow_form_databases` and the form
//!   renders them. The pure halves the effects compute live here and are
//!   tested: [`multi_db_connections`] (the memo) and
//!   [`auto_fill_single_databases`] (the single-database fill rule).
//! - **`rememberWorkflowDraft`** (`draftBridge.ts`, T484) is a page-level
//!   cross-window bridge; not ported.
//! - **JSON textareas**: kit `TextArea` has no font slot, so the
//!   `font-mono` typeface of React's JSON boxes is not reproduced (the
//!   geometry — `min-h-[80px]`, border, radius — is). React's array/object
//!   textareas are controlled and snap back to the last valid
//!   serialization on a failed parse; the port keeps the raw text visible
//!   (like React's own raw fallback textarea) while the *data* path stays
//!   identical: only JSON that parses lands in the draft's `input`.
//! - **The step-header selects' `!h-7`** override (28pt) happens to be the
//!   kit field trigger's own height, so no override is needed; the
//!   `!h-8` selects (32pt) are set explicitly after the build.
//! - **The icon-only remove buttons** are unnamed in React; the port names
//!   them for the screen reader with the existing `common.delete` /
//!   `workflows.form.removeStep` keys.
//!
//! # Immediate-mode state
//!
//! React keeps per-row `useState`s; the port's `S` holds: the draft, the one
//! open listbox ([`WorkflowFormSelect`] — React's `ui/Select` keeps its own
//! open state, and closing on a choice is the form's handler's job, which
//! every `on_choose` here reproduces), the command-input text areas
//! ([`WorkflowFormSlots::input_edits`], keyed `step<i>.<field>` /
//! `step<i>.raw` — React's `CommandInputEditor` locals, reset by the
//! command/connection choice and the type switch exactly where React's
//! `useEffect([definition?.id])` resets them), and the loaded command /
//! database caches.
//!
//! ## Keys (prefix `workflow-form`)
//!
//! | part | key |
//! |------|-----|
//! | root | `workflow-form-root` |
//! | compact title | `workflow-form-compact-title` |
//! | id / name / description fields | `workflow-form-id` / `-name` / `-description` |
//! | connection select + hint | `workflow-form-connection` / `-connection-hint` |
//! | database select / loading / hint | `workflow-form-database` / `-database-loading` / `-database-hint` |
//! | schedule box / checkbox / interval / hint | `workflow-form-schedule` / `-schedule-enabled` / `-schedule-interval` / `-schedule-hint` |
//! | variables label / add | `workflow-form-variables-label` / `workflow-form-add-variable` |
//! | variable row parts | `workflow-form-variable-<i>` + `-name` / `-type` / `-description` / `-required` / `-remove` |
//! | steps label / add | `workflow-form-steps-label` / `workflow-form-add-step` |
//! | step card / head / id / type / connection / database / remove | `workflow-form-step-<i>` + `-head` / `-id` / `-type` / `-connection` / `-database` / `-remove` |
//! | command select / description | `workflow-form-step-<i>-command` / `-command-description` |
//! | command input editor | `workflow-form-step-<i>-input` (+ `-input-<field>`, `-input-raw`) |
//! | query SQL frame (React `workflow-sql-editor`) | `workflow-form-step-<i>-sql` |
//! | command SQL frame (React `command-sql-editor`) | `workflow-form-step-<i>-input-sql-editor` |
//! | AI prompt | `workflow-form-step-<i>-prompt` |
//! | compact footer | `workflow-form-save` / `workflow-form-cancel` |
//!
//! The kit appends `-trigger` to a select's key for its combobox and keys
//! the listbox rows `option<i>`.

use crate::ui::button::{self, KeyedButton};
use crate::ui::typography::KitText;
use std::collections::{BTreeMap, BTreeSet};

use rune::{col, icon, text, El, TextEdit, TextStyle, Tx};
use rune_kit::{ButtonVariant, Kit};

use crate::i18n::t;
use crate::icons::ICON_TRASH;
use crate::ui::field::TextField;
use crate::ui::kit::{kit, KitBorder};
use crate::ui::select::Select;
use crate::ui::toggle::Checkbox;
use crate::views::workflow::editor_action_bar::workflow_editor_action_bar;

// ── geometry constants (Tailwind → points) ─────────────────────────────────

/// The page variant's `space-y-4`.
const PAGE_GAP: f32 = 16.0;
/// The compact variant's `space-y-2`.
const COMPACT_GAP: f32 = 8.0;
/// `p-3` (compact box, schedule box, step cards).
const PAD_3: f32 = 12.0;
/// `px-6` / `pt-6` (page variant).
const PAGE_PAD_X: f32 = 24.0;
const PAGE_PAD_TOP: f32 = 24.0;
/// `max-w-3xl`.
const PAGE_MAX_W: f32 = 768.0;
/// The `h-8` text input.
const INPUT_H: f32 = 32.0;
/// The SQL frame's `h-36`.
const SQL_FRAME_H: f32 = 144.0;

/// React's `text-xs` label rows (`text-fg-muted`).
fn label_style(k: &Kit) -> TextStyle {
    k.ty.text_xsmall
}

/// React's `text-[11px]` hint lines.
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
// ── the form's `S`-side state contract ────────────────────────────────────

/// Only the listbox with this identity may be open. Choosing an item closes it.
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

/// Where the form's state lives in the host's `S` (function pointers, the
/// [`crate::views::workflow::execution_result_panel::StepUiSlots`] pattern
/// scaled to the form's interaction count). `Copy` without an `S` bound —
/// every field is a function pointer.
impl<S: 'static> Clone for WorkflowFormSlots<S> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<S: 'static> Copy for WorkflowFormSlots<S> {}

pub struct WorkflowFormSlots<S: 'static> {
    /// The controlled draft (React's `draft` prop).
    pub draft: fn(&S) -> &WorkflowDraft,
    /// Every edit (React's `onDraftChange`).
    pub draft_mut: fn(&mut S) -> &mut WorkflowDraft,
    /// The one open listbox.
    pub open: fn(&S) -> Option<WorkflowFormSelect>,
    pub set_open: fn(&mut S, Option<WorkflowFormSelect>),
    /// The command-input text areas' editing state (React's
    /// `CommandInputEditor` locals), keyed `step<i>.<field>` / `step<i>.raw`
    /// — the write side (an `entry().or_default()` while editing).
    pub input_edits: fn(&mut S) -> &mut BTreeMap<String, TextEdit>,
    /// The same map's read side: the render seeds each text area from the
    /// entry it finds (the build only holds `&S`).
    pub input_edits_read: fn(&S) -> &BTreeMap<String, TextEdit>,
    /// React's `commandsByConnection` / `loadingCommands` (the loaded
    /// command lists — the loader itself is a host-side seam).
    pub commands: fn(&S) -> &BTreeMap<String, Vec<WorkflowCommandDefinition>>,
    pub commands_loading: fn(&S) -> &BTreeSet<String>,
    /// React's `databasesByConn` / `loadingDatabases`.
    pub databases: fn(&S) -> &BTreeMap<String, Vec<String>>,
    pub databases_loading: fn(&S) -> &BTreeSet<String>,
    /// React's `onSave` / `onCancel` props.
    pub on_save: fn(&mut S),
    pub on_cancel: fn(&mut S),
}

impl<S: 'static> WorkflowFormSlots<S> {
    fn database_names<'a>(self, s: &'a S, connection: &str) -> &'a [String] {
        (self.databases)(s)
            .get(connection)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}

/// The two React layout variants: `compact` fits the AI panel sidebar, `page`
/// is the full workflow window editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkflowFormVariant {
    Page,
    Compact,
}

/// The workflow form.
pub struct WorkflowForm<'a, S: 'static> {
    editing_id: Option<&'a str>,
    native_create: bool,
    editable_saved_variable_metadata: bool,
    renamable_saved_variables: &'a [usize],
    removable_saved_variables: &'a [usize],
    original_variable_count: Option<usize>,
    allow_saved_variable_append: bool,
    saved_steps: &'a [datazen_ui_api::native_workflow_edit::Step],
    connections: &'a [WorkflowConnectionOption],
    variant: WorkflowFormVariant,
    show_action_bar: bool,
    query_key_owner: Option<fn(&S) -> bool>,
    query_format_key: Option<fn(&mut S, usize, &rune::KeyEvent, &mut Tx) -> bool>,
    query_field_changed: Option<fn(&mut S, usize)>,
    slots: WorkflowFormSlots<S>,
}

impl<'a, S: 'static> WorkflowForm<'a, S> {
    /// The form over `connections` (React's `connections` prop; the draft
    /// itself is `S`-side via the slots).
    pub fn new(connections: &'a [WorkflowConnectionOption], slots: WorkflowFormSlots<S>) -> Self {
        Self {
            editing_id: None,
            native_create: false,
            saved_steps: &[],
            editable_saved_variable_metadata: false,
            renamable_saved_variables: &[],
            removable_saved_variables: &[],
            original_variable_count: None,
            allow_saved_variable_append: false,
            connections,
            variant: WorkflowFormVariant::Page,
            show_action_bar: true,
            query_key_owner: None,
            query_format_key: None,
            query_field_changed: None,
            slots,
        }
    }

    crate::ui::setters! {
        /// React's `editingId` prop (disables the id field, titles the compact
        /// header).
        pub editing_id: Option<&'a str>;
        /// React's `variant` prop.
        pub variant: WorkflowFormVariant;
        /// React's `showActionBar` prop: `false` when the page-level shared bar
        /// (a sibling, T019's port) is used instead.
        pub show_action_bar: bool;
        pub(super) native_create: bool;
    }

    pub(super) fn lock_saved_step_ids(
        mut self,
        steps: &'a [datazen_ui_api::native_workflow_edit::Step],
    ) -> Self {
        self.saved_steps = steps;
        self
    }

    crate::ui::setters! {
        pub(super) allow_saved_variable_append: bool;
    }

    pub(super) fn removable_saved_variables(
        mut self,
        rows: &'a [usize],
        count: Option<usize>,
    ) -> Self {
        self.removable_saved_variables = rows;
        self.original_variable_count = count;
        self
    }

    crate::ui::setters! {
        pub(super) renamable_saved_variables: &'a [usize];
        pub(super) editable_saved_variable_metadata: bool;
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

    /// Builds a standalone form with its own overlay layer.
    pub fn build(&self, s: &S, dark: bool) -> El {
        let mut layer = Vec::new();
        let form = self.build_into_layer(s, dark, &mut layer);
        rune_kit::root(form, layer)
    }

    /// Builds intrinsic-height form content inside an existing scroll viewport.
    /// Mount its anchored selects in the caller's layer outside that viewport.
    pub(super) fn build_into_layer(&self, s: &S, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let draft = (self.slots.draft)(s);
        let compact = self.variant == WorkflowFormVariant::Compact;
        let mut root = if compact {
            // `space-y-2 border border-edge rounded-md p-3 bg-surface w-full`
            crate::ui::layout::full_column("workflow-form-root")
                .shrink()
                .gap(COMPACT_GAP)
                .framed(k, k.radius.md, k.c.bg_base)
                .padding(PAD_3)
        } else {
            // `w-full max-w-3xl mx-auto px-6 pt-6 space-y-4`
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

        // ── id / name (a two-column grid on the page variant) ──
        let slots = self.slots;
        let field = |label: &str, hint: &str, input: TextField<'_>| {
            col()
                .gap(4.0)
                .grow(1.0)
                .min_w(0.0)
                .child(muted_label(k, label))
                .child(
                    input
                        .outlined(k, k.radius.sm)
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
            TextField::new("workflow-form-id", &draft.id)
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
            TextField::new("workflow-form-name", &draft.name)
                .on_edit(move |s: &mut S| &mut (slots.draft_mut)(s).name),
        );
        if compact {
            root = root.child(id_field).child(name_field);
        } else {
            // `grid grid-cols-2 gap-4`
            root = root.child(
                crate::ui::layout::full_row("workflow-form-id-name")
                    .gap(PAGE_GAP)
                    .child(id_field)
                    .child(name_field),
            );
        }

        // ── description ──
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
                    TextField::new("workflow-form-description", &draft.description)
                        .outlined(k, k.radius.sm)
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
            if !self.native_create {
                root = root.child(self.schedule_box(s, k, dark));
            }
        }

        root = root.child(self.variables_section(s, k, dark, layer));
        root = root.child(self.steps_section(s, k, dark, layer));

        if compact {
            // React's compact footer: `flex justify-end gap-2 pt-1`.
            root = root.child(self.compact_footer(s, k));
        } else if self.show_action_bar {
            // React's default: the shared bottom bar (T019's port) with the
            // form's own callbacks. The disabled rule is the compact
            // footer's (id/name/steps presence) — the lite page's use of
            // the bar passes its own.
            root = root.child(workflow_editor_action_bar::<S>(
                "workflow-form-save",
                compact_save_disabled(draft),
                self.slots.on_save,
                self.slots.on_cancel,
                dark,
            ));
        }

        root
    }

    // ── the compact footer (React's inline Save/Cancel) ────────────────────

    fn compact_footer(&self, s: &S, k: &Kit) -> El {
        let draft = (self.slots.draft)(s);
        let slots = self.slots;
        // `flex justify-end gap-2 pt-1` with a small primary + secondary.
        crate::ui::layout::full_row("workflow-form-footer")
            .shrink()
            .justify_end()
            .gap(8.0)
            .pt(4.0)
            .child(
                button::small(t("common.save").to_owned(), ButtonVariant::Contrast)
                    .disabled(compact_save_disabled(draft))
                    .on_press(move |s: &mut S| (slots.on_save)(s))
                    .build_keyed(k, "workflow-form-save"),
            )
            .child(
                button::small(t("common.cancel").to_owned(), ButtonVariant::Outline)
                    .on_press(move |s: &mut S| (slots.on_cancel)(s))
                    .build_keyed(k, "workflow-form-cancel"),
            )
    }
}

// ── row builders (free functions to keep `impl` thin) ─────────────────────

/// React's label rows: `text-xs text-fg-muted block mb-1`.
fn muted_label(k: &Kit, label: &str) -> El {
    k.muted_text(label.to_owned(), label_style(k))
}

/// React's `text-accent text-xs hover:underline` button (an add-variable /
/// add-step link): a small named button row in the accent ink.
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
            // Preserve stock Space/pointer behavior; React buttons also
            // activate on plain Return when the button itself has focus.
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

/// Keep a new Query editable even when a removed/original row occupied a
/// positional default such as step3.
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

/// The command-input text area at `key`, created empty on first edit (the
/// build seeds the model from the draft's serialization instead).
pub(super) fn input_edit_at<'a, S: 'static>(
    s: &'a mut S,
    slots: WorkflowFormSlots<S>,
    key: &str,
) -> &'a mut TextEdit {
    (slots.input_edits)(s)
        .entry(key.to_owned())
        .or_insert_with(|| TextEdit::new(String::new()))
}

/// Drops the step's input-editor text state — the port's equivalent of the
/// `useEffect([definition?.id])` reset in React's `CommandInputEditor`,
/// called wherever React changes the definition the editor shows (command
/// choice, connection choice, type switch, step removal).
fn clear_step_input_edits<S: 'static>(s: &mut S, slots: WorkflowFormSlots<S>, i: usize) {
    let prefix = format!("step{i}.");
    (slots.input_edits)(s).retain(|key, _| !key.starts_with(&prefix));
}

/// The lucide Trash2 remove button (`h-3.5 w-3.5` = 14pt icon): a small
/// icon-only button named for the screen reader (React leaves it unnamed —
/// the port names it with the existing remove/delete keys).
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

/// Selection snapshot for a point-menu action on the currently mounted
/// workflow query field. This is a pure guard; no menu is mounted by it.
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
