use crate::graph_canvas::{
    render_decorated_graph, GraphDecorations, GraphPalette, GraphPort, GraphView,
};
use crate::{AppState, Section};
pub use datazen_ui_api::native_query_tool_metadata::{
    Column, QualifiedRelation, ReadData, ReadError, ReadKind, RelationKind,
};
use datazen_ui_api::native_query_tool_metadata::{ReadReceiver, ReadRequest};
use datazen_ui_api::{BuiltinLanguage, NativeQueryDatabase};
use rune::{tok::Theme, El, TextEdit};
use std::{any::Any, collections::BTreeMap, rc::Rc, sync::mpsc::TryRecvError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryToolScope {
    pub tab_id: u32,
    pub session_epoch: u64,
    live_generation: u32,
    pub connection_id: String,
    pub database: String,
    pub engine: String,
    pub connection_read_only: bool,
}

pub struct QueryToolContext<'a> {
    pub scope: &'a QueryToolScope,
    pub editor_revision: u64,
    pub sql: &'a str,
    pub language: BuiltinLanguage,
}

pub type QueryToolAction = Rc<dyn Any>;

pub type BindQueryToolAction<'a> = dyn Fn(El, QueryToolAction) -> El + 'a;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QueryToolFieldId(pub u64);

pub type BindQueryToolField<'a> = dyn Fn(El, QueryToolFieldId) -> El + 'a;

pub type BindQueryToolGraph<'a> = dyn Fn(&GraphView, GraphPalette, &GraphDecorations) -> El + 'a;

pub struct QueryToolRead {
    pub nonce: u64,
    pub kind: ReadKind,
}

pub enum QueryToolEffect {
    None,
    Read(QueryToolRead),
    Close,
    Edit {
        expected_revision: u64,
        edit: QueryToolEdit,
    },
}

pub enum QueryToolEdit {
    FillEmpty(String),
    ReplaceConfirmed(String),
    AppendConfirmed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryToolEditResult {
    Applied { revision: u64 },
    Rejected,
}

pub trait NativeQueryTool {
    fn editor_features(&self) -> Option<&dyn crate::native_editor_features::NativeEditorFeatures> {
        None
    }

    fn entry_label(&self, scope: &QueryToolScope, language: BuiltinLanguage) -> Option<String>;
    fn open(&mut self, _context: &QueryToolContext<'_>) -> Option<QueryToolRead> {
        None
    }
    fn metadata_finished(
        &mut self,
        _context: &QueryToolContext<'_>,
        _nonce: u64,
        _kind: ReadKind,
        _result: Result<ReadData, ReadError>,
    ) {
    }
    fn next_metadata_read(&mut self, _context: &QueryToolContext<'_>) -> Option<QueryToolRead> {
        None
    }
    fn hide(&mut self, _scope: &QueryToolScope) {}
    fn destroy_tab(&mut self, _tab_id: u32, _session_epoch: u64) {}
    fn reset_session(&mut self, _session_epoch: u64) {}
    fn render(
        &self,
        context: &QueryToolContext<'_>,
        theme: Theme,
        dark: bool,
        bind: &BindQueryToolAction<'_>,
        bind_field: &BindQueryToolField<'_>,
    ) -> El;

    fn render_with_graph(
        &self,
        context: &QueryToolContext<'_>,
        theme: Theme,
        dark: bool,
        bind: &BindQueryToolAction<'_>,
        bind_field: &BindQueryToolField<'_>,
        _bind_graph: &BindQueryToolGraph<'_>,
    ) -> El {
        self.render(context, theme, dark, bind, bind_field)
    }

    fn field_mut(&mut self, _field: QueryToolFieldId) -> Option<&mut TextEdit> {
        None
    }

    fn action(
        &mut self,
        context: &QueryToolContext<'_>,
        action: QueryToolAction,
    ) -> QueryToolEffect;
    fn edit_finished(&mut self, _result: QueryToolEditResult) -> bool {
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Mount {
    scope: QueryToolScope,
    token: u64,
    editor_identity: Rc<()>,
}

struct PendingRead {
    request: ReadRequest,
    receiver: ReadReceiver,
}

#[derive(Default)]
pub(crate) struct QueryToolHost {
    pub(crate) provider: Option<Box<dyn NativeQueryTool>>,
    mount: Option<Mount>,
    pending_reads: BTreeMap<ReadKind, PendingRead>,
    discarded_field: TextEdit,
    next_token: u64,
    session_epoch: u64,
}

impl AppState {
    pub(crate) fn query_tool_scope(&self) -> Option<QueryToolScope> {
        if self.query.query_tool.provider.is_none()
            || self.active != Section::Workspace
            || self.connection.native_kv.is_some()
            || self.database_row_er_foreground()
        {
            return None;
        }
        self.query_editor_viewport()
            .filter(|editor| editor.owns_current_query(self))?;
        let tab_id = self.tabs.selected_query()?.id;
        if self.connection.connect_loading.is_some() {
            return None;
        }
        let default = self.desktop.native_query_tool_target()?;
        let target = self
            .query.query_database_targets
            .get(&tab_id)
            .unwrap_or(&default.current);
        if self.connection.desktop_connection.as_deref() != Some(target.connection_id.as_str())
            || default.current.connection_id != target.connection_id
            || target.database.is_empty()
        {
            return None;
        }
        if self.query.query_database_targets.contains_key(&tab_id) {
            let context = self.desktop.native_query_database_context()?;
            if context.current.connection_id != target.connection_id
                || !context.choices.contains(&target.database)
            {
                return None;
            }
        }
        Some(QueryToolScope {
            tab_id,
            session_epoch: self.query.query_tool.session_epoch,
            live_generation: default.live_generation,
            connection_id: target.connection_id.clone(),
            database: target.database.clone(),
            engine: default.engine,
            connection_read_only: default.connection_read_only,
        })
    }

    fn query_tool_context<'a>(&'a self, scope: &'a QueryToolScope) -> QueryToolContext<'a> {
        QueryToolContext {
            scope,
            editor_revision: self.query.active_editor.sql.query_document_stamp().1,
            sql: self.query.active_editor.sql.doc(),
            language: self.builtin_language(),
        }
    }

    fn current_mount(&self) -> Option<&Mount> {
        let mount = self.query.query_tool.mount.as_ref()?;
        (self.query_tool_scope().as_ref() == Some(&mount.scope)
            && Rc::ptr_eq(self.query.active_editor.sql.query_document_stamp().0, &mount.editor_identity))
        .then_some(mount)
    }

    pub(crate) fn query_tool_mounted(&self) -> bool {
        self.current_mount().is_some()
    }

    pub(crate) fn query_tool_entry(&self) -> Option<(QueryToolScope, String)> {
        let provider = self.query.query_tool.provider.as_ref()?;
        let scope = self.query_tool_scope()?;
        let label = provider.entry_label(&scope, self.builtin_language())?;
        Some((scope, label))
    }

    pub(crate) fn toggle_query_tool(&mut self, expected: &QueryToolScope) -> bool {
        let Some((scope, _)) = self.query_tool_entry() else {
            return false;
        };
        if &scope != expected {
            return false;
        }
        self.cancel_paste_in();
        if self.query_tool_mounted() {
            return self.hide_query_tool(true);
        }
        self.sync_query_tool_target();
        let Some(token) = self.query.query_tool.next_token.checked_add(1) else {
            return false;
        };
        let Some(mut provider) = self.query.query_tool.provider.take() else {
            return false;
        };
        let mount = Mount {
            scope,
            token,
            editor_identity: Rc::clone(self.query.active_editor.sql.query_document_stamp().0),
        };
        self.query.query_tool.next_token = token;
        let first_read = provider.open(&self.query_tool_context(&mount.scope));
        self.query.query_tool.provider = Some(provider);
        self.query.query_tool.mount = Some(mount.clone());
        if let Some(read) = first_read {
            self.request_query_tool_metadata(&mount, read);
        }
        false
    }

    pub(crate) fn query_tool_view(&self, theme: Theme, dark: bool) -> Option<El> {
        let mount = self.current_mount()?;
        let provider = self.query.query_tool.provider.as_ref()?;
        let token = mount.token;
        let bind = |element: El, action: QueryToolAction| {
            element.on_press(move |state: &mut AppState, tx: &mut rune::Tx| {
                if state.dispatch_query_tool(token, action.clone()) {
                    state.focus_query_tool_editor(tx);
                }
            })
        };
        let bind_field = |element: El, field: QueryToolFieldId| {
            element.on_edit(move |state: &mut AppState| state.query_tool_field_mut(token, field))
        };
        let bind_graph =
            |view: &GraphView, palette: GraphPalette, decorations: &GraphDecorations| {
                render_decorated_graph(
                    view,
                    palette,
                    GraphPort {
                        event: Rc::new(move |state: &mut AppState, event, tx| {
                            if state.dispatch_query_tool(token, Rc::new(event)) {
                                state.focus_query_tool_editor(tx);
                            }
                        }),
                        decorate_node: None,
                    },
                    decorations,
                )
            };
        Some(provider.render_with_graph(
            &self.query_tool_context(&mount.scope),
            theme,
            dark,
            &bind,
            &bind_field,
            &bind_graph,
        ))
    }

    fn query_tool_field_mut(&mut self, token: u64, field: QueryToolFieldId) -> &mut TextEdit {
        let current = self
            .current_mount()
            .is_some_and(|mount| mount.token == token);
        let holder = &mut self.query.query_tool;
        if current {
            if let Some(edit) = holder.provider.as_mut().and_then(|p| p.field_mut(field)) {
                return edit;
            }
        }
        holder.discarded_field = TextEdit::default();
        &mut holder.discarded_field
    }

    fn dispatch_query_tool(&mut self, token: u64, action: QueryToolAction) -> bool {
        let Some(mount) = self
            .current_mount()
            .filter(|mount| mount.token == token)
            .cloned()
        else {
            return false;
        };
        let Some(mut provider) = self.query.query_tool.provider.take() else {
            return false;
        };
        let effect = provider.action(&self.query_tool_context(&mount.scope), action);
        self.query.query_tool.provider = Some(provider);
        match effect {
            QueryToolEffect::None => false,
            QueryToolEffect::Read(read) => {
                self.request_query_tool_metadata(&mount, read);
                false
            }
            QueryToolEffect::Close => self.hide_query_tool(true),
            QueryToolEffect::Edit {
                expected_revision,
                edit,
            } => {
                let result = self.apply_query_tool_edit(&mount, expected_revision, edit);
                let should_close = self
                    .query.query_tool
                    .provider
                    .as_mut()
                    .is_some_and(|provider| provider.edit_finished(result));
                should_close
                    && matches!(result, QueryToolEditResult::Applied { .. })
                    && self.hide_query_tool(true)
            }
        }
    }

    fn request_query_tool_metadata(&mut self, mount: &Mount, read: QueryToolRead) {
        if self.current_mount() != Some(mount) {
            return;
        }
        let request = ReadRequest {
            live_generation: mount.scope.live_generation,
            mount_epoch: mount.token,
            nonce: read.nonce,
            target: NativeQueryDatabase {
                connection_id: mount.scope.connection_id.clone(),
                database: mount.scope.database.clone(),
            },
            kind: read.kind,
        };
        if let ReadKind::Columns(relation) = &request.kind {
            if relation.database != request.target.database {
                self.deliver_query_tool_metadata(request, Err(ReadError::UnknownRelation));
                return;
            }
        }
        if let Some(pending) = self.query.query_tool.pending_reads.get(&request.kind) {
            if pending.request.nonce != request.nonce {
                self.deliver_query_tool_metadata(request, Err(ReadError::Busy));
            }
            return;
        }
        if self.query.query_tool.pending_reads.len() >= 16 {
            self.deliver_query_tool_metadata(request, Err(ReadError::Busy));
            return;
        }
        if let Some(receiver) = self.desktop.begin_native_query_tool_read(request.clone()) {
            self.query.query_tool
                .pending_reads
                .insert(request.kind.clone(), PendingRead { request, receiver });
        } else {
            self.deliver_query_tool_metadata(request, Err(ReadError::Unavailable));
        }
    }

    fn deliver_query_tool_metadata(
        &mut self,
        request: ReadRequest,
        result: Result<ReadData, ReadError>,
    ) -> bool {
        let Some(mount) = self
            .current_mount()
            .filter(|mount| {
                mount.token == request.mount_epoch
                    && mount.scope.live_generation == request.live_generation
                    && mount.scope.connection_id == request.target.connection_id
                    && mount.scope.database == request.target.database
            })
            .cloned()
        else {
            return false;
        };
        let Some(mut provider) = self.query.query_tool.provider.take() else {
            return false;
        };
        provider.metadata_finished(
            &self.query_tool_context(&mount.scope),
            request.nonce,
            request.kind,
            result,
        );
        self.query.query_tool.provider = Some(provider);
        true
    }

    pub(crate) fn poll_query_tool_metadata(&mut self, tx: &mut rune::Tx) -> bool {
        if self.query.query_tool.pending_reads.is_empty() {
            return false;
        }
        if self.sync_query_tool_target() {
            return true;
        }
        let mut ready = Vec::new();
        self.query.query_tool.pending_reads.retain(|_, pending| {
            let result = match pending.receiver.try_recv() {
                Ok(reply) if reply.request == pending.request => {
                    if valid_read_payload(&pending.request, &reply.result) {
                        reply.result
                    } else {
                        Err(ReadError::Unavailable)
                    }
                }
                Ok(_) | Err(TryRecvError::Disconnected) => Err(ReadError::Unavailable),
                Err(TryRecvError::Empty) => return true,
            };
            ready.push((pending.request.clone(), result));
            false
        });
        let changed = !ready.is_empty();
        let mut delivered = false;
        for (request, result) in ready {
            delivered |= self.deliver_query_tool_metadata(request, result);
        }
        if delivered {
            if let Some(mount) = self.current_mount().cloned() {
                if let Some(mut provider) = self.query.query_tool.provider.take() {
                    let next = provider.next_metadata_read(&self.query_tool_context(&mount.scope));
                    self.query.query_tool.provider = Some(provider);
                    if let Some(read) = next {
                        self.request_query_tool_metadata(&mount, read);
                    }
                }
            }
        }
        if !self.query.query_tool.pending_reads.is_empty() {
            tx.wake_after(std::time::Duration::from_millis(25));
        }
        changed
    }

    fn apply_query_tool_edit(
        &mut self,
        mount: &Mount,
        expected_revision: u64,
        edit: QueryToolEdit,
    ) -> QueryToolEditResult {
        if self.current_mount() != Some(mount)
            || self.query.active_editor.sql.query_document_stamp().1 != expected_revision
            || self.query.active_editor.sql.composition().is_some()
        {
            return QueryToolEditResult::Rejected;
        }
        let old = self.query.active_editor.sql.doc();
        let new = match edit {
            QueryToolEdit::FillEmpty(sql) if old.trim().is_empty() => sql,
            QueryToolEdit::FillEmpty(_) => return QueryToolEditResult::Rejected,
            QueryToolEdit::ReplaceConfirmed(sql) => sql,
            QueryToolEdit::AppendConfirmed(sql) if !sql.trim().is_empty() => {
                format!(
                    "{}{}{}",
                    old,
                    if old.is_empty() || old.ends_with('\n') {
                        ""
                    } else {
                        "\n"
                    },
                    sql
                )
            }
            QueryToolEdit::AppendConfirmed(_) => return QueryToolEditResult::Rejected,
        };
        if new.trim().is_empty() {
            return QueryToolEditResult::Rejected;
        }
        if new != old {
            self.query.active_editor.sql.push_history();
            self.query.active_editor.sql.replace_range(0, self.query.active_editor.sql.doc().len(), &new);
            self.query.active_editor.sql.set_main_caret(new.len());
            self.query.active_editor.sql.completion_close();
        }
        QueryToolEditResult::Applied {
            revision: self.query.active_editor.sql.query_document_stamp().1,
        }
    }

    pub(crate) fn hide_query_tool(&mut self, restore_editor_focus: bool) -> bool {
        self.query.query_tool.pending_reads.clear();
        self.query.query_tool.discarded_field = TextEdit::default();
        let Some(mount) = self.query.query_tool.mount.take() else {
            return false;
        };
        if let Some(provider) = self.query.query_tool.provider.as_mut() {
            provider.hide(&mount.scope);
        }
        if restore_editor_focus {
            self.query.active_editor.results.focused = false;
            self.query.active_editor.sql.focus();
        }
        true
    }

    pub(crate) fn focus_query_tool_editor(&self, tx: &mut rune::Tx) {
        if self
            .query_editor_viewport()
            .is_some_and(|editor| editor.owns_current_query(self))
        {
            tx.focus("sql-editor-scroll", tx.by_keys() || tx.focus_visible());
        }
    }

    pub(crate) fn sync_query_tool_target(&mut self) -> bool {
        self.query.query_tool.mount.is_some()
            && self.current_mount().is_none()
            && self.hide_query_tool(false)
    }

    pub(crate) fn query_tool_destroyed_tab(&mut self, tab_id: u32) {
        self.sync_query_tool_target();
        if let Some(provider) = self.query.query_tool.provider.as_mut() {
            provider.destroy_tab(tab_id, self.query.query_tool.session_epoch);
        }
    }

    pub(crate) fn query_tool_reset_session(&mut self) {
        self.hide_query_tool(false);
        if let Some(provider) = self.query.query_tool.provider.as_mut() {
            provider.reset_session(self.query.query_tool.session_epoch);
            self.query.query_tool.session_epoch = self.query.query_tool.session_epoch.saturating_add(1);
        }
    }
}

fn valid_read_payload(request: &ReadRequest, result: &Result<ReadData, ReadError>) -> bool {
    match (&request.kind, result) {
        (_, Err(_)) => true,
        (ReadKind::Catalog, Ok(ReadData::Catalog(rows))) => {
            rows.iter().all(|r| r.database == request.target.database)
        }
        (ReadKind::Columns(expected), Ok(ReadData::Columns { relation, .. })) => {
            relation == expected
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "query_tool_tests.rs"]
mod tests;
