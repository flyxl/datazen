//! Route workbench responses by connection, view, database and request identity.
use super::*;

impl DatabasePane {
    fn receive_page(
        &mut self,
        page: datazen_ui_api::native_kv::KvPage,
        request_db: Option<u32>,
        replace_bootstrap: bool,
    ) {
        let exact_scope = request_db == Some(page.db_index);
        self.scoped_scan_accepted |= exact_scope;
        self.create_typed_keys = exact_scope && page.writable && page.create_typed_keys;
        if replace_bootstrap {
            // Replace only the list snapshot, not selections/editors. A jump
            // from Overview may already have selected a key while SCAN ran.
            self.keys.clear();
            self.seen.clear();
        }
        self.started = true;
        self.db_index = Some(page.db_index);
        self.cursor = page.cursor;
        for key in page.keys {
            if self.keys.len() == MAX_KEYS {
                break;
            }
            if self.seen.insert(key.key.clone()) {
                self.keys.push(key);
            }
        }
    }

    fn receive_detail(&mut self, result: Result<KvReply, String>) {
        self.detail_request = None;
        match result {
            Ok(KvReply::Detail(detail)) => self.detail = Some(detail),
            Err(error) => self.detail_error = Some(error),
            _ => self.detail_error = Some("Unexpected key detail response.".into()),
        }
    }
}

impl KvWorkbench {
    pub(super) fn receive(
        &mut self,
        request: KvRead,
        result: Result<KvReply, String>,
    ) -> Option<KvRead> {
        if request.connection_id != self.connection_id
            || request.session_generation != self.session_generation
        {
            return None;
        }
        match &request.kind {
            KvReadKind::ZipPatternPage { .. } => zip_pattern::receive(self, request, result),
            KvReadKind::OverviewRecent(_) => {
                if request.db_index.is_none() {
                    self.overview_recent.receive(&request, result);
                }
            }
            KvReadKind::HashScan { .. } | KvReadKind::MemberScan { .. } => {
                collection_scan::receive(self, request, result)
            }
            KvReadKind::ListPage { .. } => self.receive_list_page(request, result),
            KvReadKind::PubSubGroups {
                action: KvPubSubAction::Close,
                ..
            } => {
                if let Err(error) = result {
                    self.edit_notice = Some(error);
                }
            }
            KvReadKind::PubSubGroups { pane, .. } => {
                let owner = self.pubsub_pane();
                self.pubsub.receive(&request, *pane, owner, result);
            }
            KvReadKind::StreamGroups { .. } => stream_groups::receive(self, request, result),
            KvReadKind::SlowLog => {
                if self.slowlog_visible
                    && !self.overview_visible
                    && request.db_index == self.pane.db_index
                    && self.pane.slowlog_pending.as_ref() == Some(&request)
                {
                    self.pane.slowlog_pending = None;
                    match result {
                        Ok(KvReply::SlowLog(entries)) => self.pane.slowlog.succeed(entries),
                        Err(error) => self.pane.slowlog.fail(&error),
                        _ => self.pane.slowlog.fail("Unexpected slow log response"),
                    }
                }
            }
            _ => return self.receive_read(request, result),
        }
        None
    }

    fn receive_read(&mut self, request: KvRead, result: Result<KvReply, String>) -> Option<KvRead> {
        // The selected database may have changed while this exact Overview
        // request was in flight. Retire its transport slot before applying the
        // normal database guard, but paint only the view instance that sent it.
        if let Some((epoch, expected)) = &self.overview_pending {
            if *expected == request {
                let current = *epoch == self.overview_epoch && self.overview_visible;
                self.overview_pending = None;
                if current {
                    self.overview_result = Some(match result {
                        Ok(KvReply::Overview(report)) => Ok(report),
                        // Legacy adapters/test doubles may still supply the same
                        // display summary, with genuinely unavailable memory bytes.
                        Ok(KvReply::Tool(summary)) => Ok(KvOverview {
                            summary,
                            ..Default::default()
                        }),
                        Err(error) => Err(error),
                        _ => Err("Unexpected Redis overview response.".into()),
                    });
                }
                return self.next_overview();
            }
        }
        // A closed tab has no pane. A reopened tab has a new request id.
        let parked = request
            .db_index
            .filter(|_| request.db_index != self.pane.db_index);
        let pane = match parked {
            Some(db) => self.parked.get_mut(&db)?,
            None => &mut self.pane,
        };
        match request.kind {
            KvReadKind::Scan { .. } if pane.scan_request == Some(request.request_id) => {
                pane.scan_request = None;
                let replace_bootstrap = pane.first_attach_scan.take() == Some(request.request_id);
                match result {
                    Ok(KvReply::Page(page))
                        if request.db_index.is_none()
                            || request.db_index == Some(page.db_index) =>
                    {
                        if parked.is_none() {
                            self.writable = page.writable;
                            self.databases.clone_from(&page.databases);
                            self.cluster = page.cluster;
                        }
                        pane.receive_page(page, request.db_index, replace_bootstrap);
                    }
                    Err(message) => pane.scan_error = Some(message),
                    _ => pane.scan_error = Some("Unexpected key list response.".into()),
                }
                if parked.is_some() {
                    return None;
                }
                typed_create::overview::finish_overview_attach(self, request.request_id);
                // Do not start INFO until the initial SCAN has completed, even
                // if SCAN is not allowed. The capabilities are independent.
                return self.next_overview();
            }
            KvReadKind::Folder { prefix, .. } => {
                if let Some(folder) = pane.server_folders.as_mut() {
                    folder.receive(request.request_id, &prefix, result);
                }
            }
            KvReadKind::Detail { ref key } | KvReadKind::OverviewDetail { ref key }
                if pane.detail_request == Some(request.request_id)
                    && pane.selected.as_ref() == Some(key) =>
            {
                if parked.is_some() {
                    pane.receive_detail(result);
                    return None;
                }
                let detail = match &result {
                    Ok(KvReply::Detail(detail)) if !self.overview_visible => Some(detail),
                    _ => None,
                };
                let confirmed =
                    self.overview_recent
                        .finish(&request, detail, overview_recent::now_ms());
                pane.receive_detail(result);
                if confirmed {
                    return Some(self.recent_request(
                        datazen_ui_api::native_kv::KvOverviewRecentOp::ConfirmVisit {
                            detail_request_id: request.request_id,
                        },
                    ));
                }
            }
            _ if parked.is_some() => return None,
            KvReadKind::Edit { key, .. }
                if self.edit_request == Some(request.request_id)
                    && self.selected.as_ref() == Some(&key) =>
            {
                self.edit_request = None;
                match result {
                    Ok(KvReply::Edited) => {
                        self.draft = None;
                        let refresh = self.select(key);
                        self.edit_notice = Some("Saved to Redis.".into());
                        return Some(refresh);
                    }
                    Err(error) => self.edit_notice = Some(error),
                    _ => self.edit_notice = Some("Redis did not confirm the save.".into()),
                }
            }
            KvReadKind::Tool(op) if self.tools.request == Some(request.request_id) => {
                self.tools.request = None;
                let created = match &op {
                    KvTool::CreateString { .. } => {
                        self.finish_dialog_string(request.request_id, &result)
                    }
                    KvTool::CreateTypedKey { .. } => Some(self.typed_create.finish(&result)),
                    _ => None,
                };
                if let Some(created) = created {
                    return if created { self.restart_scan() } else { None };
                }
                let refresh = result.is_ok()
                    && matches!(
                        op,
                        KvTool::CreateString { .. }
                            | KvTool::RenameKey { .. }
                            | KvTool::DeleteKey { .. }
                            | KvTool::DeleteMarked { .. }
                            | KvTool::Import { .. }
                    );
                if let Some(count) = match &op {
                    KvTool::Console(_) => Some(1),
                    KvTool::ConsoleBatch(commands) => Some(commands.len()),
                    _ => None,
                } {
                    transcript::record(self, request.request_id, count, result);
                    return None;
                }
                self.tools.output = match result {
                    Ok(KvReply::Tool(output)) => output,
                    Ok(KvReply::Overview(report)) if matches!(op, KvTool::Overview) => {
                        report.summary
                    }
                    Err(error) => error,
                    _ => "Unexpected Redis tool response.".into(),
                };
                if refresh {
                    return self.restart_scan();
                }
            }
            _ => {} // Replies to an older key, scan, or connection never update the workbench.
        }
        None
    }
}
