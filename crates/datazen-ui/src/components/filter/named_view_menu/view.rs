//! Rendering half of the `NamedViewMenu` port; see the parent module.

use crate::ui::button::{self, KeyedButton};
use crate::ui::layout;
use crate::ui::typography;
use crate::ui::typography::KitText;
use std::rc::Rc;

use rune::{col, el, icon, row, El, Key, KeyEvent, TextEdit, Tx};
use rune_kit::{ButtonVariant, Kit};

use crate::i18n::t;
use crate::icons::{ICON_BOOKMARK, ICON_CHEVRON_DOWN, ICON_TRASH};
use crate::ui::field::TextField;
use crate::ui::kit::{kit, KitBorder};

use super::{
    is_name_taken, normalize_view_name, scoped, MenuState, NamedView, NamedViewAction, NamedViewVm,
};

// ---- Rendering ---------------------------------------------------------------------------------

type ActionFn<S> = Rc<dyn Fn(&mut S, NamedViewAction, &mut Tx)>;
type EditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>;

fn press<S: 'static>(
    f: &Option<ActionFn<S>>,
    a: NamedViewAction,
) -> impl Fn(&mut S, &mut Tx) + Clone {
    let f = f.clone();
    move |s: &mut S, tx: &mut Tx| {
        if let Some(cb) = &f {
            cb(s, a.clone(), tx);
        }
    }
}

fn bind<S: 'static>(f: &Option<EditFn<S>>) -> Option<EditFn<S>> {
    f.clone()
}

/// Builder for the ported component. The host keeps [`NamedViewVm`] in `S`;
/// text drafts are bound through accessors so Rune can route keystrokes.
pub struct NamedViewMenu<'a, S: 'static> {
    vm: &'a NamedViewVm,
    name_edit: Option<EditFn<S>>,
    rename_edit: Option<EditFn<S>>,
    on_action: Option<ActionFn<S>>,
}

impl<'a, S: 'static> NamedViewMenu<'a, S> {
    pub fn new(vm: &'a NamedViewVm) -> Self {
        Self {
            vm,
            name_edit: None,
            rename_edit: None,
            on_action: None,
        }
    }

    pub fn on_name_edit(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        self.name_edit = Some(Rc::new(rune::edit_access(f)));
        self
    }

    pub fn on_rename_edit(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        self.rename_edit = Some(Rc::new(rune::edit_access(f)));
        self
    }

    pub fn on_action(mut self, f: impl Fn(&mut S, NamedViewAction) + 'static) -> Self {
        self.on_action = Some(Rc::new(move |state, action, _| f(state, action)));
        self
    }

    pub(crate) fn on_action_tx(
        mut self,
        f: impl Fn(&mut S, NamedViewAction, &mut Tx) + 'static,
    ) -> Self {
        self.on_action = Some(Rc::new(f));
        self
    }

    pub fn build(self, dark: bool) -> El {
        layout::flexible_stack("named-view-menu", 4.0)
            .child(self.trigger(dark))
            .children(self.panel(dark))
    }

    pub(crate) fn trigger(&self, dark: bool) -> El {
        let k = kit(dark);
        let trigger_label = t("filter.view.savedViews");
        let open = self.vm.state.is_open();
        let trigger = crate::ui::button::hinted_action("named-view-trigger", trigger_label)
            .h(28.0)
            .px(6.0)
            .gap(4.0)
            .center_y()
            .radius(crate::ui::BUTTON_RADIUS)
            .hover(k.c.surface_raised)
            .expanded(open)
            .on_press_tx(press(&self.on_action, NamedViewAction::Trigger))
            .child(icon(&ICON_BOOKMARK, 14.0).color(k.c.text_faint))
            .child(typography::faint_caption(k, trigger_label))
            .child(icon(&ICON_CHEVRON_DOWN, 12.0).color(k.c.text_muted));

        crate::ui::dialog::focused_enter(
            trigger,
            "named-view-trigger".to_owned(),
            press(&self.on_action, NamedViewAction::Trigger),
        )
    }

    pub(crate) fn panel(&self, dark: bool) -> Option<El> {
        let k = kit(dark);
        let vm = self.vm;
        if !vm.state.is_open() {
            return None;
        }

        let mut panel = col()
            .key("named-view-panel")
            .label(vm.state.as_str())
            .w(288.0)
            .min_w(0.0)
            .gap(6.0)
            .padding(8.0)
            .framed(k, 6.0, k.c.surface_base);

        match vm.state {
            MenuState::Loading => {
                panel = panel.child(
                    typography::caption(k, t("common.loading"))
                        .key("named-view-loading")
                        .px(8.0)
                        .py(12.0),
                );
            }
            MenuState::Importing => {
                panel = panel.child(
                    typography::caption(k, t("filter.view.import"))
                        .key("named-view-importing")
                        .px(8.0)
                        .py(12.0),
                );
            }
            MenuState::Error => {
                panel = panel.child(
                    typography::error_caption(k, vm.error.clone())
                        .key("named-view-error")
                        .min_w(0.0)
                        .wrap(),
                );
                panel = panel.child(kit_button(
                    k,
                    "named-view-retry",
                    t("common.retry"),
                    false,
                    &self.on_action,
                    NamedViewAction::Retry,
                ));
            }
            MenuState::Naming => {
                panel = panel.child(
                    typography::caption(k, t("filter.view.nameLabel")).key("named-view-name-label"),
                );
                let mut name_field = TextField::new("named-view-name-input", &vm.name)
                    .pad_x(8.0)
                    .text_style(k.ty.text_xsmall)
                    .placeholder(t("filter.view.namePlaceholder"))
                    .disabled(self.name_edit.is_none());
                if let Some(edit) = bind(&self.name_edit) {
                    let commit = self.on_action.clone();
                    name_field = name_field
                        .on_edit(rune::edit_access(move |s: &mut S| edit(s)))
                        .on_key(move |s: &mut S, event: &KeyEvent, tx: &mut Tx| {
                            if event.key == Key::Enter {
                                if let Some(cb) = &commit {
                                    cb(s, NamedViewAction::Save, tx);
                                }
                                return true;
                            }
                            false
                        });
                }
                panel = panel.child(name_field.build(dark));
                let trimmed = normalize_view_name(&vm.name.text);
                if is_name_taken(vm, &trimmed) && !vm.name.text.trim().is_empty() {
                    panel = panel.child(
                        typography::warning_caption(k, t("filter.view.nameExists"))
                            .key("named-view-name-taken"),
                    );
                }
                if vm.dirty {
                    panel = panel.child(
                        typography::caption(k, t("filter.view.draftNotAppliedHint"))
                            .key("named-view-draft-hint")
                            .min_w(0.0)
                            .wrap(),
                    );
                    panel = panel.child(kit_button(
                        k,
                        "named-view-apply-first",
                        t("filter.view.applyAnyway"),
                        false,
                        &self.on_action,
                        NamedViewAction::ApplyFirstAndSave,
                    ));
                }
                let save_disabled = trimmed.is_empty() || is_name_taken(vm, &trimmed);
                panel = panel.child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(kit_button(
                            k,
                            "named-view-cancel",
                            t("common.cancel"),
                            false,
                            &self.on_action,
                            NamedViewAction::CancelNaming,
                        ))
                        .child(kit_button(
                            k,
                            "named-view-save",
                            t("filter.view.save"),
                            save_disabled,
                            &self.on_action,
                            NamedViewAction::Save,
                        )),
                );
            }
            MenuState::List => {
                if !vm.notice.is_empty() {
                    panel = panel.child(
                        typography::caption(k, vm.notice.clone())
                            .key("named-view-notice")
                            .min_w(0.0)
                            .wrap(),
                    );
                }
                let views = scoped(vm);
                if views.is_empty() {
                    panel = panel.child(
                        typography::caption(k, t("filter.view.empty"))
                            .key("named-view-empty")
                            .px(8.0)
                            .py(12.0),
                    );
                } else {
                    let mut list = layout::full_column("named-view-list").max_h(256.0).scroll(
                        rune::ScrollSpec {
                            stick_bottom: false,
                        },
                    );
                    list = list.child(el().key("named-view-item").a11y_hidden());
                    for (index, view) in views.iter().enumerate() {
                        list = list.child(view_row(
                            k,
                            dark,
                            index,
                            view,
                            vm.renaming_id.as_deref(),
                            &vm.rename_value,
                            bind(&self.rename_edit),
                            &self.on_action,
                        ));
                    }
                    panel = panel.child(list);
                }
                panel = panel.child(
                    row()
                        .w_full()
                        .gap(4.0)
                        .pt(4.0)
                        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
                        .center_y()
                        .child(inline_button(
                            k,
                            "named-view-save-as",
                            t("filter.view.saveAs"),
                            11.0,
                            &self.on_action,
                            NamedViewAction::SaveAs,
                        ))
                        .child(el().grow(1.0))
                        .child(inline_button(
                            k,
                            "named-view-export",
                            t("filter.view.export"),
                            11.0,
                            &self.on_action,
                            NamedViewAction::Export,
                        ))
                        .child(inline_button(
                            k,
                            "named-view-import",
                            t("filter.view.import"),
                            11.0,
                            &self.on_action,
                            NamedViewAction::Import,
                        )),
                );
            }
            MenuState::Idle => {}
        }
        Some(panel)
    }
}

fn kit_button<S: 'static>(
    k: &Kit,
    key: &str,
    label: &str,
    disabled: bool,
    on_action: &Option<ActionFn<S>>,
    action: NamedViewAction,
) -> El {
    let mut button = button::small(label, ButtonVariant::Neutral).disabled(disabled);
    if !disabled {
        button = button.on_press_tx(press(on_action, action));
    }
    button.build_keyed(k, key)
}

fn inline_button<S: 'static>(
    k: &Kit,
    key: &str,
    label: &str,
    size: f32,
    on_action: &Option<ActionFn<S>>,
    action: NamedViewAction,
) -> El {
    let run = press(on_action, action);
    let button = crate::ui::button::action(key, label)
        .h(22.0)
        .px(4.0)
        .center_y()
        .radius(crate::ui::BUTTON_RADIUS)
        .hover(k.c.surface_raised)
        .focus_ring(2.0, 1.0, k.c.border_focus)
        .child(k.faint_text(label.to_owned(), rune::TextStyle::new(size, 400.0)));
    crate::ui::dialog::on_activate(button, key.into(), run)
}

#[allow(clippy::too_many_arguments)]
fn view_row<S: 'static>(
    k: &Kit,
    dark: bool,
    index: usize,
    view: &NamedView,
    renaming_id: Option<&str>,
    rename_value: &TextEdit,
    rename_edit: Option<EditFn<S>>,
    on_action: &Option<ActionFn<S>>,
) -> El {
    let row_key = format!("named-view-item-{}", view.id);
    if renaming_id == Some(view.id.as_str()) {
        let mut field = TextField::new("named-view-rename-input", rename_value)
            .height(24.0)
            .pad_x(4.0)
            .text_style(k.ty.text_xsmall)
            .disabled(rename_edit.is_none());
        if let Some(edit) = rename_edit {
            let commit = on_action.clone();
            let id = view.id.clone();
            field = field
                .on_edit(rune::edit_access(move |s: &mut S| edit(s)))
                .on_key(
                    move |s: &mut S, event: &KeyEvent, tx: &mut Tx| match event.key {
                        Key::Enter => {
                            if let Some(cb) = &commit {
                                cb(s, NamedViewAction::CommitRename(id.clone()), tx);
                            }
                            true
                        }
                        Key::Escape => {
                            if let Some(cb) = &commit {
                                cb(s, NamedViewAction::CancelRename, tx);
                            }
                            true
                        }
                        _ => false,
                    },
                );
        }
        return layout::aligned_row(row_key, 4.0).child(field.build(dark));
    }

    let id = view.id.clone();
    let apply_key = format!("named-view-apply-{}", view.id);
    let run = press(on_action, NamedViewAction::Apply(id.clone()));
    let apply = crate::ui::button::action(&apply_key, view.name.clone())
        .min_w(0.0)
        .grow(1.0)
        .child(typography::compact(k, view.name.clone()).truncate())
        .on_press_tx(run.clone());
    let mut line = row()
        .gap(4.0)
        .w_full()
        .center_y()
        .child(crate::ui::dialog::focused_enter(apply, apply_key, run));
    if view.is_default {
        line = line.child(
            k.accent_text(
                t("filter.view.defaultBadge"),
                rune::TextStyle::new(10.0, 400.0),
            )
            .key(format!("named-view-default-badge-{}", view.id)),
        );
    }
    if !view.is_default {
        line = line.child(inline_button(
            k,
            &format!("named-view-set-default-{}", view.id),
            t("filter.view.setDefault"),
            10.0,
            on_action,
            NamedViewAction::SetDefault(id.clone()),
        ));
    }
    line = line.child(inline_button(
        k,
        &format!("named-view-rename-{}", view.id),
        t("filter.view.rename"),
        10.0,
        on_action,
        NamedViewAction::StartRename(id.clone()),
    ));
    let delete_key = format!("named-view-delete-{}", view.id);
    let delete = press(on_action, NamedViewAction::Delete(id));
    line = line.child(crate::ui::dialog::on_activate(
        crate::ui::button::hinted_action(&delete_key, t("filter.view.delete"))
            .child(icon(&ICON_TRASH, 12.0).color(k.c.danger.fg))
            .child(
                el().key(format!("named-view-delete-marker-{index}"))
                    .a11y_hidden(),
            ),
        delete_key,
        delete,
    ));
    layout::full_row(row_key)
        .gap(4.0)
        .min_h(24.0)
        .px(4.0)
        .center_y()
        .child(line)
}

// Leftover L1 (removal stage): when the filter table view mounts this menu,
// keep the VM in its state slice, bind the two text accessors and translate the
// effects to the host's named-view commands. No IPC, timer or thread is created
// here. The export content is a deterministic stand-in until a Rust
// `buildNamedViewExport` lands; the confirm dialogs are effects for the host.
