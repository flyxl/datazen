use super::{EditorSnapshot, OneShot, QueryEditorViewport};
use crate::native_editor_features::{
    NativeEditorFeatures, PasteInEdit, PasteInInput, PasteInLabels, PasteInMode,
};
use crate::query_tool::QueryToolScope;
use crate::AppState;
use datazen_ui_api::{NativeEditorFeature, NativeEditorFeaturePreference as Preference};
use rune::{Chord, ChordKey, ChordMod, KeyEvent, Tx};
use std::{ops::Range, rc::Rc};

const FEATURE: NativeEditorFeature = NativeEditorFeature::PasteAsIn;

#[derive(Default)]
pub(crate) struct PasteInState {
    pending: OneShot<Pending>,
    pub(crate) last_mode: PasteInMode,
    pub(crate) menu_enabled: bool,
    pub(crate) submenu_open: bool,
    pub(crate) setting: Option<Preference>,
}

impl PasteInState {
    pub(crate) fn dismiss_menu(&mut self) {
        self.submenu_open = false;
        self.menu_enabled = false;
    }
}

struct Pending {
    viewport: QueryEditorViewport,
    scope: QueryToolScope,
    snapshot: EditorSnapshot,
    mode: PasteInMode,
}

fn valid_envelope(doc: &str, selection: &Range<usize>, plan: &PasteInEdit) -> bool {
    let Some(original) = doc.get(plan.range.clone()) else {
        return false;
    };
    if plan.range.start.checked_add(plan.insertion.len()) != Some(plan.caret)
        || plan.insertion.contains('\0')
        || original == plan.insertion.as_str()
        || !(plan.insertion.starts_with("IN (") || plan.insertion.starts_with(" IN ("))
        || !plan.insertion.ends_with(')')
    {
        return false;
    }
    if !selection.is_empty() {
        return &plan.range == selection;
    }
    let separate = |c: char| {
        c.is_whitespace()
            || (c.is_ascii_punctuation()
                && !matches!(c, '_' | '$' | '.' | '"' | '\'' | '`' | '[' | ']'))
    };
    plan.range.end == selection.end
        && (plan.range.is_empty()
            || (original.trim_end().eq_ignore_ascii_case("IN")
                && doc[..plan.range.start]
                    .chars()
                    .next_back()
                    .is_none_or(separate)))
}

impl AppState {
    fn editor_features(&self) -> Option<&dyn NativeEditorFeatures> {
        self.query.query_tool.provider.as_ref()?.editor_features()
    }

    pub(crate) fn paste_in_labels(&self) -> Option<PasteInLabels> {
        Some(
            self.editor_features()?
                .paste_in_labels(self.builtin_language()),
        )
    }

    fn paste_in_scope(&self) -> Option<QueryToolScope> {
        let scope = self.query_tool_scope()?;
        (!self.query_tool_mounted() && self.editor_features()?.supports_paste_in(&scope))
            .then_some(scope)
    }

    fn paste_in_preference(&self) -> Option<Preference> {
        self.desktop.read_native_editor_feature(FEATURE).ok()
    }

    fn paste_in_available(&self) -> bool {
        self.paste_in_preference().and_then(Preference::enabled) == Some(true)
    }

    pub(crate) fn cancel_paste_in(&mut self) {
        self.query.query_editor_tabs.paste_in.pending.clear();
    }

    pub(crate) fn refresh_paste_in_menu(&mut self) {
        self.cancel_paste_in();
        self.query.query_editor_tabs.paste_in.menu_enabled =
            self.paste_in_scope().is_some() && self.paste_in_available();
    }

    pub(crate) fn refresh_paste_in_setting(&mut self) {
        self.query.query_editor_tabs.paste_in.setting = self
            .editor_features()
            .and_then(|_| self.paste_in_preference());
    }

    pub(crate) fn save_paste_in_setting(&mut self, enabled: bool) {
        if !self.in_settings_section("editor") || self.editor_features().is_none() {
            return;
        }
        self.cancel_paste_in();
        let result = self.desktop.write_native_editor_feature(FEATURE, enabled);
        self.refresh_paste_in_setting();
        self.settings.settings_error = result.err().and_then(|_| {
            self.paste_in_labels()
                .map(|labels| labels.unavailable.to_owned())
        });
    }

    fn notice_paste_in_refused(&mut self) {
        if let Some(labels) = self.paste_in_labels() {
            self.query_action_notice(labels.edit_failed);
        }
    }

    pub(crate) fn paste_in_shortcut(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let chord = Chord::new(ChordKey::Char('v'))
            .with(ChordMod::Primary)
            .with(ChordMod::Shift);
        if !chord.matches_tx(ev, tx)
            || !self.owns_query_document_shortcut(tx)
            || self.editor_features().is_none()
        {
            return false;
        }
        match self.paste_in_preference().and_then(Preference::enabled) {
            Some(false) => return false,
            None => {
                self.cancel_paste_in();
                if !tx.key_repeat() {
                    self.notice_paste_in_refused();
                }
                return true;
            }
            Some(true) => {}
        }
        if self.paste_in_scope().is_none() {
            self.cancel_paste_in();
            if !tx.key_repeat() {
                self.notice_paste_in_refused();
            }
            return true;
        }
        if !tx.key_repeat() {
            self.start_paste_in_checked(self.query.query_editor_tabs.paste_in.last_mode, tx);
        }
        true
    }

    pub(crate) fn start_paste_in(&mut self, mode: PasteInMode, tx: &mut Tx) {
        self.cancel_paste_in();
        if !self.paste_in_available() {
            self.notice_paste_in_refused();
            return;
        }
        self.start_paste_in_checked(mode, tx);
    }

    fn start_paste_in_checked(&mut self, mode: PasteInMode, tx: &mut Tx) {
        self.cancel_paste_in();
        let Some(scope) = self.paste_in_scope() else {
            return;
        };
        let Some(viewport) = self.query_editor_viewport() else {
            return;
        };
        if self.query.active_editor.sql.selection().len() != 1 || self.query.active_editor.sql.composition().is_some() {
            self.notice_paste_in_refused();
            return;
        }
        let pending = Pending {
            scope,
            viewport,
            snapshot: EditorSnapshot::capture(&self.query.active_editor.sql),
            mode,
        };
        self.query.query_editor_tabs.paste_in.pending.arm(pending);
        let Some((token, _)) = self.query.query_editor_tabs.paste_in.pending.current() else {
            return;
        };
        let token = Rc::clone(token);
        tx.read_clipboard(move |state: &mut AppState, content, tx| {
            state.finish_paste_in(&token, content.text(), tx);
        });
    }

    fn finish_paste_in(&mut self, token: &Rc<()>, clipboard: &str, tx: &mut Tx) {
        let Some(pending) = self.query.query_editor_tabs.paste_in.pending.take(token) else {
            return;
        };
        if !pending.viewport.owns_current_query(self)
            || !pending.snapshot.matches(&self.query.active_editor.sql)
            || self.paste_in_scope().as_ref() != Some(&pending.scope)
            || !self.owns_query_document_shortcut(tx)
            || self.query.query_database_switch.busy()
            || self.app_approval_active()
            || crate::app::shell_dialog_blocks_keys(self)
            || crate::app::workspace_fallback_keys_blocked(self)
            || !self.paste_in_available()
            || clipboard.is_empty()
        {
            return;
        }
        let main = self.query.active_editor.sql.selection().main();
        let selection = main.from()..main.to();
        let input = PasteInInput {
            scope: &pending.scope,
            document: self.query.active_editor.sql.doc(),
            selection: selection.clone(),
            clipboard,
            mode: pending.mode,
        };
        let plan = self
            .editor_features()
            .and_then(|features| features.plan_paste_in(input).ok());
        let Some(plan) = plan.filter(|plan| valid_envelope(self.query.active_editor.sql.doc(), &selection, plan))
        else {
            self.notice_paste_in_refused();
            return;
        };
        if self.query.active_editor.sql.apply_query_paste_in(plan) {
            self.query.query_editor_tabs.paste_in.last_mode = pending.mode;
            crate::sql_editor::reveal_query_byte(self, tx, self.query.active_editor.sql.main_head(), false);
        }
    }
}

#[cfg(test)]
mod tests;
