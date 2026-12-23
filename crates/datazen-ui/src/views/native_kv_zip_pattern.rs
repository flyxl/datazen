//! Explicit bounded ZIP preview, with no dependency on the delete marks.
use super::{
    control, tools, AppState, DatabasePickerKind, DatabaseToolRoute, KvWorkbench, TextField,
};
use datazen_ui_api::native_kv::{KvRead, KvReadKind, KvReply, KvTool, KvZipPatternPage};
use rune::{col, row, text, tok, El, TextEdit, Tx};
use std::collections::BTreeSet;

const LIMIT: usize = 128;
const MAX_PAGES: usize = 32;

#[derive(Clone, PartialEq, Eq)]
struct Owner {
    route: DatabaseToolRoute,
    db: u32,
}
impl Owner {
    fn of(vm: &KvWorkbench) -> Option<Self> {
        if !vm.lease_confirmed || vm.tools.section != tools::Section::All {
            return None;
        }
        Some(Self {
            route: vm.database_tool_route()?,
            db: vm.pane.db_index?,
        })
    }
    fn mounted(&self, s: &AppState) -> bool {
        s.active == crate::types::Section::Workspace
            && s.connect_loading.is_none()
            && s.desktop_connection.as_deref() == Some(self.route.connection.as_str())
            && s.navigator_value_search_session_generation == Some(self.route.generation)
            && s.native_kv.as_ref().and_then(Self::of).as_ref() == Some(self)
    }
}

#[derive(Default)]
pub(super) struct State {
    input: TextEdit,
    revision: u64,
    scan: Option<Scan>,
}
impl State {
    pub(super) fn retire(&mut self) {
        let revision = self.revision.wrapping_add(1);
        *self = Self {
            revision,
            ..Self::default()
        };
    }
}
#[derive(Default)]
struct Pages {
    cursor: u64,
    count: usize,
    keys: BTreeSet<String>,
}
impl Pages {
    fn accept(&mut self, cursor: u64, reply: KvZipPatternPage) -> Result<(), String> {
        if self.cursor != cursor || self.count >= MAX_PAGES {
            return Err("The page did not match the active preview.".into());
        }
        if reply.overflow {
            return Err(
                "Redis could not return all matches on this page. Narrow the pattern.".into(),
            );
        }
        let mut keys = self.keys.clone();
        for key in reply.keys {
            if key.is_empty() || key.len() > 1024 {
                return Err("A matching name could not be safely exported.".into());
            }
            keys.insert(key);
            if keys.len() > LIMIT {
                return Err("More than 128 distinct keys matched. Narrow the pattern.".into());
            }
        }
        self.keys = keys;
        self.count += 1;
        self.cursor = reply.next_cursor;
        if self.count == MAX_PAGES && self.cursor != 0 {
            return Err("The 32-page limit was reached. Narrow the pattern.".into());
        }
        Ok(())
    }
}
struct Scan {
    owner: Owner,
    pattern: String,
    pending: Option<KvRead>,
    pages: Pages,
    error: Option<String>,
}
impl Scan {
    fn ready(&self) -> bool {
        self.pending.is_none()
            && self.error.is_none()
            && self.pages.count != 0
            && self.pages.cursor == 0
            && !self.pages.keys.is_empty()
    }
}
fn invalidate(vm: &mut KvWorkbench) {
    if vm
        .pending_picker
        .as_ref()
        .is_some_and(|t| t.kind == DatabasePickerKind::ExportPattern)
    {
        vm.pending_picker = None;
    }
    vm.zip_pattern.revision = vm.zip_pattern.revision.wrapping_add(1);
    vm.zip_pattern.scan = None;
}
fn valid(pattern: &str) -> bool {
    !pattern.is_empty() && pattern.len() <= 512
}
fn launch(
    s: &mut AppState,
    owner: &Owner,
    revision: u64,
    start: bool,
    expected_cursor: Option<u64>,
) {
    if !owner.mounted(s) {
        return;
    }
    let Some(vm) = s.native_kv.as_mut() else {
        return;
    };
    if vm.tools.request.is_some()
        || vm.zip_pattern.revision != revision
        || vm.zip_pattern.input.is_composing()
        || vm
            .zip_pattern
            .scan
            .as_ref()
            .is_some_and(|scan| scan.pending.is_some())
    {
        return;
    }
    if start {
        let pattern = vm.zip_pattern.input.text.clone();
        if !valid(&pattern) {
            return;
        }
        invalidate(vm);
        vm.zip_pattern.scan = Some(Scan {
            owner: owner.clone(),
            pattern,
            pending: None,
            pages: Pages::default(),
            error: None,
        });
    }
    let Some(scan) = vm.zip_pattern.scan.as_ref() else {
        return;
    };
    if &scan.owner != owner
        || scan.pattern != vm.zip_pattern.input.text
        || scan.error.is_some()
        || (!start
            && (expected_cursor != Some(scan.pages.cursor)
                || scan.pages.count == 0
                || scan.pages.cursor == 0
                || scan.pages.count >= MAX_PAGES))
    {
        return;
    }
    let kind = KvReadKind::ZipPatternPage {
        pattern: scan.pattern.clone(),
        cursor: scan.pages.cursor,
    };
    let request = vm.request(kind);
    if request.db_index != Some(owner.db) {
        return;
    }
    if let Some(scan) = vm.zip_pattern.scan.as_mut() {
        scan.pending = Some(request.clone());
    }
    s.dispatch_kv(request);
}

pub(super) fn receive(vm: &mut KvWorkbench, req: KvRead, result: Result<KvReply, String>) {
    let owner = Owner::of(vm);
    let Some(scan) = vm.zip_pattern.scan.as_mut() else {
        return;
    };
    if scan.pending.as_ref() != Some(&req) {
        return;
    }
    scan.pending = None;
    let KvReadKind::ZipPatternPage { pattern, cursor } = req.kind else {
        return;
    };
    if owner.as_ref() != Some(&scan.owner)
        || req.db_index != Some(scan.owner.db)
        || scan.pattern != pattern
        || scan.pattern != vm.zip_pattern.input.text
    {
        scan.error = Some("The active preview changed. Start again.".into());
        return;
    }
    scan.error = match result {
        Ok(KvReply::ZipPatternPage(page)) => scan.pages.accept(cursor, page).err(),
        Ok(_) => Some("Unexpected ZIP preview response.".into()),
        Err(error) => Some(error),
    };
}

fn save(s: &mut AppState, tx: &mut Tx, owner: &Owner, revision: u64) {
    if !owner.mounted(s) {
        return;
    }
    let Some(vm) = s.native_kv.as_ref() else {
        return;
    };
    if vm.zip_pattern.revision != revision {
        return;
    }
    let Some(scan) = vm
        .zip_pattern
        .scan
        .as_ref()
        .filter(|a| a.ready() && &a.owner == owner && a.pattern == vm.zip_pattern.input.text)
    else {
        return;
    };
    let keys = scan.pages.keys.iter().cloned().collect::<Vec<_>>();
    let Some(ticket) = s.begin_kv_database_picker(DatabasePickerKind::ExportPattern) else {
        return;
    };
    let owner = owner.clone();
    tx.save_file(
        rune::FileDialogOptions {
            title: "Export matched Redis keys".into(),
            file_name: Some("redis-pattern.zip".into()),
            ..Default::default()
        }
        .filter("Redis ZIP", &["zip"]),
        move |s: &mut AppState, picked, _| {
            if !s.finish_kv_database_picker(&ticket, DatabasePickerKind::ExportPattern)
                || !owner.mounted(s)
            {
                return;
            }
            let Ok(Some(path)) = picked else { return };
            let Some(vm) = s.native_kv.as_ref() else {
                return;
            };
            if vm.tools.request.is_some()
                || vm.zip_pattern.revision != revision
                || !vm.zip_pattern.scan.as_ref().is_some_and(|a| {
                    a.ready()
                        && a.owner == owner
                        && a.pattern == vm.zip_pattern.input.text
                        && a.pages.keys.iter().eq(keys.iter())
                })
            {
                return;
            }
            s.kv_tool(KvTool::Export {
                keys: keys.clone(),
                path,
            });
        },
    );
}

pub(super) fn view(vm: &KvWorkbench, width: f32, theme: tok::Theme, dark: bool) -> Option<El> {
    let owner = Owner::of(vm)?;
    let state = &vm.zip_pattern;
    let revision = state.revision;
    let scan = state.scan.as_ref();
    let blocked = vm.tools.request.is_some() || scan.is_some_and(|s| s.pending.is_some());
    let edit_owner = owner.clone();
    let change_owner = owner.clone();
    let field = TextField::new("native-kv-zip-pattern-input", &state.input)
        .label("Redis key glob")
        .placeholder("Redis key glob")
        .height(28.0)
        .width(width)
        .on_edit(move |s: &mut AppState| {
            if edit_owner.mounted(s) {
                if let Some(vm) = s.native_kv.as_mut() {
                    return &mut vm.zip_pattern.input;
                }
            }
            &mut s.native_kv_unused_input
        })
        .on_change(move |s: &mut AppState, _| {
            if change_owner.mounted(s) {
                if let Some(vm) = s.native_kv.as_mut() {
                    invalidate(vm);
                }
            }
        })
        .build(dark);
    let expected_cursor = scan.map(|s| s.pages.cursor);
    let action = |key, label, start, enabled| {
        let owner = owner.clone();
        let b = control(key, label, theme);
        if enabled {
            b.on_press(move |s: &mut AppState| launch(s, &owner, revision, start, expected_cursor))
        } else {
            b.disabled(true).focusable(false)
        }
    };
    let save_owner = owner.clone();
    let save_button = control("native-kv-zip-pattern-export", "Export preview ZIP", theme);
    let save_button = if !blocked && scan.is_some_and(Scan::ready) {
        save_button
            .on_press_tx(move |s: &mut AppState, tx: &mut Tx| save(s, tx, &save_owner, revision))
    } else {
        save_button.disabled(true).focusable(false)
    };
    let mut body = col()
        .key("native-kv-zip-pattern")
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(text("Export by pattern").color(theme.text))
        .child(field)
        .child(
            row()
                .w(width)
                .max_w(width)
                .min_w(0.0)
                .gap(4.0)
                .flex_wrap()
                .child(action(
                    "native-kv-zip-pattern-start",
                    "Start preview",
                    true,
                    !blocked && valid(&state.input.text),
                ))
                .child(action(
                    "native-kv-zip-pattern-continue",
                    "Continue",
                    false,
                    !blocked
                        && scan.is_some_and(|s| {
                            s.error.is_none() && s.pages.count < MAX_PAGES && s.pages.cursor != 0
                        }),
                ))
                .child(save_button),
        );
    let status = if let Some(scan) = scan {
        if let Some(error) = &scan.error {
            format!("Incomplete: {error}")
        } else if scan.pending.is_some() {
            "Reading one preview page…".into()
        } else if scan.pages.cursor != 0 {
            format!(
                "{} distinct keys observed · {} pages · Continue to scan more.",
                scan.pages.keys.len(),
                scan.pages.count
            )
        } else if scan.pages.keys.is_empty() {
            "Scan complete. No matching keys observed.".into()
        } else {
            format!(
                "Scan complete. {} distinct keys observed.",
                scan.pages.keys.len()
            )
        }
    } else {
        "Enter a glob and start to check this Redis route and read one page.".into()
    };
    body = body.child(
        text(status)
            .key("native-kv-zip-pattern-status")
            .role("status")
            .max_w(width)
            .wrap_anywhere(),
    );
    if let Some(scan) = scan {
        for (i, key) in scan.pages.keys.iter().enumerate() {
            // Escape control characters only for display; export uses the exact name.
            let label = key.chars().fold(String::new(), |mut label, ch| {
                if ch.is_control() {
                    label.extend(ch.escape_default());
                } else {
                    label.push(ch);
                }
                label
            });
            body = body.child(
                text(label)
                    .key(format!("native-kv-zip-pattern-key-{i}"))
                    .max_w(width)
                    .wrap_anywhere(),
            );
        }
    }
    Some(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn page(next_cursor: u64, keys: Vec<String>) -> KvZipPatternPage {
        KvZipPatternPage {
            next_cursor,
            keys,
            overflow: false,
        }
    }
    #[test]
    fn empty_intermediate_exact_dedup_and_cursor_mismatch() {
        let mut p = Pages::default();
        p.accept(0, page(u64::MAX, vec![])).unwrap();
        assert!(p.accept(37, page(0, vec!["foreign".into()])).is_err());
        p.accept(
            u64::MAX,
            page(
                0,
                vec![" 雪 ".into(), "雪".into(), " 雪 ".into(), "\t雪".into()],
            ),
        )
        .unwrap();
        assert_eq!(
            p.keys.into_iter().collect::<Vec<_>>(),
            vec!["\t雪".to_owned(), " 雪 ".to_owned(), "雪".to_owned()]
        );
    }
    #[test]
    fn exact_limits_and_reply_overflow() {
        let mut p = Pages::default();
        p.accept(0, page(1, (0..LIMIT).map(|i| i.to_string()).collect()))
            .unwrap();
        assert!(p.accept(1, page(0, vec!["extra".into()])).is_err());
        assert_eq!(p.keys.len(), LIMIT);
        for i in 1..MAX_PAGES - 1 {
            p.accept(i as u64, page(i as u64 + 1, vec![])).unwrap();
        }
        let mut lost = page(0, vec![]);
        lost.overflow = true;
        assert!(p.accept((MAX_PAGES - 1) as u64, lost).is_err());
        assert!(p
            .accept((MAX_PAGES - 1) as u64, page(MAX_PAGES as u64, vec![]))
            .is_err());
    }
}
