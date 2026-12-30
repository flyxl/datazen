//! Inline renaming for the real native Dashboard toolbar.
use crate::ui::button::KeyedButton;
use crate::ui::typography;
use datazen_ui_api::{native_dashboard_board_rename as host, NativeDashboardBoard};
use rune::{row, text, El, Key, Mods, TextEdit, Tx};
use rune_kit::{ButtonVariant, Kit};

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
        let expected = self.native_dashboard_selection.unique_board(&boards)?;
        self.desktop
            .read_native_dashboard(&expected.id)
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
            .width(192.0)
            .shrink()
            .on_edit(move |s: &mut AppState| {
                let rename = &mut s.native_dashboard_selection.rename;
                rename
                    .draft
                    .as_mut()
                    .filter(|_| rename.epoch == epoch)
                    .map(|d| &mut d.name)
                    .unwrap_or(&mut s.detached_input)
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
        let save = crate::ui::button::regular(t("common.save"), ButtonVariant::Ghost)
            .disabled(!can_save)
            .on_press_tx(move |state: &mut AppState, tx| {
                state.save_native_dashboard_rename(epoch, false, tx);
            })
            .build_keyed(k, SAVE);
        let save = if can_save {
            focused_enter(save, SAVE.into(), move |state: &mut AppState, tx| {
                state.save_native_dashboard_rename(epoch, false, tx);
            })
        } else {
            save
        };
        let cancel = crate::ui::button::regular(t("common.cancel"), ButtonVariant::Ghost)
            .on_press_tx(move |state: &mut AppState, tx| {
                state.end_native_dashboard_rename(epoch, false, tx)
            })
            .build_keyed(k, CANCEL);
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
        let button = crate::ui::button::action(OPENER, format!("{label}: {}", board.name))
            .min_w(0.0)
            .h(28.0)
            .px(6.0)
            .gap(6.0)
            .center_y()
            .focus_ring(2.0, -1.0, k.c.border_focus)
            .radius(crate::ui::BUTTON_RADIUS)
            .hover(k.c.surface_raised)
            .child(typography::strong_caption(k, board.name.clone()).truncate())
            .child(
                rune::icon(&ICON_PENCIL, 12.0)
                    .color(k.c.text_muted)
                    .a11y_hidden(),
            )
            .on_press_tx(activate.clone());
        title = title.child(focused_enter(button, OPENER.into(), activate));
    } else {
        title = title.child(typography::strong_caption(k, board.name.clone()).truncate());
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
