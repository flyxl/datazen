//! Key browsing, scan filters and draft lifecycle.
use super::*;

impl Draft {
    pub(super) fn change(&self) -> Result<KvChange, &'static str> {
        let value = self.value.text.clone();
        if !matches!(self.mode, EditMode::Ttl(_))
            && (value.len() > KV_EDIT_MAX_BYTES || value.contains(['\n', '\r', '\0']))
        {
            return Err("Use a single line of text (at most 4096 bytes).");
        }
        Ok(match &self.mode {
            EditMode::String => KvChange::String {
                expected: self.original.clone(),
                value,
            },
            EditMode::Hash(field) => KvChange::Hash {
                field: field.clone(),
                expected: self.original.clone(),
                value,
            },
            EditMode::Collection(target, _) => KvChange::Collection {
                target: target.clone(),
                expected: self.original.clone(),
                value,
            },
            EditMode::Ttl(expected_type) => {
                let seconds = value
                    .trim()
                    .parse::<i64>()
                    .map_err(|_| "Enter a positive number of seconds, or -1 for no expiry.")?;
                if seconds != -1 && !(1..=KV_TTL_MAX_SECONDS).contains(&seconds) {
                    return Err("TTL must be 1 to 31536000 seconds, or -1 for no expiry.");
                }
                KvChange::Ttl {
                    expected_type: expected_type.clone(),
                    seconds,
                }
            }
        })
    }
}

impl KvWorkbench {
    pub(super) fn next_page(&mut self) -> Option<KvRead> {
        if self.scan_request.is_some()
            || (self.started && self.cursor == 0)
            || self.keys.len() == MAX_KEYS
        {
            return None;
        }
        Some(self.scan_at(self.cursor))
    }

    pub(super) fn scan_at(&mut self, cursor: u64) -> KvRead {
        self.tools.retire_delete_review();
        self.pane.mark_scan_epoch = self.pane.mark_scan_epoch.wrapping_add(1);
        self.scan_error = None;
        let request = self.request(KvReadKind::Scan {
            cursor,
            pattern: self.pattern.clone(),
            key_type: self.key_type,
            persistent: self.persistent,
        });
        self.scan_request = Some(request.request_id);
        request
    }

    pub(super) fn can_refresh_keys(&self) -> bool {
        !self.overview_visible
            && self.pane.db_index.is_some()
            && self.server_folders.is_none()
            && self.scan_request.is_none()
            && self.detail_request.is_none()
            && self.tools.request.is_none()
            && self.edit_request.is_none()
    }

    pub(super) fn refresh_keys(&mut self) -> Option<KvRead> {
        if !self.can_refresh_keys() || !self.can_leave() {
            return None;
        }
        // Refresh the applied scan; the search field may contain an unapplied draft.
        self.restart_scan()
    }

    pub(super) fn select(&mut self, key: String) -> KvRead {
        self.overview_recent.cancel();
        self.pane.collection_scan = Default::default();
        self.pane.list_pager = list_page::State::default();
        self.selected = Some(key.clone());
        self.detail = None;
        self.detail_error = None;
        let request = self.request(KvReadKind::Detail { key });
        self.pane.collection_scan.owner = request.request_id;
        self.groups = stream_groups::State::new(request.request_id);
        self.string_view = hex::State::new(request.request_id);
        self.detail_request = Some(request.request_id);
        request
    }

    pub(super) fn restart_scan(&mut self) -> Option<KvRead> {
        self.pane.mark_scan_epoch = self.pane.mark_scan_epoch.wrapping_add(1);
        self.started = false;
        self.cursor = 0;
        self.keys.clear();
        self.seen.clear();
        self.collapsed_folders.clear();
        self.server_folders = None;
        self.tools.clear_marked();
        self.pane.collection_scan = Default::default();
        self.pane.list_pager = list_page::State::default();
        self.selected = None;
        self.groups = Default::default();
        self.string_view = hex::State::default();
        self.scan_request = None;
        self.pane.first_attach_scan = None;
        self.detail_request = None;
        self.detail = None;
        self.detail_error = None;
        self.next_page()
    }

    pub(super) fn can_change_view(&mut self) -> bool {
        if self.edit_request.is_some() {
            self.edit_notice = Some("Wait for Redis to confirm the save.".into());
            return false;
        }
        if self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.value.text != draft.original)
        {
            self.edit_notice = Some("Unsaved changes. Save or discard them before leaving.".into());
            return false;
        }
        true
    }

    pub(super) fn can_leave(&mut self) -> bool {
        if !self.can_change_view() {
            return false;
        }
        self.draft = None;
        self.edit_notice = None;
        true
    }

    pub(super) fn begin_edit(&mut self, mode: EditMode, original: String) {
        if self.writable && self.edit_request.is_none() && self.can_leave() {
            self.draft = Some(Draft {
                mode,
                value: TextEdit::new(original.clone()),
                original,
            });
        }
    }

    pub(super) fn submit(&mut self) -> Option<KvRead> {
        if !self.writable || self.edit_request.is_some() {
            return None;
        }
        let draft = self.draft.as_ref()?;
        if draft.value.text == draft.original {
            return None;
        }
        let key = self.selected.clone()?;
        let change = match draft.change() {
            Ok(change) => change,
            Err(error) => {
                self.edit_notice = Some(error.into());
                return None;
            }
        };
        let request = self.request(KvReadKind::Edit { key, change });
        self.edit_request = Some(request.request_id);
        self.edit_notice = None;
        Some(request)
    }
}
