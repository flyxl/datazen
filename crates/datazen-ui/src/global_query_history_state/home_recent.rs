//! Connection Home's exact attachment-scoped recent query projection.
use super::{GlobalQueryHistoryState, HomeRecent, HomeRecentRow, HomeRecentRows};
use crate::state_def::AppState;
use datazen_ui_api::{
    native_navigator_objects::Attachment, AdapterJob, GlobalQueryHistoryEpoch,
    GlobalQueryHistoryOrder, GlobalQueryHistoryPage, GlobalQueryHistoryRequest,
};
use rune::Tx;

const HOME_RECENT_LIMIT: usize = 3;

fn small_preview(text: &str, limit: usize) -> String {
    let mut chars = text.trim_start().chars();
    let mut preview: String = chars
        .by_ref()
        .take(limit)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if chars.next().is_some() {
        preview.push('…');
    }
    preview
}

impl GlobalQueryHistoryState {
    pub(super) fn observe_home(
        &mut self,
        current: Option<Attachment>,
    ) -> Option<(GlobalQueryHistoryEpoch, GlobalQueryHistoryRequest)> {
        let Some(owner) = current else {
            self.home_recent = None;
            return None;
        };
        if self
            .home_recent
            .as_ref()
            .is_some_and(|recent| recent.owner == owner)
        {
            return None;
        }
        let epoch = self.issue_epoch();
        let request = GlobalQueryHistoryRequest {
            // An actual attachment id, not the global dialog's "all" sentinel.
            connection_id: Some(owner.connection.clone()),
            database: None,
            schema: None,
            search: String::new(),
            range_days: None,
            order: GlobalQueryHistoryOrder::Recent,
        };
        self.home_recent = Some(HomeRecent {
            owner,
            epoch,
            rows: HomeRecentRows::Pending,
        });
        Some((epoch, request))
    }

    pub(super) fn deliver_home(
        &mut self,
        current: Option<&Attachment>,
        epoch: GlobalQueryHistoryEpoch,
        result: Result<GlobalQueryHistoryPage, String>,
    ) -> bool {
        let Some(recent) = self
            .home_recent
            .as_mut()
            .filter(|recent| recent.epoch == epoch)
        else {
            return false;
        };
        if current != Some(&recent.owner) {
            self.home_recent = None;
            return true;
        }
        if !matches!(recent.rows, HomeRecentRows::Pending) {
            return true;
        }
        recent.rows = match result {
            Ok(page) => {
                let mut ids = std::collections::HashSet::new();
                // Inspect all returned rows before picking the first three.
                // A mixed/unknown list is a bad response, not data to salvage.
                if page.entries.iter().any(|row| {
                    row.connection_id != recent.owner.connection
                        || row.record.id.is_empty()
                        || !ids.insert(row.record.id.as_str())
                }) {
                    HomeRecentRows::Failed
                } else {
                    HomeRecentRows::Loaded(
                        page.entries
                            .into_iter()
                            .take(HOME_RECENT_LIMIT)
                            .map(|row| HomeRecentRow {
                                sql_preview: small_preview(&row.record.sql, 180),
                                database: row
                                    .record
                                    .database
                                    .as_deref()
                                    .filter(|db| !db.is_empty())
                                    .map(|db| small_preview(db, 72)),
                                execution_time_ms: row.execution_time_ms,
                            })
                            .collect(),
                    )
                }
            }
            Err(_) => HomeRecentRows::Failed,
        };
        true
    }

    pub(super) fn visible_home_rows(&self, current: &Attachment) -> Option<&HomeRecentRows> {
        self.home_recent
            .as_ref()
            .filter(|recent| &recent.owner == current)
            .map(|recent| &recent.rows)
    }
}

impl AppState {
    pub(crate) fn tick_home_recent_queries(&mut self, tx: &mut Tx) -> bool {
        let current = crate::views::connected_home_recent_owner(self);
        let had_recent = self.global_query_history.home_recent.is_some();
        let owner_absent = current.is_none();
        let next = self.global_query_history.observe_home(current);
        let requested = next.is_some();
        if let Some((epoch, request)) = next {
            // Recheck the exact painted owner immediately before dispatch.
            let owner = crate::views::connected_home_recent_owner(self);
            let current = self
                .global_query_history
                .home_recent
                .as_ref()
                .is_some_and(|recent| owner.as_ref() == Some(&recent.owner));
            if !current
                || !self
                    .desktop
                    .begin_job(AdapterJob::ReadGlobalQueryHistory { epoch, request })
            {
                self.global_query_history
                    .deliver_home(owner.as_ref(), epoch, Err(String::new()));
            }
        }
        if self
            .global_query_history
            .home_recent
            .as_ref()
            .is_some_and(|recent| matches!(recent.rows, HomeRecentRows::Pending))
        {
            tx.wake_after(std::time::Duration::from_millis(40));
        }
        requested || (had_recent && owner_absent)
    }

    pub(crate) fn rendered_home_recent_queries(&self) -> Option<&HomeRecentRows> {
        let owner = crate::views::connected_home_recent_owner(self)?;
        self.global_query_history.visible_home_rows(&owner)
    }
}
