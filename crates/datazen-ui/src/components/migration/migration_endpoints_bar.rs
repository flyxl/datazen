//! Controlled endpoint grid shared by Data Sync, Data Transfer and Schema Diff.
//!
//! All three React wizards use the grid layout without swap or compare controls.
//! Rune follows that layout: a source field, an optional target field, and a
//! note below the grid. On narrow windows the columns stack vertically.
//!
//! React's test ids become Rune keys. The host owns the open select slot,
//! endpoint values and callbacks; disabled choices remain visible but are
//! skipped during keyboard navigation.

use crate::ui::prelude::*;
use std::rc::Rc;

use datazen_ui_api::{native_transfer::TransferSide, ActionNote, SUPPORTED_CLASS};

use crate::ui::select::{empty_choices, Select};

/// One `{ value, label, disabled }` React `MigrationSelectOption`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndpointOption {
    pub value: String,
    pub label: String,
    pub disabled: bool,
}

impl EndpointOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            disabled: false,
        }
    }

    crate::ui::setters! {
        pub disabled: bool;
    }
}

/// Which of the six controlled selects is currently open. React lets each
/// select hold its own flag; a bar keeps one open listbox at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectSlot {
    SourceConnection,
    SourceDatabase,
    SourceSchema,
    TargetConnection,
    TargetDatabase,
    TargetSchema,
}

/// The controlled state of one endpoint column.
#[derive(Clone, Debug, Default)]
pub struct EndpointVm {
    pub connection_id: String,
    pub options: Vec<EndpointOption>,
    pub database: String,
    pub databases: Vec<String>,
    pub schema: String,
    pub schemas: Vec<String>,
    pub session_error: Option<String>,
    /// Mirrors React's `readOnlyHint` (only the target column sets it).
    pub read_only_hint: bool,
}

crate::state_macros::state_with_defaults! {
    /// The controlled grid used by all three migration wizards.
    #[derive(Clone, Debug)]
    pub struct EndpointsBarVm {
        pub test_id_prefix: String = "data-sync".to_owned(),
        pub source: EndpointVm = EndpointVm::default(),
        pub target: EndpointVm = EndpointVm::default(),
        pub include_empty_connection_option: bool,
        pub hide_database_until_connected: bool,
        pub action_note: Option<ActionNote>,
        pub footer_note: Option<String>,
        pub open: Option<SelectSlot>,
    }
}

type Change<S> = Rc<dyn Fn(&mut S, String)>;

impl<S: 'static> BarCallbacks<S> {
    fn change_for(&self, slot: SelectSlot) -> Option<&Change<S>> {
        match slot {
            SelectSlot::SourceConnection => self.on_source_change.as_ref(),
            SelectSlot::SourceDatabase => self.on_source_database_change.as_ref(),
            SelectSlot::SourceSchema => self.on_source_schema_change.as_ref(),
            SelectSlot::TargetConnection => self.on_target_change.as_ref(),
            SelectSlot::TargetDatabase => self.on_target_database_change.as_ref(),
            SelectSlot::TargetSchema => self.on_target_schema_change.as_ref(),
        }
    }
}

/// Builder for the endpoint bar. `S` is the host state that owns every value.
pub struct MigrationEndpointsBar<S: 'static> {
    vm: EndpointsBarVm,
    callbacks: BarCallbacks<S>,
    stack_grid: bool,
    source_only: bool,
}

crate::ui::callback_group! {
    BarCallbacks<S> for MigrationEndpointsBar<S> {
        /// React `onSourceChange`: receives the chosen connection value.
        on_source_change(&mut S, String);
        /// React `onTargetChange`.
        on_target_change(&mut S, String);
        on_source_database_change(&mut S, String);
        on_target_database_change(&mut S, String);
        on_source_schema_change(&mut S, String);
        on_target_schema_change(&mut S, String);
        /// Route a select's open/close to host state. Without it the selects build
        /// but never open (a documented base-only limitation).
        on_toggle(&mut S, SelectSlot);
        on_close(&mut S);
    }
}

impl<S: 'static> MigrationEndpointsBar<S> {
    pub fn new(vm: EndpointsBarVm) -> Self {
        Self {
            vm,
            callbacks: BarCallbacks::default(),
            stack_grid: false,
            source_only: false,
        }
    }

    crate::ui::setters! {
        pub stack_grid: bool;
        pub source_only: bool;
    }

    pub fn build(self, dark: bool) -> El {
        let (root, layer) = self.build_inner(dark);
        rune_kit::root(root, layer)
    }

    pub fn build_inner(self, dark: bool) -> (El, Vec<El>) {
        let k: &'static Kit = crate::ui::kit::kit(dark);
        let prefix = self.vm.test_id_prefix.clone();
        let mut layer = Vec::new();

        let mut endpoint = |side| build_endpoint(k, &self.vm, side, &self.callbacks, &mut layer);
        let source = endpoint(TransferSide::Source);
        let target = (!self.source_only).then(|| endpoint(TransferSide::Target));

        let (grid, source, target) = if self.stack_grid {
            (
                col(),
                source.w_full().grow(0.0),
                target.map(|target| target.w_full().grow(0.0)),
            )
        } else {
            (row(), source.w(0.0), target.map(|target| target.w(0.0)))
        };
        let grid = grid
            .key(format!("{prefix}-grid"))
            .w_full()
            .items_start()
            .gap(24.0)
            .min_w(0.0)
            .child(source)
            .children(target);
        let note_gap = if self.vm.action_note.is_some() && self.vm.footer_note.is_none() {
            8.0
        } else {
            24.0
        };
        let mut card = col()
            .key(prefix.clone())
            .min_w(0.0)
            .gap(note_gap)
            .outlined(k, 12.0)
            .border_layout()
            .fill(crate::ui::theme::colors(dark).surface_alt)
            .px(24.0)
            .py(24.0)
            .child(grid);
        if let Some(note) = self.vm.footer_note.as_deref() {
            card = card.child(
                typography::secondary(k, note.to_owned())
                    .key(format!("{prefix}-footer-note"))
                    .wrap(),
            );
        } else if let Some(note) = self.vm.action_note.as_ref() {
            card = card.child(build_action_note(note, dark));
        }
        (card, layer)
    }
}

fn build_action_note(note: &ActionNote, dark: bool) -> El {
    let palette = crate::ui::theme::colors(dark);
    let color = if note.class == SUPPORTED_CLASS {
        palette.fg_muted
    } else {
        palette.warning
    };
    text(note.text.to_uppercase())
        .key(note.test_id.clone())
        .w_fit()
        .font(TextStyle::new(10.0, 500.0).tracking(0.25).lh(12.0))
        .color(color)
        .wrap()
}

/// React's `emptyConn` prepended to each connection option list.
fn effective_options(
    vm: &EndpointsBarVm,
    options: &[EndpointOption],
    empty_label: &str,
) -> Vec<EndpointOption> {
    let mut out = Vec::with_capacity(options.len() + 1);
    if vm.include_empty_connection_option {
        out.push(EndpointOption::new(String::new(), empty_label.to_owned()));
    }
    out.extend_from_slice(options);
    out
}

/// Build one controlled `ui/select.rs` field for `slot`.
fn build_select<S: 'static>(
    k: &'static Kit,
    key: String,
    options: &[EndpointOption],
    current: &str,
    placeholder: &str,
    label: &str,
    open: bool,
    slot: SelectSlot,
    cb: &BarCallbacks<S>,
    layer: &mut Vec<El>,
) -> El {
    let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
    let values: Vec<&str> = options.iter().map(|o| o.value.as_str()).collect();
    // kit renders `current` verbatim and marks a row selected only when it equals
    // that row's LABEL. React stores an opaque id and shows the resolved label, so
    // translate value -> label here; an unknown/empty value falls back to the
    // placeholder (`current(None)`), matching React's `selectedOption?.label`.
    let current_label = options
        .iter()
        .find(|o| o.value == current)
        .map(|o| o.label.as_str());
    if (options.is_empty() && cb.change_for(slot).is_some() && cb.on_toggle.is_some())
        || options.iter().any(|option| option.disabled)
    {
        let menu_key = format!("{key}-choices");
        let focus_key = format!("{key}-trigger");
        let width = rune::memo::layout_with(&focus_key, |rect| rect[2]).unwrap_or(200.0);
        let toggle = cb.on_toggle.clone();
        let trigger = rune_kit::Select::new(&key, &labels)
            .appearance(rune_kit::SelectAppearance::Field)
            .current(current_label)
            .placeholder(t(placeholder))
            .label(t(label))
            .open(open)
            .disabled(cb.change_for(slot).is_none())
            .on_toggle(move |s: &mut S| {
                if let Some(toggle) = &toggle {
                    toggle(s, slot);
                }
            })
            .trigger(k)
            .w_full()
            .h(36.0)
            .radius(9.0);
        let close = cb.on_close.clone();
        let return_focus = focus_key.clone();
        let menu = if options.is_empty() {
            empty_choices(&key, t(label), open)
        } else {
            rune_kit::Menu::new(menu_key)
                .label(t(label))
                .open(open)
                .placement(rune_kit::Placement::BottomStart)
                .min_width(width)
                .gutter(2.0)
        };
        let mut menu = menu.trigger(trigger).on_close_tx(move |state: &mut S, tx| {
            if let Some(close) = &close {
                close(state);
            }
            tx.focus(return_focus.clone(), tx.by_keys());
        });
        for (index, option) in options.iter().enumerate() {
            let mut item = rune_kit::MenuItem::new(&option.label)
                .key(format!("{key}-option-{index}"))
                .checked(option.value == current)
                .disabled(option.disabled);
            if option.disabled {
                item = item.description(t("common.unsupportedPair"));
            } else if let Some(change) = cb.change_for(slot).cloned() {
                let value = option.value.clone();
                let return_focus = focus_key.clone();
                item = item.on_select_tx(move |state: &mut S, tx| {
                    change(state, value.clone());
                    tx.focus(return_focus.clone(), tx.by_keys());
                });
            }
            menu = menu.item(item);
        }
        return menu.build(k, layer).w_full();
    }
    let mut select = Select::new(key, &labels)
        .values(&values)
        .current(current_label)
        .placeholder(t(placeholder))
        .label(t(label))
        .open(open)
        .disabled(options.is_empty() || cb.change_for(slot).is_none());
    // kit needs both hooks: no toggle is a dead control, no close leaves the
    // keyboard dismissal layer unmounted (see ui/select.rs module doc).
    let toggle = cb
        .on_toggle
        .clone()
        .unwrap_or_else(|| Rc::new(|_: &mut S, _: SelectSlot| {}));
    let close = cb
        .on_close
        .clone()
        .unwrap_or_else(|| Rc::new(|_: &mut S| {}));
    select = select.on_toggle(move |s: &mut S| toggle(s, slot));
    let close_on_dismiss = close.clone();
    select = select.on_close(move |s: &mut S| close_on_dismiss(s));
    if let Some(change) = cb.change_for(slot).cloned() {
        select = select
            .on_choose(move |s: &mut S, value: &str, _tx: &mut Tx| change(s, value.to_owned()));
    }
    select
        .build(k, layer)
        .h(36.0)
        .radius(9.0)
        .layer_opacity(1.0)
}

/// React `EndpointColumn`: label, connection select, optional database block,
/// optional read-only hint, optional schema block, optional session error.
fn build_endpoint<S: 'static>(
    k: &'static Kit,
    vm: &EndpointsBarVm,
    side: TransferSide,
    cb: &BarCallbacks<S>,
    layer: &mut Vec<El>,
) -> El {
    use SelectSlot::*;
    let transfer = vm.test_id_prefix.starts_with("data-transfer");
    let (ep, label_key, placeholder_key, slots) = match side {
        TransferSide::Source => (
            &vm.source,
            if transfer {
                "transfer.source"
            } else {
                "sync.source"
            },
            "sync.selectSource",
            (SourceConnection, SourceDatabase, SourceSchema),
        ),
        TransferSide::Target => (
            &vm.target,
            if transfer {
                "transfer.target"
            } else {
                "sync.target"
            },
            "sync.selectTarget",
            (TargetConnection, TargetDatabase, TargetSchema),
        ),
    };
    let placeholder_key = if vm.include_empty_connection_option {
        "common.selectConnection"
    } else {
        placeholder_key
    };
    let test_id = format!("{}-{}", vm.test_id_prefix, side.key());
    let mut column = col().key(test_id.clone()).flex_width();
    column = column.child(
        k.muted_text(
            t(label_key).to_uppercase(),
            rune::TextStyle::new(11.0, 600.0).lh(16.0).tracking(0.4),
        )
        .key(format!("{test_id}-label"))
        .mb(4.0),
    );

    let conn_options = effective_options(vm, &ep.options, t("common.selectConnection"));
    column = column.child(build_select(
        k,
        format!("{test_id}-connection-field"),
        &conn_options,
        &ep.connection_id,
        placeholder_key,
        label_key,
        vm.open == Some(slots.0),
        slots.0,
        cb,
        layer,
    ));

    // Database and schema values use the same identity mapping. Keep the
    // different captions and the read-only notice in their original order.
    let mut namespace = |slot| {
        let (part, values, selected, placeholder, label, caption) = if slot == slots.1 {
            (
                "database",
                &ep.databases,
                &ep.database,
                "common.selectDatabase",
                "common.database",
                None,
            )
        } else {
            (
                "schema",
                &ep.schemas,
                &ep.schema,
                "sync.selectSchema",
                "sync.schema",
                Some(k.muted_text(
                    t("sync.schema").to_uppercase(),
                    TextStyle::new(10.0, 500.0).lh(15.0).tracking(0.5),
                )),
            )
        };
        let key = format!("{test_id}-{part}");
        let options: Vec<_> = values
            .iter()
            .map(|value| EndpointOption::new(value, value))
            .collect();
        col()
            .key(key.clone())
            .mt(8.0)
            .min_w(0.0)
            .children(caption.map(|c| c.key(format!("{key}-label")).mb(4.0)))
            .child(build_select(
                k,
                format!("{key}-field"),
                &options,
                selected,
                placeholder,
                label,
                vm.open == Some(slot),
                slot,
                cb,
                layer,
            ))
    };
    if !vm.hide_database_until_connected || !ep.connection_id.is_empty() {
        column = column.child(namespace(slots.1));
    }

    if ep.read_only_hint {
        column = column.child(
            k.warning_text(t("transfer.readOnlyHint"), k.ty.text_small)
                .key(format!("{test_id}-read-only-hint"))
                .mt(8.0)
                .px(8.0)
                .py(4.0)
                .radius(4.0)
                .fill(k.c.warning.bg)
                .border(1.0, k.c.warning.border)
                .wrap(),
        );
    }

    if !ep.schemas.is_empty() && cb.change_for(slots.2).is_some() {
        column = column.child(namespace(slots.2));
    }

    column.push_some(ep.session_error.as_deref(), |error| {
        k.error_text(error.to_owned(), k.ty.text_small)
            .key(format!("{test_id}-session-error"))
            .mt(4.0)
            .wrap()
    });

    column
}
