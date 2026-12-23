use std::collections::HashSet;

use rune::{col, row, text, tok::Family, El, TextStyle, Transition, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{
    i18n::t,
    native_transfer_state::NativeTool,
    state_def::AppState,
    ui::{
        dialog::{focused_enter, Dialog},
        field::TextField,
        kit::kit,
        select::{empty_choices, Select},
        theme::colors,
    },
};

const HEIGHT: f32 = 36.0;
type Action = fn(&mut AppState, &mut Tx);

pub(super) fn view(
    state: &AppState,
    prefix: &str,
    dark: bool,
    width: f32,
    layer: &mut Vec<El>,
) -> El {
    let transfer = &state.native_transfer;
    let form = &transfer.profiles;
    let tool = transfer.tool;
    let sync = tool == NativeTool::SyncPreview;
    let button_height = if sync { 28.0 } else { HEIGHT };
    let domain = if tool == NativeTool::Transfer {
        "transfer"
    } else {
        "sync"
    };
    let label = |field| t(&format!("{domain}.profile.{field}")).to_owned();
    let k = kit(dark);
    let c = colors(dark);
    let ready = tool
        .profile_kind()
        .is_some_and(|kind| state.desktop.supports_native_migration_profiles(kind))
        && !form.busy()
        && !transfer.busy()
        && !transfer.sql_file.busy();
    let field = TextField::new(format!("{prefix}-profile-name"), &form.name)
        .height(if sync { 32.0 } else { HEIGHT })
        .pad_x(10.0)
        .radius(9.0)
        .text_style(TextStyle::new(12.0, 400.0).lh(16.0).family(Family::Mono))
        .fill(c.surface_inset)
        .border(1.0, c.edge)
        .placeholder(label("namePlaceholder"))
        .label(label("name"))
        .disabled(!ready)
        .on_edit(|s: &mut AppState| &mut s.native_transfer.profiles.name)
        .build(dark);
    let names = distinct_labels(
        form.rows.iter().map(|row| row.name.as_str()).collect(),
        None,
    );
    let ids: Vec<_> = form
        .rows
        .iter()
        .map(|row| row.revision.id.as_str())
        .collect();
    let selected = form
        .selected
        .as_ref()
        .and_then(|revision| ids.iter().position(|id| *id == revision.id));
    let select_key = format!("{prefix}-profile-select");
    let select = if sync && ready && names.is_empty() {
        let trigger_key = format!("{select_key}-trigger");
        let trigger = rune_kit::Select::new(&select_key, &names)
            .appearance(rune_kit::SelectAppearance::Field)
            .label(label("load"))
            .placeholder(label("select"))
            .open(form.picker)
            .on_toggle(|state: &mut AppState| {
                state.native_transfer.profiles.picker = !state.native_transfer.profiles.picker;
            })
            .trigger(k)
            .w_full()
            .h(HEIGHT)
            .radius(9.0);
        empty_choices(&select_key, &label("load"), form.picker)
            .trigger(trigger)
            .on_close_tx(move |state: &mut AppState, tx| {
                state.native_transfer.profiles.picker = false;
                tx.focus(trigger_key.clone(), tx.by_keys());
            })
            .build(k, layer)
            .w_full()
    } else {
        Select::new(select_key, &names)
            .values(&ids)
            .current(selected.map(|index| names[index].as_str()))
            .label(label("load"))
            .placeholder(label("select"))
            .disabled(!ready || names.is_empty())
            .open(form.picker)
            .on_toggle(|s: &mut AppState| {
                s.native_transfer.profiles.picker = !s.native_transfer.profiles.picker
            })
            .on_close(|s: &mut AppState| s.native_transfer.profiles.picker = false)
            .on_choose(move |s: &mut AppState, id, _| {
                let form = &mut s.native_transfer.profiles;
                form.selected = form
                    .rows
                    .iter()
                    .find(|row| row.revision.id == id)
                    .map(|row| row.revision.clone());
                form.picker = false;
            })
            .build(k, layer)
            .h(HEIGHT)
            .radius(9.0)
    };
    let field_label = |caption| {
        text(caption)
            .font(TextStyle::new(12.0, 400.0).lh(16.0))
            .color(c.fg_muted)
    };
    let name = col()
        .w(0.0)
        .min_w(0.0)
        .grow(1.0)
        .gap(4.0)
        .child(field_label(label("name")))
        .child(field);
    let list = col()
        .w(192.0)
        .shrink()
        .gap(4.0)
        .child(field_label(label("load")))
        .child(select);
    let save = profile_button(
        format!("{prefix}-profile-save"),
        &label("save"),
        dark,
        ButtonVariant::Neutral,
        button_height,
        ready.then_some((|s: &mut AppState, _: &mut Tx| s.save_migration_profile()) as Action),
    )
    .w(if sync { 86.0 } else { 88.0 });
    let load = profile_button(
        format!("{prefix}-profile-load"),
        &label("load"),
        dark,
        ButtonVariant::Outline,
        button_height,
        (ready && selected.is_some())
            .then_some((|s: &mut AppState, _: &mut Tx| s.load_migration_profile()) as Action),
    )
    .w(88.0)
    .transition(Transition::none());
    let control_row = row().w_full().items_end().gap(8.0).child(name);
    let control_row = if tool == NativeTool::Transfer {
        control_row.child(save).child(list)
    } else {
        control_row.child(list).child(save)
    };
    let delete = sync.then(|| {
        profile_button(
            format!("{prefix}-profile-delete"),
            &label("delete"),
            dark,
            ButtonVariant::GhostMuted,
            button_height,
            (ready && selected.is_some()).then_some(AppState::delete_migration_profile as Action),
        )
        .w(100.0)
        .transition(Transition::none())
    });
    let controls = col()
        .key(format!("{prefix}-profile-controls"))
        .w_full()
        .gap(8.0)
        .padding(12.0)
        .radius(12.0)
        .fill(c.surface_alt)
        .border(1.0, c.edge)
        .border_layout();
    let controls = if width >= 672.0 {
        controls.child(control_row.child(load)).children(delete)
    } else {
        controls
            .child(control_row)
            .child(row().center_y().gap(8.0).child(load).children(delete))
    };
    let message = form
        .status
        .map(|status| {
            let key = if tool == NativeTool::Transfer
                && status == "profile.loaded"
                && state.native_transfer.sql_file.active
            {
                "transfer.profile.chooseFile".to_owned()
            } else {
                format!("{domain}.{status}")
            };
            t(&key).to_owned()
        })
        .or_else(|| form.busy().then(|| t("common.loading").to_owned()));
    controls.children(message.map(|message| {
        text(message)
            .key(format!("{prefix}-profile-status"))
            .role("status")
            .font(k.ty.text_small)
            .color(c.fg_muted)
            .wrap()
    }))
}

pub(super) fn mount_error(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    if state.native_transfer.schema_deployment.saving_profile {
        return;
    }
    let Some(error) = state.native_transfer.profiles.error.as_deref() else {
        return;
    };
    let close = |s: &mut AppState, tx: &mut Tx| {
        s.native_transfer.profiles.error = None;
        if let Some(origin) = s.native_transfer.profiles.focus_action.take() {
            tx.focus(origin, true);
        }
    };
    let k = kit(dark);
    Dialog::new("migration-profile-error-dialog", t("common.error"))
        .open(true)
        .fit()
        .child(
            text(error)
                .font(k.ty.text_small)
                .color(k.c.danger.fg)
                .wrap(),
        )
        .footer(super::wizard_chrome::nav_button(
            "migration-profile-error-ok",
            t("common.ok"),
            None,
            true,
            dark,
            Some(close),
        ))
        .on_close_tx_with_focused_enter(close)
        .build(k, layer);
}

fn profile_button(
    key: String,
    title: &str,
    dark: bool,
    variant: ButtonVariant,
    height: f32,
    action: Option<Action>,
) -> El {
    let primary;
    let k = if variant == ButtonVariant::Neutral {
        primary = super::wizard_chrome::primary_kit(dark);
        &primary
    } else {
        kit(dark)
    };
    let mut button = Button::new(title)
        .variant(variant)
        .control_size(ControlSize::ExtraLarge)
        .disabled(action.is_none());
    if let Some(action) = action {
        button = button.on_press_tx(action);
    }
    let element = button
        .build(k)
        .key(key.clone())
        .h(height)
        .px(8.0)
        .radius(9.0);
    if let Some(action) = action {
        focused_enter(element, key, action)
    } else {
        element
    }
}

pub(super) fn distinct_labels(names: Vec<&str>, extra_reserved: Option<&str>) -> Vec<String> {
    let mut reserved: HashSet<_> = names.iter().copied().collect();
    reserved.extend(extra_reserved);
    let mut emitted = HashSet::new();
    emitted.extend(extra_reserved.map(str::to_owned));
    names
        .into_iter()
        .map(|name| {
            let mut label = name.to_owned();
            let mut suffix = 2;
            while !emitted.insert(label.clone()) {
                loop {
                    label = format!("{name} ({suffix})");
                    suffix += 1;
                    if !reserved.contains(label.as_str()) {
                        break;
                    }
                }
            }
            label
        })
        .collect()
}
