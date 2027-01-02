use super::*;
use std::{
    sync::mpsc::{Receiver, TryRecvError},
    time::Duration,
};

pub(super) struct Reading {
    owner: Option<String>,
    generation: Option<u32>,
    path: PathBuf,
    result: Receiver<Result<String, String>>,
}

pub(super) fn choose(state: &mut AppState, tx: &mut Tx) {
    if !state.sql_search_open() || !state.can_start_sql() || state.hub.reading.is_some() {
        return;
    }
    let lease = Rc::new(());
    state.hub.picker = Some(lease.clone());
    let owner = state.query_editor_current_connection().map(str::to_owned);
    let generation = state.connection.navigator_value_search_session_generation;
    let options = rune::FileDialogOptions {
        title: t("hub.openFile").into(),
        ..Default::default()
    }
    .filter("SQL", &["sql"]);
    tx.open_file(options, move |s: &mut AppState, result, tx| {
        if !s.hub.picker.as_ref().is_some_and(|p| Rc::ptr_eq(p, &lease))
            || !s.sql_search_open()
            || s.query_editor_current_connection() != owner.as_deref()
            || s.connection.navigator_value_search_session_generation != generation
        {
            return;
        }
        s.hub.picker = None;
        let path = match result {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(_) => {
                s.hub.error = Some("hub.fileError");
                return;
            }
        };
        start_read(s, path, tx);
    });
}

impl Hub {
    pub(crate) fn record_file(&mut self, id: u32, path: PathBuf) {
        self.recent_files.retain(|p| p != &path);
        self.recent_files.insert(0, path.clone());
        self.recent_files.truncate(12);
        self.files.insert(id, path);
    }
}

fn start_read(s: &mut AppState, path: PathBuf, tx: &mut Tx) {
    if !s.sql_search_open() || s.hub.reading.is_some() || !s.can_start_sql() {
        return;
    }
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("sql"))
    {
        s.hub.error = Some("hub.fileError");
        return;
    }
    let owner = s.query_editor_current_connection().map(str::to_owned);
    let generation = s.connection.navigator_value_search_session_generation;
    let result = s.desktop.read_dropped_sql(path.clone());
    #[cfg(not(target_arch = "wasm32"))]
    let result = result.or_else(|error| {
        if s.connection.desktop_connection.is_some()
            || s.workspace.session().is_none()
            || error != datazen_ui_api::DESKTOP_NOT_IMPLEMENTED
        {
            return Err(error);
        }
        let (send, recv) = std::sync::mpsc::channel();
        let path = path.clone();
        std::thread::spawn(move || {
            use std::io::Read;
            let mut sql = String::new();
            let result = std::fs::File::open(path)
                .and_then(|file| file.take(4_194_305).read_to_string(&mut sql))
                .ok()
                .filter(|n| *n <= 4_194_304)
                .map(|_| sql)
                .ok_or_else(String::new);
            let _ = send.send(result);
        });
        Ok(recv)
    });
    match result {
        Ok(result) => {
            s.hub.error = None;
            s.hub.reading = Some(Reading {
                owner,
                generation,
                path,
                result,
            });
            tx.wake_after(Duration::from_millis(30));
        }
        Err(_) => s.hub.error = Some("hub.fileError"),
    }
}

pub(super) fn recent(state: &AppState, dark: bool) -> Option<El> {
    let mut rows = list(dark);
    let mut count = 0;
    for path in &state.hub.recent_files {
        if state.hub.files.values().any(|open| open == path) {
            continue;
        }
        let Some(name) = path.file_name().and_then(|v| v.to_str()) else {
            continue;
        };
        if !state.library_matches(name, "") {
            continue;
        }
        let path = path.clone();
        let lease = state.query.query_editor_tabs.tab_session.clone();
        rows = rows.child(item(
            format!("hub-file-{count}"),
            &ICON_HISTORY,
            name.to_owned(),
            t("hub.reopen"),
            false,
            dark,
            move |s, tx| {
                if Rc::ptr_eq(&s.query.query_editor_tabs.tab_session, &lease)
                    && s.hub.recent_files.contains(&path)
                    && !s.hub.files.values().any(|open| *open == path)
                {
                    start_read(s, path.clone(), tx);
                }
            },
        ));
        count += 1;
    }
    (count > 0).then(|| {
        col()
            .w_full()
            .gap(8.)
            .child(hint(t("hub.recentFiles"), dark))
            .child(rows)
    })
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let Some(read) = state.hub.reading.take() else {
        return false;
    };
    if !state.sql_search_open()
        || state.query_editor_current_connection() != read.owner.as_deref()
        || state.connection.navigator_value_search_session_generation != read.generation
    {
        return true;
    }
    match read.result.try_recv() {
        Err(TryRecvError::Empty) => {
            state.hub.reading = Some(read);
            tx.wake_after(Duration::from_millis(30));
            false
        }
        Ok(Ok(sql)) if state.start_sql() => {
            state.query.active_editor.sql = crate::sql_editor::SqlEditor::from_doc(&sql);
            state.remember_saved_query(&sql);
            if let Some(tab) = state.tabs.selected() {
                state.hub.record_file(tab.id, read.path);
            }
            true
        }
        _ => {
            state.hub.error = Some("hub.fileError");
            true
        }
    }
}
