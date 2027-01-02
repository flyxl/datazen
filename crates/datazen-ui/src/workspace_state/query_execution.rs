use super::{query_database_target, query_error_display};
use crate::components::sql_editor::completion::SqlCompletionDialect;
use crate::state_def::AppState;
use crate::types::Section;
use datazen_ui_api::AdapterJob;
use datazen_ui_api::{QueryApi, QueryDatabaseContext};
use rune::Tx;

impl AppState {
    fn query_database_context(&self) -> Option<QueryDatabaseContext> {
        self.desktop.native_query_database_context().or_else(|| {
            if !self.desktop.supports_catalog_query_database_selection() {
                return None;
            }
            let current = self.desktop.native_from_catalog_target()?;
            let databases = &self.connection.desktop_catalog.as_ref()?.databases;
            if databases.len() < 2 || !databases.iter().any(|db| db.name == current.database) {
                return None;
            }
            let choices = databases.iter().map(|db| db.name.clone()).collect();
            Some(QueryDatabaseContext { current, choices })
        })
    }

    pub(crate) fn query_database_selection(&self) -> Option<(u32, QueryDatabaseContext)> {
        if !self.query_editor_matches_connection() {
            return None;
        }
        let tab = self.tabs.selected_query()?;
        let mut context = self.query_database_context()?;
        if self.connection.desktop_connection.as_deref() != Some(context.current.connection_id.as_str())
            || self.connection.connect_loading.is_some()
        {
            return None;
        }
        if let Some(target) = self.query.query_database_targets.get(&tab.id) {
            context.current = target.clone();
        }
        Some((tab.id, context))
    }

    pub(crate) fn native_from_completion_scope(
        &self,
    ) -> Option<crate::sql_editor::CompletionScope> {
        if self.active != Section::Workspace
            || self.connection.connect_loading.is_some()
            || self.connection.desktop_catalog.is_none()
            || !self.query_editor_matches_connection()
        {
            return None;
        }
        let tab = self.tabs.selected_query()?;
        let default = self.desktop.native_from_catalog_target()?;
        if self.connection.desktop_connection.as_deref() != Some(default.connection_id.as_str()) {
            return None;
        }
        let target = if let Some(target) = self.query.query_database_targets.get(&tab.id) {
            let context = self.query_database_context()?;
            if target.connection_id != default.connection_id
                || context.current.connection_id != default.connection_id
                || !context.choices.contains(&target.database)
            {
                return None;
            }
            target.clone()
        } else {
            default
        };
        Some(crate::sql_editor::CompletionScope {
            tab_id: tab.id,
            session_generation: self.connection.navigator_value_search_session_generation?,
            target,
        })
    }

    pub(crate) fn catalog_completion_current(&self) -> bool {
        self.query.active_editor.sql
            .alias_completion_serial()
            .is_none_or(|serial| self.alias_completion_current(serial))
            && self
                .query.active_editor.sql
                .completion_scope()
                .is_none_or(|old| self.native_from_completion_scope().as_ref() == Some(old))
    }

    pub(crate) fn native_completion_has_verified_catalog_dialect(
        &self,
        scope: &crate::sql_editor::CompletionScope,
    ) -> bool {
        self.desktop
            .native_sql_format_context()
            .is_some_and(|context| {
                context.language == SqlCompletionDialect::CATALOG_LANGUAGE
                    && context.session_generation == scope.session_generation
                    && context.default_target.connection_id == scope.target.connection_id
            })
    }

    pub(crate) fn refresh_native_from_completion(&mut self) {
        if self.request_alias_columns(false) {
            return;
        }
        if let Some(scope) = self.native_from_completion_scope() {
            if let Some(catalog) = self.connection.desktop_catalog.as_ref() {
                let policy = self
                    .native_completion_has_verified_catalog_dialect(&scope)
                    .then(|| self.editor_completion_quote_policy());
                self.query.active_editor.sql
                    .refresh_from_catalog_with_policy(scope, catalog, policy);
            }
        }
    }

    pub(crate) fn query_completion_refresh_connection(&self) -> Option<&str> {
        let connection = self.connection.desktop_connection.as_deref()?;
        (self.active == Section::Workspace
            && self.query_editor_matches_connection()
            && self.connection.connect_loading.is_none()
            && self.query.query_loading.is_none()
            && self.query.native_query.is_none()
            && self
                .connection.desktop_catalog
                .as_ref()
                .is_some_and(|catalog| !catalog.databases.is_empty()))
        .then_some(connection)
    }

    pub(crate) fn request_query_completion_refresh(&mut self) {
        let Some(connection) = self.query_completion_refresh_connection() else {
            return;
        };
        let Some(serial) = self.query.query_completion_refresh_serial.checked_add(1) else {
            let _ = self
                .query.query_completion_refresh
                .apply_refresh(Err("The metadata refresh could not be started.".into()));
            return;
        };
        if !self.query.query_completion_refresh.can_begin(Some(connection)) {
            return;
        }
        let connection_id = connection.to_owned();
        if !self.query.query_completion_refresh.begin_refresh(&connection_id) {
            return;
        }
        self.query.query_completion_refresh_serial = serial;
        self.query.active_editor.results.notice = None;
        if !self.desktop.begin_job(AdapterJob::RefreshQueryCompletion {
            serial,
            connection_id,
        }) {
            let _ = self
                .query.query_completion_refresh
                .apply_refresh(Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into()));
        }
    }

    pub(crate) fn request_native_query_completion(&mut self) {
        if self.request_alias_columns(true) {
            return;
        }
        let scope = self.native_from_completion_scope();
        let policy = scope
            .as_ref()
            .filter(|scope| self.native_completion_has_verified_catalog_dialect(scope))
            .map(|_| self.editor_completion_quote_policy());
        self.query.active_editor.sql
            .request_completion_with_policy(scope.zip(self.connection.desktop_catalog.as_ref()), policy);
    }

    pub(crate) fn query_database_target(&self) -> Option<datazen_ui_api::NativeQueryDatabase> {
        query_database_target::resolve(self)
    }

    pub fn run_query_script(&mut self) {
        self.run_query_script_with_owner(None);
    }

    pub(crate) fn run_query_ask_script(
        &mut self,
        owner: crate::query_editor_tabs::execution_ask::AskOwner,
    ) {
        self.run_query_script_with_owner(Some(owner));
    }

    fn run_query_script_with_owner(
        &mut self,
        ask_owner: Option<crate::query_editor_tabs::execution_ask::AskOwner>,
    ) {
        if self.connection.connect_loading.is_some() || !self.desktop.supports_native_query_script() {
            return;
        }
        if self.query.query_database_switch.busy()
            || self.query.native_query.is_some()
            || self.query.query_loading.is_some()
        {
            self.query_action_notice("A query is still running.");
            return;
        }
        let Some(tab_id) = self.tabs.selected_query().map(|tab| tab.id) else {
            return;
        };
        if !self.bind_query_editor_for_execution() {
            return;
        }
        let prepared =
            match crate::sql_editor::bind_params::prepare_for_execution(self, self.query.active_editor.sql.doc()) {
                Ok(prepared) => prepared,
                Err(missing) => {
                    let notice = crate::i18n::t("query.editor.param.missingValue")
                        .replace("{token}", &missing.label);
                    self.show_result_message(crate::ui::result_message::MessageKind::Error, notice);
                    return;
                }
            };
        let sql = prepared.sql;
        let history_sql = prepared.history_sql;
        let history_values = prepared.history_values;
        let display_sql = history_sql.as_deref().unwrap_or(&sql).to_owned();
        let generation = self.next_query_generation();
        self.query.query_database_picker_tab = None;
        let started = if let Some(owner) = ask_owner {
            self.desktop.begin_owned_native_query_with_history(
                tab_id,
                generation,
                sql,
                owner.target,
                Some(owner.attachment),
                true,
                history_sql,
            )
        } else if let Some(target) = self.query_database_target() {
            self.desktop.begin_owned_native_query_with_history(
                tab_id,
                generation,
                sql,
                target,
                None,
                true,
                history_sql,
            )
        } else {
            self.desktop
                .begin_native_query_script_with_history(generation, sql, history_sql)
        };
        if started {
            crate::sql_editor::bind_params::record_history(self, &history_values);
            crate::app::dropped_sql::mark_run(self, generation, true);
            self.query.active_editor.results.notice = None;
            self.query.query_loading = Some(generation);
            self.bind_query_result_delivery(generation);
            self.query.native_query = Some(crate::native_query_close::NativeQuery::new(
                generation,
                tab_id,
                display_sql,
            ));
        } else {
            self.query_action_notice("The SELECT script could not start.");
        }
    }

    pub(super) fn deliver_query_script(
        &mut self,
        generation: u32,
        pages: Result<Vec<datazen_ui_api::NativeQueryScriptPage>, String>,
    ) {
        let Some(slot) = self.query_result_delivery_slot(generation) else {
            return;
        };
        let executed = self
            .query.native_query
            .as_ref()
            .filter(|query| query.generation == generation)
            .and_then(|query| {
                let sql = query.display_sql();
                self.desktop
                    .editor_statement_ranges(sql)?
                    .ok()
                    .map(|ranges| {
                        ranges
                            .into_iter()
                            .map(|range| sql.get(range).unwrap_or_default().trim().to_owned())
                            .collect::<Vec<_>>()
                    })
            })
            .unwrap_or_default();
        let mut statements = executed.into_iter();
        self.finish_running_query(generation, false);
        if self.query.query_loading == Some(generation) {
            self.query.query_loading = None;
        }
        if generation != self.query.query_generation {
            return;
        }
        let Some((session, next_id)) = self.query.result_slot(slot)
        else {
            return;
        };
        let pages = match pages {
            Ok(pages) => pages,
            Err(error) => {
                if query_error_display::is_sql_error(&error) {
                    session.mount(Some(generation), next_id);
                    let _ = session.deliver_failure(generation, &error);
                } else {
                    session.notice = Some(error);
                }
                return;
            }
        };
        let mut first_id = None;
        for page in pages {
            if let Some(tab) = session.deliver_page(
                first_id.is_none().then_some(generation),
                page.page,
                None,
                next_id,
                || false,
            ) {
                first_id.get_or_insert(tab.id);
                tab.artifact = page.artifact;
                tab.published_results = page.published;
                tab.executed_sql = statements.next().unwrap_or_default();
            }
        }
        if let Some(id) = first_id {
            session.select(id);
        }
    }

    fn reject_quoted_literal(&mut self, sql: &str) -> bool {
        let hint = self
            .current_desktop_profile()
            .and_then(|profile| crate::database_types::quoted_literal_hint(&profile.engine, sql));
        let Some(key) = hint else {
            return false;
        };
        let message = crate::i18n::with_language(self.builtin_language(), || crate::i18n::t(key));
        self.show_result_message(crate::ui::result_message::MessageKind::Error, message);
        true
    }

    pub fn run_query(&mut self) {
        self.run_query_with_owner(
            None,
            crate::query_editor_tabs::execution_ask::Opener::Editor,
        );
    }

    pub(crate) fn run_query_from(
        &mut self,
        tx: &mut Tx,
        opener: crate::query_editor_tabs::execution_ask::Opener,
    ) {
        self.run_query_with_owner(None, opener);
        self.focus_new_query_review(tx);
    }

    pub(crate) fn run_query_ask_canonical(
        &mut self,
        owner: crate::query_editor_tabs::execution_ask::AskOwner,
        tx: &mut Tx,
        opener: crate::query_editor_tabs::execution_ask::Opener,
    ) {
        self.run_query_with_owner(Some(owner), opener);
        self.focus_new_query_review(tx);
    }

    fn run_query_with_owner(
        &mut self,
        ask_owner: Option<crate::query_editor_tabs::execution_ask::AskOwner>,
        opener: crate::query_editor_tabs::execution_ask::Opener,
    ) {
        if self.query_review_pending()
            || self.query.query_database_switch.busy()
            || self.connection.connect_loading.is_some()
            || !self.bind_query_editor_for_execution()
        {
            return;
        }
        let Some(editor_tab) = self.tabs.selected().map(|tab| tab.id) else {
            return;
        };
        let native = self.desktop.supports_native_query_stop();
        if native && self.query.native_query.is_some() {
            self.query_action_notice("A query is still running.");
            return;
        }
        let review_owner = match self.query_review_owner(ask_owner.as_ref()) {
            Ok(owner) => owner,
            Err(error) => {
                self.query_action_notice(error);
                return;
            }
        };
        let canonical_only = ask_owner.is_some() || review_owner.is_some();
        self.query.active_editor.results.notice = None;
        let sql = match self.query.active_editor.sql.query_execution_text(|doc| {
            let answer = self.desktop.editor_statement_ranges(doc);
            if canonical_only {
                Some(crate::query_editor_tabs::execution_ask::canonical_ranges(
                    doc, answer,
                ))
            } else {
                answer
            }
        }) {
            Ok(Some(sql)) => sql,
            Ok(None) => return,
            Err(error) => {
                self.show_result_message(crate::ui::result_message::MessageKind::Error, error);
                return;
            }
        };
        if review_owner.is_none()
            && self.defer_unclosed_native_transaction(editor_tab, sql.clone(), ask_owner.clone())
        {
            return;
        }
        if let Some(owner) = review_owner {
            self.prepare_query_review(editor_tab, sql, owner, opener);
        } else {
            self.issue_prepared_query(editor_tab, sql, ask_owner, None);
        }
    }

    pub(crate) fn issue_prepared_query(
        &mut self,
        editor_tab: u32,
        sql: String,
        ask_owner: Option<crate::query_editor_tabs::execution_ask::AskOwner>,
        read_only_notice: Option<crate::query_editor_tabs::execution_review::ReadOnlyNoticeScope>,
    ) {
        let canonical_only = ask_owner.is_some();
        let native = self.desktop.supports_native_query_stop();
        let prepared = match crate::sql_editor::bind_params::prepare_for_execution(self, &sql) {
            Ok(prepared) => prepared,
            Err(missing) => {
                let notice = crate::i18n::t("query.editor.param.missingValue")
                    .replace("{token}", &missing.label);
                self.show_result_message(crate::ui::result_message::MessageKind::Error, notice);
                return;
            }
        };
        let sql = prepared.sql;
        let history_sql = prepared.history_sql;
        let history_values = prepared.history_values;
        let display_sql = history_sql.as_deref().unwrap_or(&sql).to_owned();
        if self.reject_quoted_literal(&sql) {
            return;
        }
        let previous_selected = self.query.active_editor.results.selected;
        let generation = self.next_query_generation();
        let target = ask_owner
            .as_ref()
            .map(|owner| owner.target.clone())
            .or_else(|| self.query_database_target());
        let owner_target = target
            .clone()
            .or_else(|| self.desktop.native_from_catalog_target());
        self.query.active_editor.results.notice = None;
        let tab_id = self
            .query.active_editor.results
            .mount(Some(generation), self.query.query_editor_tabs.result_ids());
        if let Some(tab) = self.query.active_editor.results.selected_mut() {
            tab.executed_sql.clone_from(&display_sql);
            tab.owner_editor_tab = Some(editor_tab);
            tab.owner_target.clone_from(&owner_target);
        }
        self.query.active_editor.results.focused = false;
        self.query.query_database_picker_tab = None;
        let notice_owner = ask_owner.clone();
        let demo = !canonical_only && target.is_none() && !native && self.demo_fallback_allowed();
        let demo_sql = demo.then(|| sql.clone());
        let started = if let Some(owner) = ask_owner {
            self.desktop.begin_owned_native_query_with_history(
                editor_tab,
                generation,
                sql,
                owner.target,
                Some(owner.attachment),
                false,
                history_sql,
            )
        } else if let Some(target) = owner_target.as_ref() {
            self.desktop.begin_owned_native_query_with_history(
                editor_tab,
                generation,
                sql,
                target.clone(),
                None,
                false,
                history_sql,
            )
        } else {
            self.desktop
                .begin_job(AdapterJob::RunQuery { generation, sql })
        };
        if started {
            crate::sql_editor::bind_params::record_history(self, &history_values);
            crate::app::dropped_sql::mark_run(self, generation, false);
            self.query.query_loading = Some(generation);
            self.bind_query_result_delivery(generation);
            if native {
                if let (Some(owner), Some(scope)) = (notice_owner, read_only_notice) {
                    self.arm_query_read_only_flight(editor_tab, generation, owner, scope);
                }
                if let Some(tab) = self.tabs.selected() {
                    self.query.native_query = Some(crate::native_query_close::NativeQuery::new(
                        generation,
                        tab.id,
                        display_sql,
                    ));
                }
            }
            return;
        }
        if let Some(sql) = demo_sql {
            if let Ok(page) = self.workspace.execute(&sql) {
                self.deliver_query_result(generation, page);
                return;
            }
            self.query.query_loading = None;
        }
        let _ = self.close_query_result_tab(tab_id);
        if self.query.active_editor.results.selected != previous_selected {
            if let Some(prev) = previous_selected {
                let _ = self.select_query_result_tab(prev);
            }
        }
        if !demo {
            self.query_action_notice(if target.is_some() {
                "The selected query database is no longer available."
            } else {
                "The query worker could not start the statement."
            });
        }
    }
}
