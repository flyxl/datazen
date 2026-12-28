//! Inline renaming for the real native Dashboard toolbar.
use datazen_ui_api::{native_dashboard_board_rename as host, NativeDashboardBoard};
use rune::{row, text, El, Key, Mods, TextEdit, Tx};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::{
    i18n::t,
    icons::ICON_PENCIL,
    state_def::AppState,
    types::Section,
    ui::{dialog::focused_enter, field::TextField},
};

const OPENER: &str = "dashboard-exact-rename";
const INPUT: &str = "dashboard-exact-rename-input";
const SAVE: &str = "dashboard-exact-rename-save";
const CANCEL: &str = "dashboard-exact-rename-cancel";

#[derive(Default)]
pub(super) struct RenameState {
    epoch: u64,
    draft: Option<Draft>,
    feedback: Option<(String, &'static str)>,
}

struct Draft {
    expected: NativeDashboardBoard,
    name: TextEdit,
    opener_ring: bool,
}

impl RenameState {
    pub(super) fn owns(&self, id: &str) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|draft| draft.expected.id == id)
    }

    pub(super) fn is_active(&self) -> bool {
        self.draft.is_some()
    }
}

impl AppState {
    pub(crate) fn retire_native_dashboard_rename(&mut self) {
        let rename = &mut self.native_dashboard_selection.rename;
        rename.draft = None;
        rename.feedback = None;
    }

    fn current_rename_board(&self) -> Option<NativeDashboardBoard> {
        if self.active != Section::Dashboards {
            return None;
        }
        if !self.uses_exact_dashboard_route() {
            return self.desktop.native_dashboard_board().ok().flatten();
        }
        let boards = self.desktop.list_native_dashboard_boards().ok()?;
        let selected = self
            .native_dashboard_selection
            .board
            .as_deref()
            .or_else(|| boards.first().map(|board| board.id.as_str()))?;
        let mut same_id = boards.iter().filter(|board| board.id == selected);
        let expected = same_id.next()?;
        if same_id.next().is_some() {
            return None;
        }
        self.desktop
            .read_native_dashboard(selected)
            .ok()
            .flatten()
            .filter(|readback| &readback.board == expected)
            .map(|readback| readback.board)
    }

    fn rename_has_authority(&self, expected: &NativeDashboardBoard) -> bool {
        self.desktop.supports_native_dashboard_board_rename()
            && self.native_dashboard_rename_available()
            && self.current_rename_board().as_ref() == Some(expected)
    }

    fn begin_native_dashboard_rename(&mut self, expected: &NativeDashboardBoard, tx: &mut Tx) {
        if self.native_dashboard_selection.rename.is_active()
            || !self.rename_has_authority(expected)
        {
            return;
        }
        let rename = &mut self.native_dashboard_selection.rename;
        let Some(epoch) = rename.epoch.checked_add(1) else {
            return;
        };
        rename.epoch = epoch;
        rename.feedback = None;
        rename.draft = Some(Draft {
            expected: expected.clone(),
            name: TextEdit::new(expected.name.clone()),
            opener_ring: tx.by_keys() || tx.focus_visible(),
        });
        tx.focus(INPUT, tx.by_keys());
    }

    fn end_native_dashboard_rename(&mut self, epoch: u64, from_owned_input: bool, tx: &mut Tx) {
        let rename = &mut self.native_dashboard_selection.rename;
        if rename.epoch != epoch {
            return;
        }
        if let Some(draft) = rename.draft.take() {
            if self.active == Section::Dashboards
                && (from_owned_input || matches!(tx.focused(), Some(SAVE | CANCEL)))
            {
                tx.return_focus(
                    OPENER,
                    draft.opener_ring || tx.by_keys() || tx.focus_visible(),
                );
            }
        }
    }

    fn save_native_dashboard_rename(&mut self, epoch: u64, from_owned_input: bool, tx: &mut Tx) {
        let rename = &self.native_dashboard_selection.rename;
        if rename.epoch != epoch {
            return;
        }
        let Some(draft) = &rename.draft else { return };
        if draft.name.preedit().is_some() {
            return;
        }
        let name = draft.name.text.trim().to_owned();
        if name.is_empty() || name.len() > host::MAX_NAME_BYTES {
            return;
        }
        let expected = draft.expected.clone();
        if !self.rename_has_authority(&expected) {
            self.end_native_dashboard_rename(epoch, from_owned_input, tx);
            self.native_dashboard_selection.rename.feedback =
                Some((expected.id, "dashboard.nativeRenameUnverified"));
            return;
        }
        let request = host::Request {
            expected: expected.clone(),
            name: name.clone(),
        };
        let result = self.desktop.rename_native_dashboard_board(request);
        let feedback = match result {
            Ok(host::Outcome::Renamed(board) | host::Outcome::Unchanged(board))
                if board.id == expected.id
                    && board.name == name
                    && self.current_rename_board().as_ref() == Some(&board) =>
            {
                None
            }
            Ok(host::Outcome::Renamed(_)) => Some("dashboard.nativeRenameNotDisplayed"),
            _ => Some("dashboard.nativeRenameUnverified"),
        };
        self.end_native_dashboard_rename(epoch, from_owned_input, tx);
        self.native_dashboard_selection.rename.feedback = feedback.map(|key| (expected.id, key));
    }
}

pub(in crate::views) fn title(
    state: &AppState,
    board: &NativeDashboardBoard,
    k: &Kit,
    dark: bool,
) -> El {
    let rename = &state.native_dashboard_selection.rename;
    let label = t("dashboard.name");
    let mut title = row()
        .key("dashboard-exact-title")
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .center_y();
    if let Some(draft) = rename
        .draft
        .as_ref()
        .filter(|draft| draft.expected.id == board.id)
    {
        let epoch = rename.epoch;
        let field = TextField::new(INPUT, &draft.name)
            .label(label)
            .height(28.0)
            .width(192.0)
            .shrink()
            .on_edit(|state: &mut AppState| {
                &mut state
                    .native_dashboard_selection
                    .rename
                    .draft
                    .as_mut()
                    .expect("mounted Dashboard rename field owns its draft")
                    .name
            })
            .on_key(move |state: &mut AppState, event, tx| {
                // TextField routes this callback only from the focused
                // editable leaf, not the keyed field wrapper.
                if !tx.by_keys()
                    || event.mods != Mods::default()
                    || !matches!(event.key, Key::Enter | Key::Escape)
                {
                    return false;
                }
                if !tx.key_repeat() {
                    if event.key == Key::Enter {
                        state.save_native_dashboard_rename(epoch, true, tx);
                    } else {
                        state.end_native_dashboard_rename(epoch, true, tx);
                    }
                }
                true
            })
            .build(dark);
        let name = draft.name.text.trim();
        let can_save = !name.is_empty()
            && name.len() <= host::MAX_NAME_BYTES
            && draft.name.preedit().is_none();
        let save = Button::new(t("common.save"))
            .variant(ButtonVariant::Ghost)
            .disabled(!can_save)
            .on_press_tx(move |state: &mut AppState, tx| {
                state.save_native_dashboard_rename(epoch, false, tx);
            })
            .build(k)
            .key(SAVE);
        let save = if can_save {
            focused_enter(save, SAVE.into(), move |state: &mut AppState, tx| {
                state.save_native_dashboard_rename(epoch, false, tx);
            })
        } else {
            save
        };
        let cancel = Button::new(t("common.cancel"))
            .variant(ButtonVariant::Ghost)
            .on_press_tx(move |state: &mut AppState, tx| {
                state.end_native_dashboard_rename(epoch, false, tx)
            })
            .build(k)
            .key(CANCEL);
        return title.child(field).child(save).child(focused_enter(
            cancel,
            CANCEL.into(),
            move |state: &mut AppState, tx| state.end_native_dashboard_rename(epoch, false, tx),
        ));
    }
    if !rename.is_active() && state.rename_has_authority(board) {
        let expected = board.clone();
        let activate = move |state: &mut AppState, tx: &mut Tx| {
            state.begin_native_dashboard_rename(&expected, tx)
        };
        let button = row()
            .key(OPENER)
            .min_w(0.0)
            .h(28.0)
            .px(6.0)
            .gap(6.0)
            .center_y()
            .focusable(true)
            .focus_ring(2.0, -1.0, k.c.border_focus)
            .role("button")
            .radius(crate::ui::BUTTON_RADIUS)
            .label(format!("{label}: {}", board.name))
            .hover(k.c.surface_raised)
            .child(
                text(board.name.clone())
                    .font(k.ty.text_xsmall_medium)
                    .color(k.c.text_base)
                    .truncate(),
            )
            .child(
                rune::icon(&ICON_PENCIL, 12.0)
                    .color(k.c.text_muted)
                    .a11y_hidden(),
            )
            .on_press_tx(activate.clone());
        title = title.child(focused_enter(button, OPENER.into(), activate));
    } else {
        title = title.child(
            text(board.name.clone())
                .font(k.ty.text_xsmall_medium)
                .color(k.c.text_base)
                .truncate(),
        );
    }
    title
}

pub(in crate::views) fn notice(
    state: &AppState,
    board: &NativeDashboardBoard,
    k: &Kit,
) -> Option<El> {
    let (id, key) = state.native_dashboard_selection.rename.feedback.as_ref()?;
    (id == &board.id).then(|| {
        text(t(key))
            .key("dashboard-exact-rename-feedback")
            .role("status")
            .w_full()
            .shrink()
            .px(12.0)
            .py(6.0)
            .wrap()
            .color(k.c.danger.fg)
    })
}
