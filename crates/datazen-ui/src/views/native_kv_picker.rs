//! Archive dialogs belong to one live connection, generation and database pane.
use super::AppState;
use rune::{FileDialogOptions, FileDialogResult, Tx};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DatabasePickerKind {
    Export,
    ExportPattern,
    Import,
}

fn active(s: &AppState, connection: &str, generation: u32) -> bool {
    s.active == crate::types::Section::Workspace
        && s.connect_loading.is_none()
        && s.desktop_connection.as_deref() == Some(connection)
        && s.navigator_value_search_session_generation == Some(generation)
}

impl DatabasePickerKind {
    pub(super) fn choose(
        self,
        s: &mut AppState,
        tx: &mut Tx,
        selected: impl FnOnce(&mut AppState, PathBuf) + 'static,
    ) {
        let Some((owner, generation)) = s.native_kv.as_ref().map(|vm| vm.tab_owner()) else {
            return;
        };
        if !active(s, owner, generation) {
            return;
        }
        let Some(ticket) = s
            .native_kv
            .as_mut()
            .and_then(|vm| vm.open_database_picker(self))
        else {
            return;
        };
        let (title, name) = match self {
            Self::Import => (
                "Import trusted Redis archive without overwriting existing keys",
                None,
            ),
            Self::Export => ("Export selected Redis keys", Some("redis-keys.zip")),
            Self::ExportPattern => ("Export matched Redis keys", Some("redis-pattern.zip")),
        };
        let options = FileDialogOptions {
            title: title.into(),
            file_name: name.map(String::from),
            ..Default::default()
        }
        .filter("Redis ZIP", &["zip"]);
        let answer = move |s: &mut AppState, picked: FileDialogResult, _: &mut Tx| {
            // Retire this ticket on cancellation or error, without consuming a newer dialog.
            if !s
                .native_kv
                .as_mut()
                .is_some_and(|vm| vm.take_database_picker(&ticket, self))
                || !active(s, &ticket.route.connection, ticket.route.generation)
            {
                return;
            }
            if let Ok(Some(path)) = picked {
                selected(s, path);
            }
        };
        match self {
            Self::Import => tx.open_file(options, answer),
            Self::Export | Self::ExportPattern => tx.save_file(options, answer),
        }
    }
}
