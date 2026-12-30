//! One-use, connection-scoped Clear review for the mounted Query toolbar only.
use crate::{
    query_editor_tabs::QueryEditorViewport, state_def::AppState, types::QuerySidebarPanel,
    views::query::query_sidebar_section::HistoryScope,
};
use datazen_ui_api::{
    toolbar_query_history_clear::{
        ToolbarHistoryClearError as Error, ToolbarHistoryClearOutcome as Outcome,
        ToolbarHistoryClearOwner as Owner, ToolbarHistoryClearRequestedScope as Scope,
        ToolbarHistoryClearTicket as Ticket,
    },
    AdapterJob,
};

pub(crate) const TRIGGER: &str = "toolbar-history-clear";
pub(crate) const CANCEL: &str = "toolbar-history-clear-cancel";
pub(crate) const ACCEPT: &str = "toolbar-history-clear-accept";

#[derive(Clone)]
struct Origin {
    editor: QueryEditorViewport,
    owner: Owner,
    scope: Scope,
    selected_db: Option<String>,
}

enum Phase {
    Reviewing,
    Ready {
        count: u64,
        ticket: Ticket,
        expires: Option<f64>,
    },
    Committing,
}

impl Phase {
    /// Cancellation acknowledgments and late replies never consume another phase.
    fn accepts(&self, reply: &Result<Outcome, Error>) -> bool {
        matches!(
            (self, reply),
            (Self::Reviewing, Ok(Outcome::Reviewed { .. }) | Err(_))
                | (Self::Committing, Ok(Outcome::Committed { .. }) | Err(_))
        )
    }
}

struct Pending {
    origin: Origin,
    phase: Phase,
}

#[derive(Clone, Copy)]
pub(crate) enum Notice {
    Nothing,
    Changed,
    Unavailable,
    Done(u64),
}

#[derive(Default)]
pub(crate) struct ToolbarHistoryClearState {
    epoch: u64,
    pending: Option<Pending>,
    notice: Option<(Origin, Notice)>,
    focus: Option<(Origin, &'static str)>,
}

fn ticket_for_review(count: u64, ticket: Option<Ticket>) -> Option<(u64, Ticket)> {
    ticket.filter(|_| count > 0).map(|ticket| (count, ticket))
}

fn safe_database(database: &str) -> bool {
    !database.is_empty()
        && database.len() <= 512
        && database.trim() == database
        && !database.chars().any(char::is_control)
        && !database.contains(['/', '\\'])
        && !std::path::Path::new(database).is_absolute()
}

impl AppState {
    fn toolbar_history_clear_origin(&self, epoch: u64) -> Option<Origin> {
        if !cfg!(unix)
            || !self.session_open()
            || !self.query_sidebar_shows(QuerySidebarPanel::History)
            || self.database_row_er_foreground()
            || !self.query_history.search.text.is_empty()
            || self.query_history.search.is_composing()
            || self.sql.composition().is_some()
            || crate::app::workspace_fallback_keys_blocked(self)
            || self.connection_dialog_open
            || self.import_dialog_open
            || self.running_close_request.is_some()
            || self.titlebar_menu.open_menu.is_some()
            || self.theme_toggle_open
        {
            return None;
        }
        let editor = self
            .query_editor_viewport()
            .filter(|editor| editor.owns_current_query(self))?;
        let tab = self.tabs.selected()?.id;
        let attachment = self.desktop.native_navigator_objects_attachment()?;
        if self.desktop_connection.as_deref() != Some(attachment.connection.as_str())
            || attachment.attachment_token.len() != 64
            || !attachment
                .attachment_token
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        let selected_db = self
            .query_database_selection()
            .and_then(|(_, context)| {
                (context.current.connection_id == attachment.connection)
                    .then_some(context.current.database)
            })
            .or_else(|| attachment.default_database.clone());
        let scope = match self.query_history.scope {
            HistoryScope::Current => {
                let database = selected_db.as_ref().filter(|db| safe_database(db))?;
                // The destructive protocol cannot authorize a Query tab's
                // override if it differs from the host attachment's current DB.
                if attachment.default_database.as_ref() != Some(database) {
                    return None;
                }
                Scope::CurrentExactDb {
                    database: database.clone(),
                }
            }
            HistoryScope::All => Scope::AllForConnection,
        };
        Some(Origin {
            editor,
            owner: Owner {
                epoch,
                editor_tab: tab,
                connection_id: attachment.connection,
                session_generation: attachment.generation,
                attachment_token: attachment.attachment_token,
            },
            scope,
            selected_db,
        })
    }

    fn toolbar_history_clear_is_current(&self, saved: &Origin) -> bool {
        saved.editor.owns_current_query(self)
            && self
                .toolbar_history_clear_origin(saved.owner.epoch)
                .is_some_and(|live| {
                    live.owner == saved.owner
                        && live.scope == saved.scope
                        && live.selected_db == saved.selected_db
                })
    }

    pub(crate) fn can_review_toolbar_history_clear(&self) -> bool {
        self.toolbar_history_clear.pending.is_none()
            && self.toolbar_history_clear_origin(1).is_some()
    }

    fn current_clear(&self) -> Option<&Pending> {
        self.toolbar_history_clear
            .pending
            .as_ref()
            .filter(|p| self.toolbar_history_clear_is_current(&p.origin))
    }

    pub(crate) fn toolbar_history_clear_awaiting_review(&self) -> Option<u64> {
        let pending = self.current_clear()?;
        matches!(pending.phase, Phase::Reviewing).then_some(pending.origin.owner.epoch)
    }

    pub(crate) fn toolbar_history_clear_running(&self) -> bool {
        self.current_clear()
            .is_some_and(|p| matches!(p.phase, Phase::Reviewing | Phase::Committing))
    }

    pub(crate) fn toolbar_history_clear_notice(&self) -> Option<Notice> {
        let (origin, notice) = self.toolbar_history_clear.notice.as_ref()?;
        self.toolbar_history_clear_is_current(origin)
            .then_some(*notice)
    }

    pub(crate) fn toolbar_history_clear_dialog(&self) -> Option<(u64, &Scope, u64)> {
        let Pending {
            origin,
            phase: Phase::Ready { count, .. },
        } = self.current_clear()?
        else {
            return None;
        };
        Some((origin.owner.epoch, &origin.scope, *count))
    }

    pub(crate) fn review_toolbar_history_clear(&mut self) {
        if self.toolbar_history_clear.pending.is_some()
            || crate::app::workspace_fallback_keys_blocked(self)
            || self.connection_dialog_open
            || self.import_dialog_open
            || self.running_close_request.is_some()
            || self.native_query_favorite_active()
        {
            return;
        }
        let Some(epoch) = self.toolbar_history_clear.epoch.checked_add(1) else {
            return;
        };
        let Some(origin) = self.toolbar_history_clear_origin(epoch) else {
            return;
        };
        self.toolbar_history_clear.epoch = epoch;
        self.toolbar_history_clear.notice = None;
        self.toolbar_history_clear.focus = None;
        self.dismiss_query_point_menus();
        let submitted = self
            .desktop
            .begin_job(AdapterJob::ReviewToolbarHistoryClear {
                owner: origin.owner.clone(),
                scope: origin.scope.clone(),
            });
        if submitted {
            self.toolbar_history_clear.pending = Some(Pending {
                origin,
                phase: Phase::Reviewing,
            });
        } else {
            self.finish_toolbar_history_clear(origin, Notice::Unavailable, false);
        }
    }

    // Retire pre-confirm work at the dock boundary, even when the same
    // editor can immediately reopen History before the next poll.
    pub(crate) fn retire_toolbar_history_clear(&mut self) {
        if let Some(epoch) = self
            .toolbar_history_clear
            .pending
            .as_ref()
            .filter(|pending| !matches!(&pending.phase, Phase::Committing))
            .map(|pending| pending.origin.owner.epoch)
        {
            self.dismiss_toolbar_history_clear(epoch, false);
        }
        self.toolbar_history_clear.focus = None;
    }

    pub(crate) fn dismiss_toolbar_history_clear(&mut self, epoch: u64, return_focus: bool) {
        // A confirmed request cannot be canceled retroactively.
        let Some(Pending { origin, phase }) = self
            .toolbar_history_clear
            .pending
            .take_if(|p| p.origin.owner.epoch == epoch && !matches!(p.phase, Phase::Committing))
        else {
            return;
        };
        let ticket = match phase {
            Phase::Ready { ticket, .. } => Some(ticket),
            _ => None,
        };
        let _ = self
            .desktop
            .begin_job(AdapterJob::CancelToolbarHistoryClear {
                owner: origin.owner.clone(),
                ticket,
            });
        self.toolbar_history_clear.focus =
            if return_focus && self.toolbar_history_clear_is_current(&origin) {
                Some((origin, TRIGGER))
            } else {
                None
            };
    }

    pub(crate) fn confirm_toolbar_history_clear(&mut self, epoch: u64) {
        if self
            .toolbar_history_clear_dialog()
            .map(|(current, _, _)| current)
            != Some(epoch)
        {
            return;
        }
        let Some(Pending {
            origin,
            phase: Phase::Ready { ticket, .. },
        }) = self.toolbar_history_clear.pending.take()
        else {
            return;
        };
        self.toolbar_history_clear.focus = None;
        if self
            .desktop
            .begin_job(AdapterJob::ConfirmToolbarHistoryClear {
                owner: origin.owner.clone(),
                ticket: ticket.clone(),
            })
        {
            self.toolbar_history_clear.pending = Some(Pending {
                origin,
                phase: Phase::Committing,
            });
        } else {
            let _ = self
                .desktop
                .begin_job(AdapterJob::CancelToolbarHistoryClear {
                    owner: origin.owner.clone(),
                    ticket: Some(ticket),
                });
            self.finish_toolbar_history_clear(origin, Notice::Unavailable, true);
        }
    }

    fn finish_toolbar_history_clear(&mut self, origin: Origin, notice: Notice, restore: bool) {
        if self.toolbar_history_clear_is_current(&origin) {
            if restore {
                self.toolbar_history_clear.focus = Some((origin.clone(), TRIGGER));
            }
            self.toolbar_history_clear.notice = Some((origin, notice));
        }
    }

    pub(crate) fn deliver_toolbar_history_clear(
        &mut self,
        epoch: u64,
        result: Result<Outcome, Error>,
    ) {
        let Some(pending) = self.toolbar_history_clear.pending.as_ref() else {
            return;
        };
        if pending.origin.owner.epoch != epoch || !pending.phase.accepts(&result) {
            return;
        }
        if !matches!(&pending.phase, Phase::Committing)
            && !self.toolbar_history_clear_is_current(&pending.origin)
        {
            self.dismiss_toolbar_history_clear(epoch, false);
            return;
        }
        let Some(pending) = self.toolbar_history_clear.pending.take() else {
            return;
        };
        match result {
            Ok(Outcome::Reviewed { count, ticket }) => {
                if let Some((count, ticket)) = ticket_for_review(count, ticket) {
                    self.toolbar_history_clear.focus = Some((pending.origin.clone(), CANCEL));
                    self.toolbar_history_clear.pending = Some(Pending {
                        origin: pending.origin,
                        phase: Phase::Ready {
                            count,
                            ticket,
                            expires: None,
                        },
                    });
                } else {
                    self.finish_toolbar_history_clear(
                        pending.origin,
                        if count == 0 {
                            Notice::Nothing
                        } else {
                            Notice::Unavailable
                        },
                        false,
                    );
                }
            }
            Ok(Outcome::Committed { count }) => {
                if self.toolbar_history_clear_is_current(&pending.origin) {
                    self.refresh_query_history_if_open();
                }
                self.finish_toolbar_history_clear(pending.origin, Notice::Done(count), true);
            }
            Ok(Outcome::Canceled) => {}
            Err(error) => {
                let notice = match error {
                    Error::NothingToClear => Notice::Nothing,
                    Error::InvalidScope | Error::SessionChanged | Error::Stale => Notice::Changed,
                    Error::Busy | Error::Unavailable => Notice::Unavailable,
                };
                let restore = matches!(&pending.phase, Phase::Committing);
                self.finish_toolbar_history_clear(pending.origin, notice, restore);
            }
        }
    }

    pub(crate) fn poll_toolbar_history_clear(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
        let stale = self
            .toolbar_history_clear
            .pending
            .as_ref()
            .and_then(|pending| {
                (!matches!(&pending.phase, Phase::Committing)
                    && !self.toolbar_history_clear_is_current(&pending.origin))
                .then_some(pending.origin.owner.epoch)
            });
        if let Some(epoch) = stale {
            self.dismiss_toolbar_history_clear(epoch, false);
        }
        let mut changed = stale.is_some();
        let expired = self
            .toolbar_history_clear
            .pending
            .as_mut()
            .and_then(|pending| {
                let Phase::Ready { expires, .. } = &mut pending.phase else {
                    return None;
                };
                // Slightly shorter than the worker's 120-second lifetime. The
                // worker still independently rejects expired confirmations.
                let deadline = *expires.get_or_insert(now + 110.0);
                if now < deadline {
                    tx.wake_at(deadline);
                    return None;
                }
                Some(pending.origin.clone())
            });
        if let Some(origin) = expired {
            self.dismiss_toolbar_history_clear(origin.owner.epoch, true);
            self.finish_toolbar_history_clear(origin, Notice::Changed, true);
            changed = true;
        }
        if let Some((origin, key)) = self.toolbar_history_clear.focus.take() {
            if self.toolbar_history_clear_is_current(&origin) {
                tx.focus(key, true);
                changed = true;
            }
        }
        if self
            .toolbar_history_clear
            .pending
            .as_ref()
            .is_some_and(|p| !matches!(&p.phase, Phase::Ready { .. }))
        {
            tx.wake_after(std::time::Duration::from_millis(40));
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn fake_worker_sees_only_explicit_confirm_once_and_never_a_stale_scope() {
        use datazen_ui_api::{
            native_navigator_objects::Attachment, ColumnFilter, ColumnSort, ConnectionProfile,
            DesktopAdapter, TablePage, WorkspaceApi,
        };
        use std::{cell::RefCell, rc::Rc};

        struct Worker(Rc<RefCell<Vec<AdapterJob>>>);
        datazen_ui_api::default_desktop_ports!(Worker);

        impl datazen_ui_api::ports::ConnectionPort for Worker {
            fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
                Ok(vec![])
            }

            fn native_navigator_objects_attachment(&self) -> Option<Attachment> {
                Some(Attachment {
                    connection: "qa-current".into(),
                    generation: 7,
                    attachment_token: "a".repeat(64),
                    engine: "sqlite".into(),
                    quote_char: '"',
                    default_database: Some("main".into()),
                    object_kinds: vec![],
                    object_databases: vec![],
                    database_counts: false,
                    relation_reads: true,
                    batch_export: false,
                    file_csv_import: false,
                    server_status: false,
                    process_list: false,
                    terminate_process: false,
                    privileges: false,
                    grant_options: Vec::new(),
                    revoke_table_privilege: false,
                    drop_privilege_role: false,
                    document_reads: false,
                    document_writes: false,
                })
            }
        }

        impl datazen_ui_api::ports::TablePort for Worker {
            fn read_table_page(
                &mut self,
                _: &str,
                _: u32,
                _: u32,
                _: Option<&ColumnSort>,
                _: Option<&ColumnFilter>,
            ) -> Result<TablePage, String> {
                panic!("no database reads")
            }

            fn commit_cells(
                &mut self,
                _: &str,
                _: &[(u32, String, String)],
            ) -> Result<u32, String> {
                panic!("no database writes")
            }
        }

        impl DesktopAdapter for Worker {
            fn begin_job(&mut self, job: AdapterJob) -> bool {
                self.0.borrow_mut().push(job);
                true
            }
        }

        let jobs = Rc::new(RefCell::new(vec![]));
        let mut state = AppState::default();
        state.desktop = Box::new(Worker(jobs.clone()));
        state.workspace.connect("local").unwrap();
        state.desktop_connection = Some("qa-current".into());
        state.open_query_tab("Query").unwrap();
        state.select_query_sidebar(QuerySidebarPanel::History);
        state.sql.insert("synthetic draft, not SQL");
        state.sql.set_main_selection(12, 1);
        let selection = state.sql.selection().clone();
        jobs.borrow_mut().clear();

        state.review_toolbar_history_clear();
        assert!(
            matches!(&jobs.borrow()[0], AdapterJob::ReviewToolbarHistoryClear {
            scope: Scope::CurrentExactDb { database }, ..
        } if database == "main")
        );
        let first = state.toolbar_history_clear.epoch;
        let reviewed = || {
            Ok(Outcome::Reviewed {
                count: 2,
                ticket: Some(Ticket::from_host_bytes([7; 16])),
            })
        };
        state.deliver_toolbar_history_clear(first, reviewed());
        assert!(state.toolbar_history_clear_dialog().is_some());
        state.dismiss_toolbar_history_clear(first, true);
        state.confirm_toolbar_history_clear(first);
        state.deliver_toolbar_history_clear(first, reviewed());
        assert!(state.toolbar_history_clear_dialog().is_none());
        assert_eq!(
            jobs.borrow()
                .iter()
                .filter(|job| matches!(job, AdapterJob::ConfirmToolbarHistoryClear { .. }))
                .count(),
            0
        );

        state.review_toolbar_history_clear();
        let second = state.toolbar_history_clear.epoch;
        state.deliver_toolbar_history_clear(second, reviewed());
        state.query_history.scope = HistoryScope::All;
        state.confirm_toolbar_history_clear(second);
        state.poll_toolbar_history_clear(0.0, &mut rune::Tx::default());
        assert!(state.toolbar_history_clear_dialog().is_none());
        assert_eq!(
            jobs.borrow()
                .iter()
                .filter(|job| matches!(job, AdapterJob::ConfirmToolbarHistoryClear { .. }))
                .count(),
            0
        );

        state.review_toolbar_history_clear();
        let retired = state.toolbar_history_clear.epoch;
        state.deliver_toolbar_history_clear(retired, reviewed());
        // Legacy close/reopen with the same owner must not resurrect a ticket.
        state.close_query_sidebar();
        state.select_query_sidebar(QuerySidebarPanel::History);
        state.deliver_toolbar_history_clear(retired, reviewed());
        state.confirm_toolbar_history_clear(retired);
        assert!(state.toolbar_history_clear_dialog().is_none());
        assert_eq!(jobs.borrow().iter().filter(|job| matches!(job,
            AdapterJob::CancelToolbarHistoryClear { owner, ticket: Some(_) } if owner.epoch == retired
        )).count(), 1);

        use crate::query_history_state::QueryLibraryDock::{Favorites, History};
        state.open_query_library_dock(Favorites);
        state.review_toolbar_history_clear();
        let retired_pending = state.toolbar_history_clear.epoch;
        state.close_query_library_dock(History);
        state.open_query_library_dock(History);
        state.deliver_toolbar_history_clear(retired_pending, reviewed());
        state.confirm_toolbar_history_clear(retired_pending);
        assert!(state.toolbar_history_clear_dialog().is_none());
        assert!(state.query_library_dock_is_open(Favorites));
        assert_eq!(jobs.borrow().iter().filter(|job| matches!(job,
            AdapterJob::CancelToolbarHistoryClear { owner, ticket: None } if owner.epoch == retired_pending
        )).count(), 1);
        assert_eq!(
            jobs.borrow()
                .iter()
                .filter(|job| matches!(job, AdapterJob::ConfirmToolbarHistoryClear { .. }))
                .count(),
            0
        );

        state.review_toolbar_history_clear();
        let third = state.toolbar_history_clear.epoch;
        state.deliver_toolbar_history_clear(third, Ok(Outcome::Committed { count: 2 }));
        state.deliver_toolbar_history_clear(third, Ok(Outcome::Canceled));
        assert_eq!(state.toolbar_history_clear_awaiting_review(), Some(third));
        state.deliver_toolbar_history_clear(third, reviewed());
        state.deliver_toolbar_history_clear(third, Err(Error::Stale));
        state.dismiss_toolbar_history_clear(first, true);
        state.confirm_toolbar_history_clear(second);
        assert_eq!(
            state
                .toolbar_history_clear_dialog()
                .map(|(epoch, _, count)| (epoch, count)),
            Some((third, 2))
        );
        state.confirm_toolbar_history_clear(third);
        state.deliver_toolbar_history_clear(third, reviewed());
        state.deliver_toolbar_history_clear(third, Ok(Outcome::Canceled));
        state.confirm_toolbar_history_clear(third);
        state.dismiss_toolbar_history_clear(third, true);
        state.close_query_library_dock(History);
        assert!(state.query_library_dock_is_open(Favorites));
        assert!(!jobs.borrow().iter().any(|job| matches!(job,
            AdapterJob::CancelToolbarHistoryClear { owner, .. } if owner.epoch == third
        )));
        assert_eq!(
            jobs.borrow()
                .iter()
                .filter(|job| matches!(job, AdapterJob::ConfirmToolbarHistoryClear { .. }))
                .count(),
            1
        );
        assert!(matches!(
            state
                .toolbar_history_clear
                .pending
                .as_ref()
                .map(|p| &p.phase),
            Some(Phase::Committing)
        ));
        assert_eq!(state.sql.doc(), "synthetic draft, not SQL");
        assert_eq!(state.sql.selection(), &selection);
    }

    #[test]
    fn zero_or_missing_ticket_never_produces_a_confirmable_review() {
        let ticket = Ticket::from_host_bytes([7; 16]);
        assert!(ticket_for_review(0, Some(ticket.clone())).is_none());
        assert!(ticket_for_review(5, None).is_none());
        assert_eq!(
            ticket_for_review(5, Some(ticket)).map(|(count, _)| count),
            Some(5)
        );
        assert!(!safe_database(" main "));
        assert!(!safe_database("/private/file.sqlite"));
        assert!(safe_database("main"));
    }
}
