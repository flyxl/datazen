//! Built-in strings, generated from the React locale packs at build time.
//!
//! The packs stay the source of truth (see `build.rs`), with a few native-only
//! status strings that the React UI does not use. Native Rune initially
//! uses Simplified Chinese, matching prior releases; an unknown key falls back
//! to the key itself rather than rendering nothing.
//!
//! Placeholders such as `{count}` stay in the returned text: the caller formats
//! them, exactly as the React `t('…', { count })` call does.

mod hub;

use std::cell::Cell;

use datazen_ui_api::BuiltinLanguage;

include!(concat!(env!("OUT_DIR"), "/i18n_builtin.rs"));

thread_local! {
    static RENDER_LANGUAGE: Cell<BuiltinLanguage> =
        const { Cell::new(BuiltinLanguage::SimplifiedChinese) };
}

/// Bind translations to one app's view build rather than mutating global
/// state that would survive into another window, app instance, or test.
pub(crate) fn with_language<R>(locale: BuiltinLanguage, render: impl FnOnce() -> R) -> R {
    struct Restore(BuiltinLanguage);
    impl Drop for Restore {
        fn drop(&mut self) {
            RENDER_LANGUAGE.set(self.0);
        }
    }

    let _restore = Restore(RENDER_LANGUAGE.replace(locale));
    render()
}

/// The rendered locale's text, the original Chinese text if missing in
/// English, or the key when neither table contains it.
///
/// A few React packs intentionally map a key to the empty string (a status line
/// with nothing to say yet); those come back empty, matching `t()` there.
pub fn t(key: &str) -> &str {
    let locale = RENDER_LANGUAGE.get();
    lookup(locale, key)
        .or_else(|| lookup(BuiltinLanguage::SimplifiedChinese, key))
        .unwrap_or(key)
}

/// Opt-in translation against a view-owned, host-validated snapshot. No
/// thread-local references or leaked strings. Only generated application
/// messages may be overlaid; native-only warnings retain their builtin text.
pub fn translate_for_view<'a>(
    snapshot: Option<&'a datazen_ui_api::LanguagePackMessages>,
    fallback: BuiltinLanguage,
    key: &'a str,
) -> &'a str {
    let tables: [&[(&str, &str)]; 2] = [&EN, &ZH_CN];
    let generated = tables.iter().any(|table| {
        table
            .binary_search_by(|(candidate, _)| (*candidate).cmp(key))
            .is_ok()
    });
    if generated {
        if let Some(pack) = snapshot.filter(|pack| {
            !pack.code.is_empty()
                && !datazen_ui_api::BUILTIN_LOCALES
                    .iter()
                    .any(|reserved| reserved.eq_ignore_ascii_case(&pack.code))
        }) {
            if let Some(value) = pack.messages.get(key) {
                return value;
            }
        }
    }
    lookup(fallback, key)
        .or_else(|| lookup(BuiltinLanguage::SimplifiedChinese, key))
        .unwrap_or(key)
}

/// Whether `key` has a translation; useful for a parity test over used keys.
pub fn has(key: &str) -> bool {
    lookup(BuiltinLanguage::SimplifiedChinese, key).is_some()
}

/// How many entries the generated table holds.
pub fn len() -> usize {
    ZH_CN.len()
}

fn lookup(locale: BuiltinLanguage, key: &str) -> Option<&'static str> {
    if let Some((zh, en)) = hub::labels(key) {
        return Some(if locale == BuiltinLanguage::SimplifiedChinese {
            zh
        } else {
            en
        });
    }
    if let Some((zh, en)) = match key {
        "query.close.title" => Some(("要保存 SQL 更改吗？", "Save SQL changes?")),
        "query.close.message" => Some((
            "第 {index} 个标签页“{name}”有未保存的 SQL。放弃后，这些更改将丢失。",
            "Tab {index} “{name}” contains unsaved SQL. Discarding it will lose your changes.",
        )),
        "query.close.saveFile" => Some(("保存为新的 SQL 文件", "Save as a new SQL file")),
        "query.close.failed" => Some((
            "未能保存 SQL。请换一个文件名或选择其他位置重试。",
            "Could not save SQL. Try a new filename or another location.",
        )),
        "runeWeb.toolTab.unavailable" => Some((
            "此工具已在独立的 Rune Web 标签页打开。当前 Web 宿主仅支持连接列表和只读查询；数据库迁移操作尚未接入。父标签页的会话不会传递到此标签页。",
            "This tool opened in an isolated Rune Web tab. The current Web host supports connection lists and read-only queries only; database migration operations are not connected. The parent tab's session is not shared with this tab.",
        )),
        "workflows.nativeEdit.unsupported" => Some((
            "此工作流包含不支持的字段，无法安全编辑。",
            "This saved workflow cannot be edited without losing unsupported fields.",
        )),
        "workflows.nativeEdit.missing" => Some((
            "所选的已保存工作流已不存在。",
            "The selected saved workflow is no longer available.",
        )),
        "workflows.nativeCreate.duplicateId" => Some((
            "该工作流 ID 已存在。请选择另一个 ID。",
            "This workflow ID already exists. Choose a different ID.",
        )),
        "workflows.nativeEdit.changed" => Some((
            "此工作流已更改。请重新打开后再保存。",
            "The saved workflow changed. Reopen it before saving.",
        )),
        "workflows.nativeEdit.invalid" => Some((
            "请检查工作流 ID 和查询字段，并确保步骤 ID 不重复。",
            "Check the workflow ID, distinct step IDs, and query fields.",
        )),
        "workflows.nativeEdit.dependency" => Some((
            "被引用的步骤必须排在引用它的查询之前。",
            "Keep each referenced step before the query that uses it.",
        )),
        "workflows.nativeEdit.unavailable" => Some((
            "已保存工作流的编辑器不可用。",
            "The saved workflow editor is unavailable.",
        )),
        "onboarding.native.manualServerUnsupported" => Some((
            "首次启动向导只能验证只读 SQLite 文件。服务器连接请在进入主窗口后添加。",
            "The first-run wizard verifies read-only SQLite files only. Add server connections from the main window.",
        )),
        "onboarding.native.importAppUnsupported" => Some((
            "首次启动向导仅支持导入连接导出文件（DataZen / TablePlus / DBX）。读取客户端本地配置请在主窗口的连接对话框中进行。",
            "The first-run wizard imports connection export files only (DataZen / TablePlus / DBX). Reading a client's local config is done from the main window's connection dialog.",
        )),
        "onboarding.native.importPickerUnavailable" => Some((
            "无法打开系统文件选择器。可输入导出文件的绝对路径。",
            "The system file picker is unavailable. Enter the full path to the export file.",
        )),
        "onboarding.native.importAbsolutePath" => Some((
            "连接导出文件的绝对路径",
            "Absolute path to the connection export",
        )),
        "onboarding.native.importAbsolutePathRequired" => Some((
            "请输入有效的绝对文件路径。",
            "Enter a valid absolute file path.",
        )),
        "onboarding.native.importPickTitle" => {
            Some(("选择连接导出文件", "Choose a connection export file"))
        }
        "onboarding.native.importBrowseFolderTitle" => {
            Some(("选择客户端配置目录", "Choose the client's config directory"))
        }
        "onboarding.native.manualPath" => {
            Some(("SQLite 文件的绝对路径", "Absolute SQLite file path"))
        }
        "onboarding.native.manualFailed" => Some((
            "无法以只读方式验证此文件。请检查路径和文件后重试。",
            "Could not verify this file read-only. Check the path and file, then try again.",
        )),
        "onboarding.native.skipHint" => Some((
            "跳过设置以打开工作区，之后仍可添加连接。",
            "Skip setup to open your workspace. You can add connections later.",
        )),
        "onboarding.native.sampleUnavailable" => Some((
            "样例需要尚未创建的配置目录，且其上级目录必须存在。你仍可跳过设置。",
            "Sample setup needs a new profile folder with an existing parent. You can still skip setup.",
        )),
        "onboarding.native.saveFailure" => Some((
            "无法保存设置。请检查配置目录后重试。",
            "Could not save setup. Check the profile and try again.",
        )),
        "onboarding.native.sampleDeferred" => Some((
            "点击“打开 DataZen”前不会保存任何内容。",
            "Nothing is saved until you choose Open DataZen.",
        )),
        "onboarding.native.sampleDescription" => Some((
            "打开 DataZen 后将创建样例并填入查询。查询不会自动执行。",
            "Open DataZen to create the sample and prefill a query. The query will not run automatically.",
        )),
        "onboarding.native.samplePending" => Some((
            "Sample Playground（将创建）",
            "Sample Playground (will be created)",
        )),
        "onboarding.native.sampleStorage" => Some(("本地 SQLite 数据库", "Local SQLite database")),
        "onboarding.native.skipDescription" => Some((
            "打开 DataZen，不创建连接。你可以稍后添加。",
            "Open DataZen without creating a connection. You can add one later.",
        )),
        "onboarding.native.skipStorage" => Some(("仅本地设置", "Local settings only")),
        "transfer.previewScopeChanged" => Some((
            "传输范围已变更。请审阅更新后的预览，再确认执行。",
            "The transfer scope changed. Review the updated preview before executing.",
        )),
        "transfer.profile.saved" => Some(("传输配置已保存", "Transfer profile saved")),
        "transfer.profile.loaded" => Some(("传输配置已加载", "Transfer profile loaded")),
        "transfer.destination.filePickerFailed" => Some((
            "无法打开 SQL 文件保存对话框",
            "Could not open the SQL file save dialog.",
        )),
        _ => None,
    } {
        return Some(if locale == BuiltinLanguage::English {
            en
        } else {
            zh
        });
    }

    let native = match key {
        "common.file" => Some(("文件", "File")),
        "common.remove" => Some(("移除", "Remove")),
        "common.clear" => Some(("清除", "Clear")),
        "processList.loadFailed" => Some(("加载进程列表失败", "Failed to load process list")),
        "sync.nativeSqlPreview" => Some(("SQL 预览", "SQL preview")),
        "sync.nativeRereview" => Some((
            "请重新生成预览后再执行。",
            "Refresh the preview before executing again.",
        )),
        "schemaDiff.changedColumn" => Some(("变更列", "Changed column")),
        "schemaDiff.indexMissing" => Some(("目标缺少的索引", "Indexes missing on target (ADD)")),
        "schemaDiff.indexExtra" => Some(("目标多出的索引", "Extra indexes on target (DROP)")),
        "migrationHistory.syncReconcileRunChanged" => Some((
            "这条运行记录已变更。请重新打开历史记录后再试。",
            "This run has changed. Reopen the history and try again.",
        )),
        "migrationHistory.syncReconcileUnavailable" => Some((
            "无法准备新的数据比较。请重试。",
            "Could not prepare a new Data Sync comparison. Try again.",
        )),
        "import.nativeTableFileError" => {
            Some(("无法打开所选文件。", "Could not open the selected file."))
        }
        "import.nativeTablePreviewError" => {
            Some(("无法启动导入预览。", "Could not start the import preview."))
        }
        "import.nativeTableRunError" => Some(("无法启动导入。", "Could not start the import.")),
        "workflow.csvTooLarge" => Some((
            "已加载的工作流结果过大，无法保存为 CSV。",
            "The loaded workflow rows are too large to save as CSV.",
        )),
        "workflow.deleteTargetUnavailable" => Some((
            "所选工作流已不可用。",
            "The selected workflow is no longer available.",
        )),
        "workflow.csvUnavailable" => Some((
            "已加载的工作流结果已不可用。",
            "The loaded workflow rows are no longer available.",
        )),
        "workflow.csvPickerUnavailable" => {
            Some(("无法打开文件选择器。", "The file picker was unavailable."))
        }
        "ai.nativeChatUnavailable" => Some((
            "此版本尚未接入 AI 对话。",
            "AI chat is unavailable in this build.",
        )),
        "ai.nativeChatFailed" => Some((
            "AI 请求失败，请检查模型配置后重试。",
            "The AI request failed. Check the model profile and try again.",
        )),
        "ai.input.label" => Some(("AI 输入", "AI input")),
        "chat.mode.agentHint" => Some((
            "在模型配置允许时准备写入提案。",
            "Prepare write proposals when enabled.",
        )),
        "settings.ai.skills.inspectFolder" => Some((
            "选择目录并查看技能名称…",
            "Choose folder to view skill names…",
        )),
        "settings.ai.skills.inspectFailed" => Some((
            "无法读取所选技能目录。",
            "The selected skills folder could not be read.",
        )),
        "settings.ai.skills.inspectPending" => Some(("正在读取技能名称…", "Reading skill names…")),
        "settings.ai.contextBrowse" => Some(("选择目录…", "Browse for folder…")),
        "settings.ai.contextSaveDurable" => Some(("记住此文件夹", "Remember this folder")),
        "settings.ai.contextForgetDurable" => Some(("忘记已保存的文件夹", "Forget saved folder")),
        "settings.ai.contextDurableRefused" => Some((
            "无法保存或清除该文件夹。请选择受支持的本机私有文件夹，或继续使用默认文件夹。",
            "Could not save or forget the folder. Select a supported private local folder or keep using the default.",
        )),
        "settings.ai.contextDurableNote" => Some((
            "仅用于打开文件夹；当前不会将文件读入 AI。",
            "Opens the folder only. AI does not read files from it yet.",
        )),
        "settings.ai.contextUseUntilClose" => {
            Some(("使用至离开 AI 设置", "Use until leaving AI Settings"))
        }
        "settings.ai.contextPending" => Some(("等待桌面响应…", "Waiting for the desktop…")),
        "settings.ai.contextCancelled" => Some(("已取消。", "Request cancelled.")),
        "settings.ai.contextAccepted" => {
            Some(("桌面已接受请求。", "The desktop accepted the request."))
        }
        "settings.ai.contextRefused" => {
            Some(("无法打开上下文目录。", "The context folder request failed."))
        }
        "settings.ai.nativeCatalogTest" => Some(("测试连接", "Test connection")),
        "settings.ai.nativeCatalogTesting" => Some(("正在测试连接…", "Testing connection…")),
        "settings.ai.nativeCatalogReachable" => Some(("模型目录可访问", "Model catalog reachable")),
        "settings.ai.nativeModelReadFailed" => {
            Some(("无法读取模型配置。", "Could not read the model profiles."))
        }
        "settings.ai.nativeModelSaveFailed" => {
            Some(("无法保存模型配置。", "Could not save the model profiles."))
        }
        "onboarding.native.officialCatalogFailed" => Some((
            "无法读取 OpenAI 官方模型目录。",
            "Could not read the official OpenAI model catalog.",
        )),
        "settings.ai.localCatalogFailed" => Some((
            "无法读取本地模型目录。",
            "Could not read the local model catalog.",
        )),
        "settings.ai.nativeModelInvalid" => {
            Some(("请输入有效的模型信息。", "Enter a valid model."))
        }
        "settings.ai.nativeModelMissing" => Some((
            "模型配置已更改，请重新打开设置。",
            "The model profile changed. Reopen Settings.",
        )),
        "navigator.connection.rename" => Some(("重命名连接", "Rename Connection")),
        "navigator.folder.changed" => Some((
            "分组已变更或无法保存。请取消并重新打开；本次修改未保存。",
            "Folders changed or could not be saved. Cancel and reopen this dialog. Your edit was not saved.",
        )),
        "dashboard.nativeAttachNoCapture" => Some((
            "无法验证此运行的已保存历史记录，未添加组件。",
            "The saved history for this run could not be verified. No widget was added.",
        )),
        "dashboard.moveWidget" => Some(("拖动以移动报表", "Drag to move report")),
        "dashboard.moveUp" => Some(("上移报表", "Move report up")),
        "dashboard.moveDown" => Some(("下移报表", "Move report down")),
        "dashboard.resizeWidget" => Some(("调整报表大小", "Resize report")),
        "dashboard.layoutSaveFailed" => {
            Some(("无法保存看板布局。", "Could not save dashboard layout."))
        }
        "dashboard.nativeWorkflowCaptureRemoved" => Some((
            "关联运行已不在工作流历史记录中。",
            "The linked run is no longer in workflow history.",
        )),
        "dashboard.nativeWorkflowCaptureError" => Some((
            "无法确认关联运行的原始结果。",
            "Could not verify the original result for this widget.",
        )),
        "dashboard.nativeAttachStaleQuery" => Some((
            "无法验证当前查询结果，请关闭后重新打开。",
            "The selected query result is unavailable. Close this dialog and try again.",
        )),
        "dashboard.nativeChartConfigSaved" => {
            Some(("图表配置已保存。", "Chart configuration saved."))
        }
        "dashboard.nativeChartConfigInvalid" => Some((
            "图表配置无效。请选择当前结果中的字段。",
            "Invalid chart configuration. Use fields from the current result.",
        )),
        "dashboard.nativeChartConfigStale" => Some((
            "此图表已变化。请关闭后重新打开，再修改配置。",
            "This chart changed. Close it and reopen before editing the configuration.",
        )),
        "dashboard.nativeScheduleDisabled" => Some((
            "请先启用此报表并保存定时刷新策略。",
            "Enable this report and save an interval refresh policy first.",
        )),
        "dashboard.nativeScheduleUnsupportedRecipe" => Some((
            "定时刷新需要受支持的 PostgreSQL 或 MySQL 连接、明确的数据库和只读查询。",
            "Scheduled refresh needs a supported PostgreSQL or MySQL connection, an explicit database, and a read-only query.",
        )),
        "dashboard.nativeIntervalAuthorizationUnavailable" => Some((
            "此版本暂不支持授权定时刷新。",
            "Schedule authorization is unavailable in this version.",
        )),
        "dashboard.widgetEditSaveFailed" => Some((
            "保存报表失败。草稿已保留，可以重试。",
            "Could not save the report. Your changes are still in the drawer. Try saving again.",
        )),
        "dashboard.widgetEditSqlReadOnly" => Some(("SQL（只读）", "SQL (read-only)")),
        "dashboard.reportDatabase" => Some(("数据库", "Database")),
        "dashboard.selectReportDatabase" => Some(("请选择数据库", "Select a database")),
        "dashboard.previewSqlColumns" => Some(("检查可用列", "Check available columns")),
        "dashboard.previewSqlColumnsUnavailable" => Some((
            "无法验证此 SQL 的列。",
            "Could not verify columns for this SQL.",
        )),
        "dashboard.nativeChartConfigUnverified" => Some((
            "无法确认图表配置是否已保存。请重新打开图表检查后再试。",
            "Could not verify whether the chart configuration was saved. Reopen the chart and check before trying again.",
        )),
        "dashboard.nativeAttachQuerySaveError" => {
            Some(("未能保存查询图表。", "Could not save the query chart."))
        }
        "dashboard.nativeQueryRefreshDenied" => Some((
            "原查询的连接或权限已变化，无法刷新图表。",
            "The query connection or permission has changed. The chart could not be refreshed.",
        )),
        "dashboard.nativeQueryRefreshFailed" => Some((
            "无法刷新查询图表。请重试。",
            "Could not refresh the query chart. Try again.",
        )),
        "dashboard.historyUsesCurrentChartSettings" => Some((
            "使用当前卡片的图表设置。",
            "Uses current card chart settings.",
        )),
        "dashboard.nativeQueryCaptureRemoved" => Some((
            "原始查询结果已不再保留。",
            "The original query result is no longer retained.",
        )),
        "dashboard.nativeAttachStaleRun" => Some((
            "工作流运行已变化，请关闭后重新打开。",
            "The workflow run changed. Close this dialog and try again.",
        )),
        "dashboard.nativeAttachBoardChanged" => Some((
            "目标看板已变化，请关闭后重新打开。",
            "The target dashboard changed. Close this dialog and try again.",
        )),
        "dashboard.nativeAttachWorkflowMissing" => Some((
            "找不到可绑定的已保存工作流。",
            "The saved workflow is no longer available to attach.",
        )),
        "dashboard.nativeAttachSaveError" => Some((
            "未能保存工作流组件。",
            "Could not save the workflow widget.",
        )),
        "dashboard.nativeCatalogError" => {
            Some(("无法读取看板清单。", "Could not read the dashboard list."))
        }
        "dashboard.nativeDeleteMissing" => Some((
            "要删除的看板或报表已不存在。",
            "The dashboard or report no longer exists.",
        )),
        "dashboard.nativeDeleteChanged" => Some((
            "看板已变更。请关闭此弹框后重新查看。",
            "The dashboard has changed. Close this dialog and review it again.",
        )),
        "dashboard.nativeDeleteSaveFailed" => Some((
            "无法保存删除操作。请检查存储权限后重试。",
            "Could not save the deletion. Check storage permissions and try again.",
        )),
        "dashboard.nativeNewPanelUnverified" => Some((
            "无法确认看板是否已创建。当前看板仍处于选中状态，请先检查列表再重试。",
            "Could not verify dashboard creation. The current dashboard is still selected. Check the list before trying again.",
        )),
        "dashboard.nativeNewPanelNotOpened" => Some((
            "看板已创建，但未能打开。列表可用后可从中选择该看板。",
            "The dashboard was created but could not be opened. Select it from the board list when it is available.",
        )),
        "dashboard.tileChart" => Some(("图", "Chart")),
        "dashboard.tileTable" => Some(("表", "Table")),
        "dashboard.viewChart" => Some(("图表", "Chart")),
        "dashboard.viewTable" => Some(("表格", "Table")),
        "dashboard.addPendingQuery" => Some(("新建 SQL 报表", "New SQL report")),
        "dashboard.editPendingQuery" => Some(("编辑待运行的 SQL 报表", "Edit pending SQL report")),
        "dashboard.pendingQueryScope" => Some((
            "当前只读 SQLite · main · 手动。选择整数主键，可附加最多七个普通 INTEGER 列，按主键升序且须有 LIMIT。保存不会执行 SQL。",
            "Current read-only SQLite · main · Manual. Select an integer primary key and up to seven ordinary INTEGER columns. Sort by primary key ascending, with LIMIT. Save does not execute.",
        )),
        "dashboard.pendingQuerySql" => Some(("SQL（单条只读查询）", "SQL (one read-only query)")),
        "dashboard.pendingQueryInvalid" => Some((
            "请输入带引号的主键查询。主键放在首列，其后可选普通 INTEGER 列；须包含 ORDER BY、ASC 和 LIMIT。未保存。",
            "Use a quoted primary-key projection with ORDER BY, ASC and LIMIT. Nothing was saved.",
        )),
        "dashboard.pendingQueryStale" => Some((
            "报表或连接已变化，未保存。请重新打开。",
            "The report or connection changed. Nothing was saved. Reopen to try again.",
        )),
        "dashboard.pendingQueryNotRun" => Some(("尚未运行", "Not run")),
        "dashboard.legacyBasicUnbound" => Some((
            "此报表没有保存 SQL 连接。请打开所需连接，然后保存一份新报表。",
            "This report has no saved SQL connection. Open the intended connection and save a new report.",
        )),
        "dashboard.legacyBasicWrongConnection" => Some((
            "请先打开此报表保存的 SQL 连接，再运行报表。",
            "Open the report's saved SQL connection before running it.",
        )),
        "dashboard.legacyBasicWrongDatabase" => Some((
            "请先选择此报表保存的 SQL 数据库，再运行报表。",
            "Select the report's saved SQL database before running it.",
        )),
        "dashboard.legacyBasicConnectionChanged" => Some((
            "报表运行前，SQL 连接已切换。请重新打开此报表的连接后再试。",
            "The SQL connection changed before the widget could run.",
        )),
        "dashboard.legacyBasicAmbiguous" => Some((
            "无法唯一确认此看板报表。",
            "The dashboard report identity is ambiguous.",
        )),
        "dashboard.legacyReportRun" => Some(("运行报表", "Run report")),
        "dashboard.legacyReportIdle" => Some(("尚未运行。", "Not run yet.")),
        "dashboard.legacyReportBusy" => Some(("正在读取报表…", "Reading the report…")),
        "dashboard.legacyReportUnavailable" => Some((
            "当前无法运行此报表。",
            "This report cannot run with the current connection.",
        )),
        "dashboard.legacyReportSourceChanged" => Some((
            "报表来源已变化。请重新打开看板。",
            "The report source changed. Reopen the dashboard.",
        )),
        "dashboard.legacyReportSourceNeedsInitialization" => Some((
            "当前只读来源尚未就绪，请初始化后重新连接。",
            "This read-only source is not ready. Initialize it and reconnect.",
        )),
        "dashboard.pendingQuerySourceRequired" => Some((
            "请重新连接原来的只读 SQLite 数据库。",
            "Reconnect the original read-only SQLite database.",
        )),
        "dashboard.nativeCapturedReportAdd" => {
            Some(("从已保留查询添加报表", "Add report from a retained query"))
        }
        "dashboard.nativeCapturedReportDescription" => Some((
            "使用现有查询结果，不运行 SQL，不复制运行历史。",
            "Use an existing query result without running SQL or copying run history.",
        )),
        "dashboard.nativeCapturedReportUnavailable" => Some((
            "报表未保存：没有可用的保留查询，或来源已变化。",
            "Report not saved: no retained query is available, or its source changed.",
        )),
        "dashboard.nativeReportAdd" => Some(("添加报表", "Add report")),
        "dashboard.nativeReportManualWorkflow" => Some((
            "已保存的工作流 · 手动运行 · 表格",
            "Saved workflow · Manual run · Table",
        )),
        "dashboard.nativeReportUnavailable" => Some((
            "当前无法保存或没有可用的工作流。请重新打开后重试。",
            "Could not save this report or no workflow is available. Reopen the editor to try again.",
        )),
        "dashboard.editDisplay" => Some(("编辑显示", "Edit display")),
        "dashboard.reloadDisplay" => Some(("重新校验原卡片", "Recheck original card")),
        "dashboard.displaySaveFailed" => Some((
            "未能确认保存。请重新加载卡片后再检查草稿。",
            "Save could not be confirmed. Recheck the original card before retrying.",
        )),
        "dashboard.displayDefault" => Some(("默认视图", "Default view")),
        "dashboard.displayChart" => Some(("图表", "Chart")),
        "dashboard.displayTable" => Some(("表格", "Table")),
        "dashboard.displayReloadDenied" => Some((
            "无法重新校验：卡片已变更或不可读。草稿未提交。",
            "The original card changed or is unavailable. The draft was not submitted again.",
        )),
        "dashboard.displayInvalidAxes" => Some((
            "请选择仍存在的字段，且不要重复添加系列。",
            "Choose available fields and avoid duplicate series.",
        )),
        "dashboard.nativeWidgetEditTitle" => Some(("编辑标题", "Edit title")),
        "dashboard.legacyReportRename" => Some(("重命名报表", "Rename report")),
        "dashboard.legacyReportDisplayTitleOnly" => Some((
            "只修改显示标题，不更改 SQL 或历史。",
            "Changes the display title only, not SQL or history.",
        )),
        "dashboard.nativeWidgetTitleField" => Some(("组件标题", "Widget title")),
        "dashboard.nativeWidgetTitleQuerySource" => {
            Some(("来源：保留的查询结果", "Source: retained query result"))
        }
        "dashboard.nativeWidgetTitleWorkflowSource" => {
            Some(("来源：保留的工作流结果", "Source: retained workflow result"))
        }
        "dashboard.nativeWidgetTitleInvalid" => {
            Some(("请输入有效的组件标题。", "Enter a valid widget title."))
        }
        "dashboard.nativeWidgetTitleStale" => Some((
            "组件已变化。请重新打开后再编辑标题。",
            "The widget changed. Reopen the editor to edit its title.",
        )),
        "dashboard.nativeWidgetTitleUnavailable" => Some((
            "无法编辑此组件的标题。",
            "This widget's title cannot be edited.",
        )),
        "dashboard.nativeWidgetTitleUnverified" => Some((
            "无法确认标题是否已保存，请查看当前标题。",
            "Could not verify the save. Check the widget's current title.",
        )),
        "dashboard.nativeRenameUnverified" => Some((
            "无法确认看板是否已重命名，请查看当前名称后再重试。",
            "Could not verify the dashboard rename. Check the current name before trying again.",
        )),
        "dashboard.nativeRenameNotDisplayed" => Some((
            "新名称已保存，但尚无法重新读取看板。",
            "The new name was saved, but the dashboard could not be reopened.",
        )),
        "dashboard.nativeBoardMissing" => Some((
            "所选看板已不存在。",
            "The selected dashboard no longer exists.",
        )),
        "dashboard.nativeNoWidget" => Some(("此看板没有组件。", "This dashboard has no widgets.")),
        "dashboard.nativeWorkflowMissing" => Some((
            "找不到已关联的工作流。",
            "The linked workflow no longer exists.",
        )),
        "dashboard.workflowProjectionCheck" => Some(("检查运行条件", "Check run availability")),
        "dashboard.workflowProjectionRun" => Some(("运行", "Run")),
        "dashboard.workflowProjectionPending" => Some(("正在处理…", "Working…")),
        "dashboard.workflowProjectionUnavailable" => Some((
            "该组件当前不可运行或结果不可用。",
            "This widget cannot run now or its result is unavailable.",
        )),
        "dashboard.workflowProjectionOutput" => Some(("本次运行结果", "Current run result")),
        "dashboard.workflowProjectionHistoryOutput" => Some(("历史运行结果", "Saved run result")),
        "dashboard.workflowProjectionHistoryEmpty" => {
            Some(("没有已保存的运行。", "No saved runs."))
        }
        "dashboard.projectionRemoveSeries" => Some(("移除系列 {field}", "Remove series {field}")),
        "dashboard.projectionPresentationSaveFailed" => Some((
            "无法保存显示设置。请重新检查该报表。",
            "Could not save display settings. Check this report again.",
        )),
        "dashboard.projectionSeriesUnavailable" => {
            Some(("无法显示此结果。", "This result is unavailable."))
        }
        "dashboard.projectionSeriesChartUnavailable" => Some((
            "无法精确绘制此结果；请切换到表格查看。",
            "This result cannot be plotted exactly. Switch to Table to see the values.",
        )),
        "dashboard.workflowProjectionOutputEmpty" => Some(("没有返回行。", "No rows returned.")),
        "dashboard.nativeWorkflowNotRun" => Some((
            "该组件没有关联的运行结果。打开看板不会运行工作流。",
            "There is no linked run for this widget. Opening the dashboard does not run the workflow.",
        )),
        "dashboard.nativeWorkflowUnsupported" => Some((
            "本机看板不支持此组件。",
            "This widget is not supported on the native dashboard.",
        )),
        "dashboard.nativeWorkflowOutputError" => Some((
            "工作流未生成可显示的表格结果。",
            "The workflow did not produce a usable table.",
        )),
        "dashboard.nativeWorkflowCaptured" => Some((
            "来自添加组件时的已完成工作流运行。",
            "From the completed workflow run that added this widget.",
        )),
        "dashboard.nativeWorkflowNoRows" => {
            Some(("结果没有数据行。", "The result returned no rows."))
        }
        "dashboard.nativeWorkflowTruncated" => {
            Some(("仅显示部分结果。", "Only part of the result is displayed."))
        }
        "objectSearch.native.title" => {
            Some(("搜索当前连接的对象", "Search objects in this connection"))
        }
        "objectSearch.native.description" => Some((
            "仅显示此连接中名称唯一的已加载表和视图。",
            "Shows loaded tables and views with a unique name in this connection.",
        )),
        "objectSearch.native.placeholder" => Some(("搜索表和视图", "Search tables and views")),
        "objectSearch.native.empty" => Some((
            "没有名称唯一的已加载表或视图。",
            "No uniquely named tables or views are loaded.",
        )),
        "query.nativeGotoLine.label" => Some(("跳转到行", "Go to line")),
        "query.nativeGotoLine.prompt" => Some(("跳转到行：", "Go to line:")),
        "query.nativeGotoLine.submit" => Some(("跳转", "go")),
        "query.nativeFind.open" => Some(("在 SQL 中查找", "Find in SQL")),
        "query.nativeFind.find" => Some(("查找", "Find")),
        "query.nativeFind.next" => Some(("下一处", "Find next")),
        "query.nativeFind.previous" => Some(("上一处", "Find previous")),
        "query.nativeFind.replaceAll" => Some(("全部替换", "Replace all")),
        "query.nativeFind.all" => Some(("全选", "All")),
        "query.nativeFind.selectAllMatches" => Some(("选择所有匹配项", "Select all matches")),
        "query.nativeFind.matchCase" => Some(("区分大小写", "Match case")),
        "query.nativeFind.wholeWord" => Some(("全字匹配", "Whole word")),
        "query.nativeFind.regex" => Some(("正则表达式", "Regular expression")),
        "query.nativeFind.invalidRegex" => {
            Some(("正则表达式无效。", "Invalid regular expression."))
        }
        "query.nativeFind.unsupportedRegex" => Some((
            "暂不支持此正则表达式。",
            "This regular expression is not supported.",
        )),
        "query.nativeFind.regexRange" => Some((
            "无法安全表示此匹配范围。",
            "This document or selection cannot be searched safely.",
        )),
        "query.nativeFind.regexLimit" => {
            Some(("搜索超出大小限制。", "Search exceeded its size limit."))
        }
        "query.nativeFind.regexTimeout" => Some(("搜索超时。", "Search timed out.")),
        "query.nativeFind.regexUnavailable" => Some((
            "无法使用本地正则搜索。",
            "Local regular expression search is unavailable.",
        )),
        "query.nativeFind.unsafeUnicode" => Some((
            "此匹配会拆分一个 Unicode 字符。未更改文档。",
            "This match would split a Unicode character. The document was not changed.",
        )),
        "query.nativeFind.addCursor" => Some(("添加光标", "Add cursor")),
        "settings.nativeLanguagePackInstallScope" => Some((
            "安装后可预览翻译，不会切换应用语言。",
            "Installed translations can be previewed. Installing does not change the app language.",
        )),
        "settings.nativeLanguagePackInstallReady" => {
            Some(("安装已审核的语言包", "Install reviewed language pack"))
        }
        "settings.nativeLanguagePackInstallSuccess" => Some((
            "语言包已安装。应用语言未更改。",
            "Language pack installed. The app language did not change.",
        )),
        "settings.nativeLanguagePackInstallFailed" => Some((
            "无法安装已审核的语言包。请重新选择文件。",
            "Could not install the reviewed language pack. Choose the file again.",
        )),
        "settings.nativeLanguagePackAlreadyInstalled" => Some((
            "此语言包已安装，没有覆盖原包。",
            "This language pack is already installed. It was not replaced.",
        )),
        "settings.nativeLanguagePackRemoveStale" => Some((
            "语言包或当前语言已更改。请关闭此窗口并重新确认。",
            "The language pack or current language changed. Close this dialog and review the removal again.",
        )),
        "settings.nativeLanguagePackRemoveSettings" => Some((
            "无法读取或保存语言设置。",
            "The language preference could not be read or saved.",
        )),
        "settings.nativeLanguagePackRemoveFailed" => Some((
            "无法移除语言包。请检查语言包目录是否可用后重试。",
            "Could not remove the language pack. Check that the language pack folder is available and try again.",
        )),
        "settings.nativeLanguageSample" => Some(("预览翻译", "Preview translations")),
        "settings.nativeLanguageSampleOnly" => Some((
            "仅预览，不更改界面语言。",
            "Preview only. The app language is unchanged.",
        )),
        "settings.nativeLanguageSampleError" => Some((
            "无法读取此语言包的翻译。",
            "This language pack’s translations could not be read.",
        )),
        "settings.nativeLanguagePackPreview" => {
            Some(("检查语言包 ZIP", "Inspect language pack ZIP"))
        }
        "settings.nativeLanguagePackPreviewWaiting" => {
            Some(("等待选择文件…", "Waiting for the file chooser…"))
        }
        "settings.nativeLanguagePackPreviewBad" => Some((
            "无法验证所选的语言包 ZIP。",
            "The selected language pack ZIP could not be verified.",
        )),
        "settings.nativeLanguagePackPreviewChecked" => {
            Some(("已验证，未安装。", "Verified, not installed."))
        }
        "settings.nativeInstalledLanguagePacksReadOnly" => Some((
            "此 Rune 版本仅显示已验证的语言包，不支持启用、安装或卸载。",
            "This Rune build lists verified installed language packs only. Activation, installation and removal are unavailable.",
        )),
        "settings.nativeInstalledLanguagePacksInvalid" => Some((
            "有已安装的语言包未通过验证，未显示清单。",
            "An installed language pack could not be verified. The inventory was not displayed.",
        )),
        "settings.nativeInstalledLanguagePacksUnreadable" => Some((
            "无法读取已安装语言包目录。",
            "Could not read the installed language packs directory.",
        )),
        "settings.nativeLogRestartNote" => Some((
            "原生启动诊断输出到控制台和日志文件。级别与路径变更在重启后生效；有效的 RUST_LOG 会覆盖级别设置。",
            "Native startup diagnostics go to the console and log file. Restart to apply level and path changes. A valid RUST_LOG overrides the level setting.",
        )),
        "settings.startupDiagnosticFiles" => Some(("启动诊断文件", "Startup diagnostic files")),
        "settings.startupDiagnosticEffects" => Some((
            "此设置从下次符合条件的 Linux 桌面启动起生效（默认配置、无启动参数）。关闭不会删除现有文件。",
            "Applies from the next eligible Linux desktop launch (default profile, no launch arguments). Turning it off keeps existing files.",
        )),
        "settings.startupDiagnosticBudget" => Some((
            "仅记录预设启动阶段，不含 SQL、凭据、连接数据、路径或控制台输出。最多保留 16 个文件，每个不超过 4 KiB；达到上限后停止写入，不覆盖旧文件。",
            "Records only fixed startup stages, not SQL, credentials, connection data, paths, or console output. Up to 16 files, at most 4 KiB each. At the limit, recording stops without replacing old files.",
        )),
        "settings.startupDiagnosticDefaultOff" => Some((
            "默认关闭。尚未保存偏好。",
            "Off by default. No preference has been saved.",
        )),
        "settings.startupDiagnosticOff" => Some((
            "下次符合条件的启动：关闭。",
            "Off for future eligible launches.",
        )),
        "settings.startupDiagnosticOn" => Some((
            "下次符合条件的启动：开启。",
            "On for future eligible launches.",
        )),
        "settings.startupDiagnosticReadOnlyOff" => Some((
            "关闭。当前无法更改。",
            "Off. This preference cannot be changed here.",
        )),
        "settings.startupDiagnosticReadOnlyOn" => Some((
            "开启。当前无法在此关闭。",
            "On. This preference cannot be turned off here.",
        )),
        "settings.startupDiagnosticBusy" => Some((
            "启动诊断设置正被使用。请重新检查。",
            "The startup diagnostic preference is busy. Check again.",
        )),
        "settings.startupDiagnosticUnavailable" => Some((
            "当前无法验证启动诊断设置是否开启。",
            "Could not verify whether startup diagnostic files are enabled.",
        )),
        "settings.startupDiagnosticSaved" => Some((
            "已保存偏好。未更改现有诊断文件。",
            "Preference saved. Existing diagnostic files were not changed.",
        )),
        "settings.startupDiagnosticUnchanged" => Some(("偏好未更改。", "Preference unchanged.")),
        "settings.startupDiagnosticStale" => Some((
            "保存前偏好已发生变化，本次未保存。请核对当前状态后再操作。",
            "The preference changed before this action and was not overwritten. Review the current state before trying again.",
        )),
        "settings.startupDiagnosticUncertain" => Some((
            "设置可能已更改，但无法确认是否持久保存。请重新检查。",
            "The preference may have changed, but durable storage could not be confirmed. Check again.",
        )),
        "settings.startupDiagnosticCheckAgain" => Some(("重新检查", "Check again")),
        "settings.nativeMcpLaunch" => Some((
            "在本地 MCP 客户端中配置以下启动命令。打开设置不会启动服务器。",
            "Configure this launch command in your local MCP client. Opening Settings does not start a server.",
        )),
        "settings.nativeMcpDisabled" => Some(("启动权限：禁用", "Launch permission: disabled")),
        "settings.nativeMcpEnabled" => Some(("启动权限：启用", "Launch permission: enabled")),
        "settings.nativeMcpProfileUnavailable" => Some((
            "此配置不可用。仅已初始化的默认本地配置支持修改启动权限。",
            "Permission unavailable. An initialized default local profile is required.",
        )),
        "settings.nativeMcpInvalid" => Some((
            "启动权限文件无效，禁止启动。",
            "Invalid launch permission file. Launch remains blocked.",
        )),
        "settings.nativeMcpRefresh" => Some(("刷新权限状态", "Refresh permission")),
        "settings.nativeMcpEnable" => Some(("允许本地启动", "Allow local launch")),
        "settings.nativeMcpDisable" => Some(("禁止本地启动", "Block local launch")),
        "settings.nativeMcpSaved" => Some(("启动权限已保存。", "Launch permission saved.")),
        "settings.nativeFkPredictionSaveFailed" => Some((
            "未能保存外键预测设置。请查看当前选项后重试。",
            "Could not save foreign key prediction. Review the current setting and try again.",
        )),
        "settings.nativeMcpSaveFailed" => Some((
            "未能确认保存。请查看当前状态后重试。",
            "Could not confirm the change. Review the current status before retrying.",
        )),
        "settings.nativeMcpUnavailable" => Some((
            "此宿主不支持 Native MCP stdio 启动。",
            "This host does not support Native MCP stdio launch.",
        )),
        "settings.nativeMcpConsent" => Some((
            "默认禁止启动。请为已初始化的默认本地配置显式启用；禁用后，新会话无法启动。已在运行的会话请在客户端关闭。",
            "Launch is disabled by default. Enable it explicitly for the initialized default local profile. Disabling stops new launches; close existing sessions in the client.",
        )),
        "settings.nativeMcpScope" => Some((
            "此模式仅公开宿主能力说明，不读取连接或查询历史，不执行 SQL，也不监听网络端口。",
            "This mode only exposes host capabilities. It does not read connections or query history, execute SQL, or listen on a network port.",
        )),
        "settings.nativeMcpStdioScope" => Some((
            "可保存停用的 stdio 配置或修改已保存配置的名称。此版本不启动客户端。",
            "Save disabled stdio configurations or rename existing ones. This build does not start clients.",
        )),
        "settings.nativeMcpStdioFailed" => Some((
            "无法保存配置。请检查 ID、名称和命令；如配置已更改，请重新打开。",
            "Could not save. Check the ID, name and command. Reopen the editor if the configuration changed.",
        )),
        "settings.nativeMcpStdioUnavailable" => Some((
            "无法编辑此配置。只能修改有效 stdio 配置的名称。",
            "This configuration could not be opened. Only saved stdio configurations can be renamed.",
        )),
        "settings.nativeMcpClientPartialInventory" => Some((
            "部分 MCP 配置无法编辑。为保护已保存的配置，当前仅显示服务名称。请检查配置后刷新。",
            "Some MCP configurations cannot be edited. Only server names are shown to protect your saved settings. Check the configuration and refresh.",
        )),
        "settings.nativeMcpClientReadOnly" => Some((
            "此 Rune 构建只能查看已保存的 MCP 客户端配置，不能编辑或连接服务器。",
            "This Rune build can only display saved MCP client configurations. Editing and connecting are unavailable.",
        )),
        "settings.nativeMcpClientInventoryUnsupported" => Some((
            "此宿主不支持读取已保存的 MCP 客户端配置。",
            "This host cannot read saved MCP client configurations.",
        )),
        "settings.nativeMcpClientInventoryUnreadable" => Some((
            "无法读取已保存的 MCP 客户端配置。",
            "Could not read saved MCP client configurations.",
        )),
        "settings.nativeMcpClientInventoryInvalid" => Some((
            "已保存的 MCP 客户端配置无效，未显示清单。",
            "Saved MCP client configurations are invalid. The inventory was not displayed.",
        )),
        "settings.editorSoftWrap" => Some(("自动换行", "Soft Wrap")),
        "settings.editorSoftWrapHint" => Some((
            "在 SQL 编辑器中自动换行，不改动 SQL 文本。",
            "Wrap long lines in the SQL editor without changing the SQL text.",
        )),
        "settings.nativeLogSettingsUnavailable" => Some((
            "无法验证已保存的日志设置，日志级别暂不可修改。启动诊断仍输出到控制台。",
            "Saved logging settings could not be verified. The log level cannot be changed here. Startup diagnostics still go to the console.",
        )),
        "settings.nativeLogLevelSaveFailed" => Some((
            "无法保存日志级别，已保留原有设置。",
            "Could not save the log level. The previous setting was kept.",
        )),
        "settings.nativeLogPathSaveFailed" => Some((
            "无法保存日志目录，已保留原有设置。请选择现有且由当前用户拥有的文件夹。",
            "Could not save the log directory. The previous setting was kept. Choose an existing folder owned by the current user.",
        )),
        "settings.nativeLogDirectoryOpenFailed" => Some((
            "无法打开当前日志目录。请重启应用后重试。",
            "Could not open the current log directory. Restart the app and try again.",
        )),
        "settings.nativeFormatShortcut.hint" => Some((
            "输入组合键，按 Enter 保存，Esc 取消。清空后保存可恢复当前预设。",
            "Type a shortcut and press Enter to save, or Esc to cancel. Save an empty field to use the preset.",
        )),
        "settings.nativeFormatShortcut.invalid" => Some((
            "请输入有效的组合键（最多 64 字节）。原快捷键未更改。",
            "Enter a valid shortcut (up to 64 bytes). The previous binding was kept.",
        )),
        "settings.nativeExecuteShortcut.label" => Some(("执行 SQL", "Execute SQL")),
        "settings.nativeExecuteShortcut.hint" => Some((
            "Mod+R 只在当前 SQL 编辑器获得焦点时执行。Mac 上的 Mod 为 Command，其他系统为 Ctrl。",
            "Mod+R works only in the focused SQL editor. Mod is Command on macOS and Ctrl elsewhere.",
        )),
        "query.nativeExecuteShortcut.idleLinux" => Some((
            "在 SQL 编辑器中按 {shortcut} 执行",
            "Press {shortcut} in the SQL editor to execute",
        )),
        "query.nativeExecuteShortcut.idleModR" => Some((
            "在 SQL 编辑器中按 Mod+R 执行",
            "Press Mod+R in the SQL editor to execute",
        )),
        "query.nativeExecuteShortcut.runningModR" => Some((
            "Mod+R 执行当前 SQL 编辑器中的选区或光标处的语句",
            "Mod+R runs the selection or the statement at the cursor in the focused SQL editor",
        )),
        "settings.nativeEditorFont.bundled" => Some((
            "内置等宽字体（IBM Plex Mono）",
            "Bundled monospace (IBM Plex Mono)",
        )),
        "settings.nativeCombinedRetention.both" => {
            Some(("查询和工作流历史", "Query and workflow history"))
        }
        "settings.nativeCombinedRetention.scope" => Some((
            "仅清理本机查询和工作流历史。",
            "Local query and workflow history only.",
        )),
        "settings.nativeCombinedRetention.days" => Some((
            "请输入 1 至 365 之间的整数天数。",
            "Enter a whole number of days from 1 to 365.",
        )),
        "settings.nativeCombinedRetention.review" => Some(("审核清理范围", "Review cleanup")),
        "settings.nativeCombinedRetention.reviewing" => Some((
            "正在检查查询和工作流历史…",
            "Checking query and workflow history…",
        )),
        "settings.nativeCombinedRetention.removing" => {
            Some(("正在清理已审核的历史…", "Removing reviewed history…"))
        }
        "settings.nativeCombinedRetention.canceling" => {
            Some(("正在取消审核…", "Canceling review…"))
        }
        "settings.nativeCombinedRetention.retryCancel" => Some(("重试取消", "Retry cancel")),
        "settings.nativeCombinedRetention.cancelAdmissionFailed" => Some((
            "未能结束上一次审核，未提交删除。请重试取消。",
            "Could not close the previous cleanup review. No deletion was submitted. Retry cancel.",
        )),
        "settings.nativeCombinedRetention.none" => Some((
            "查询和工作流历史中均无符合条件的记录。",
            "No query or workflow history matches this cleanup.",
        )),
        "settings.nativeCombinedRetention.busy" => Some((
            "历史存储繁忙，请重新审核。",
            "A history store is busy. Review again.",
        )),
        "settings.nativeCombinedRetention.stale" => Some((
            "历史已更改，请重新审核。",
            "History changed. Review cleanup again.",
        )),
        "detail.binaryByteCount" => Some(("{count} 字节", "{count} bytes")),
        "detail.binarySaveFile" => Some(("另存为文件…", "Save as file…")),
        "detail.binaryPickerUnavailable" => Some((
            "未取得可用的文件保存位置。",
            "The file picker did not provide a valid destination.",
        )),
        "detail.binarySaveUnavailable" => {
            Some(("无法开始保存文件。", "Could not start saving the file."))
        }
        "detail.binaryFileSaved" => Some((
            "文件已保存至所选文件夹。",
            "File saved in the selected folder.",
        )),
        "detail.binarySaveFailed" => Some((
            "未保存文件。不会覆盖现有文件。",
            "No file was saved. Existing files are not overwritten.",
        )),
        "detail.binaryFileDurabilityUnknown" => Some((
            "无法确认保存结果。重试前请检查所选位置。",
            "Could not confirm the save. Check the chosen location before retrying.",
        )),
        "detail.nativeValueUnavailable" => {
            Some(("此值暂不可查看。", "Value unavailable in this viewer."))
        }
        "settings.nativeCombinedRetention.unavailable" => Some((
            "无法确认清理结果。请先查看当前历史记录。",
            "Could not confirm the cleanup result. Check the current history before trying again.",
        )),
        "settings.nativeCombinedRetention.delete" => {
            Some(("删除已审核的历史", "Delete reviewed history"))
        }
        "dataTable.binaryPickerUnavailable" => Some((
            "无法打开二进制文件选择器。",
            "The binary file picker is unavailable.",
        )),
        "dataTable.deleteRow" => Some(("删除行", "Delete Row")),
        "dataTable.confirmDeleteRows" => Some((
            "确定删除选中的 {count} 行吗？此操作不可撤销。",
            "Delete {count} selected row(s)? This cannot be undone.",
        )),
        "tableData.restoreRow" => Some(("恢复此行", "Restore This Row")),
        "settings.nativeCombinedRetention.confirmBefore" => Some((
            "永久删除 UTC {cutoff} 之前的本机历史：查询 {query} 条，工作流 {workflow} 条？两项可能只成功一项。数据库和工作流定义不受影响。",
            "Permanently delete local history older than UTC {cutoff}: {query} query entries and {workflow} workflow runs? The two stores may complete independently. Databases and workflow definitions are unchanged.",
        )),
        "settings.nativeCombinedRetention.confirmAll" => Some((
            "永久删除已审核的全部本机历史：查询 {query} 条，工作流 {workflow} 条？两项可能只成功一项。数据库和工作流定义不受影响。",
            "Permanently delete all reviewed local history: {query} query entries and {workflow} workflow runs? The two stores may complete independently. Databases and workflow definitions are unchanged.",
        )),
        "settings.nativeCombinedRetention.committed" => {
            Some(("已删除 {count} 条。", "Removed {count}."))
        }
        "settings.nativeCombinedRetention.failed" => Some(("未完成清理。", "Cleanup failed.")),
        "settings.nativeCombinedRetention.notAttempted" => {
            Some(("未尝试清理。", "Cleanup not attempted."))
        }
        "settings.nativeQueryRetention.scope" => {
            Some(("仅清理本机查询历史。", "Local query history only."))
        }
        "settings.nativeQueryRetention.days" => Some((
            "请输入 1 至 365 之间的整数天数。",
            "Enter a whole number of days from 1 to 365.",
        )),
        "settings.nativeQueryRetention.review" => Some(("审核清理范围", "Review cleanup")),
        "settings.nativeQueryRetention.reviewing" => {
            Some(("正在检查本机查询历史…", "Checking local query history…"))
        }
        "settings.nativeQueryRetention.removing" => {
            Some(("正在清理本机查询历史…", "Removing local query history…"))
        }
        "settings.nativeQueryRetention.canceling" => Some(("正在取消审核…", "Canceling review…")),
        "settings.nativeQueryRetention.retryCancel" => Some(("重试取消", "Retry cancel")),
        "settings.nativeQueryRetention.cancelAdmissionFailed" => Some((
            "未能结束上一次查询历史审核，未提交删除。请重试取消。",
            "Could not close the previous query history review. No deletion was submitted. Retry cancel.",
        )),
        "settings.nativeQueryRetention.none" => Some((
            "没有符合条件的查询历史。",
            "No query history matches this cleanup.",
        )),
        "settings.nativeQueryRetention.busy" => Some((
            "查询历史存储繁忙，请稍后重新审核。",
            "Query history is busy. Review again.",
        )),
        "settings.nativeQueryRetention.stale" => Some((
            "查询历史已更改，未按旧审核清理。请重新审核。",
            "Query history changed. Review cleanup again.",
        )),
        "settings.nativeQueryRetention.unavailable" => Some((
            "无法清理本机查询历史。",
            "Could not clean up local query history.",
        )),
        "settings.nativeQueryRetention.delete" => Some(("删除查询历史", "Delete query history")),
        "settings.nativeQueryRetention.confirmBefore" => Some((
            "永久删除 UTC {cutoff} 之前的 {count} 条本机查询历史？这不会影响工作流历史或数据库。",
            "Permanently delete {count} local query history entries older than UTC {cutoff}? Workflow history and databases are not changed.",
        )),
        "settings.nativeQueryRetention.confirmAll" => Some((
            "永久删除已审核的全部 {count} 条本机查询历史？这不会影响工作流历史或数据库。",
            "Permanently delete all {count} reviewed local query history entries? Workflow history and databases are not changed.",
        )),
        "settings.nativeRetention.unavailable" => Some((
            "此版本暂不支持本机工作流历史清理。",
            "Local workflow history cleanup is not available here.",
        )),
        "settings.nativeRetention.scope" => Some((
            "仅清理本机工作流运行记录。",
            "Local workflow run history only.",
        )),
        "settings.nativeRetention.dayRange" => Some((
            "请输入 1 至 365 之间的整数天数。",
            "Enter a whole number of days from 1 to 365.",
        )),
        "settings.nativeRetention.confirmAll" => Some((
            "永久删除确认时的所有本机工作流运行记录，包括最近的记录？此操作无法撤销，查询历史与工作流定义不会更改。",
            "Permanently delete all local workflow runs present when you confirm, including recent runs? This cannot be undone. Query history and workflow definitions are not changed.",
        )),
        "settings.nativeRetention.cleared" => Some((
            "已清除本机工作流运行记录。",
            "Local workflow run history cleared.",
        )),
        "settings.nativeRetention.confirm" => Some((
            "永久清理 UTC {cutoff} 之前的本机工作流运行记录？将保留该时刻及之后的记录。查询历史与工作流定义不会更改。",
            "Permanently delete local workflow runs older than {cutoff} (UTC)? Runs at or after the cutoff stay. Query history and workflow definitions are not changed.",
        )),
        "settings.nativeRetention.delete" => Some(("删除较早的记录", "Delete older runs")),
        "settings.nativeSnippet.resizeTemplate" => {
            Some(("调整 SQL 模板高度", "Resize SQL template"))
        }
        "settings.nativeSnippet.name" => Some(("片段名称", "Snippet name")),
        "settings.nativeSnippet.editStale" => Some((
            "此片段在编辑期间已更改。请取消后重新打开。",
            "This snippet changed while you were editing. Cancel and reopen it.",
        )),
        "settings.nativeSnippet.refresh" => Some(("刷新片段列表", "Refresh snippets")),
        "settings.nativeSnippet.busy" => Some((
            "片段存储繁忙，请重试。",
            "The snippet store is busy. Try again.",
        )),
        "settings.nativeSnippet.refreshRequired" => Some((
            "此片段已更改。请刷新列表并重新查看当前片段。刷新不会覆盖草稿。",
            "This snippet changed. Refresh the list and review the current snippet. Refreshing keeps your draft.",
        )),
        "settings.nativeSnippet.invalid" => Some((
            "片段或片段存储内容无效。请检查名称是否为空或已存在，以及片段文件是否有效。",
            "Invalid snippet or snippet store. Check for a missing or duplicate name, or an invalid snippet file.",
        )),
        "settings.nativeSnippet.tooLarge" => Some((
            "片段内容或列表过大。",
            "The snippet or the snippet list is too large.",
        )),
        "settings.nativeSnippet.unavailable" => Some((
            "无法访问本机片段存储。",
            "The local snippet store is unavailable.",
        )),
        "settings.nativeEditorFont.system" => Some((
            "系统等宽字体（不可用时使用内置字体）",
            "System monospace (bundled fallback)",
        )),
        "extensions.page.nativeRefresh" => {
            Some(("刷新已安装的扩展", "Refresh installed extensions"))
        }
        "extensions.page.nativeRefreshing" => Some(("正在刷新扩展…", "Refreshing extensions…")),
        "extensions.page.nativeListUnavailable" => Some((
            "当前平台无法读取本地扩展列表。",
            "Installed extensions are unavailable on this platform.",
        )),
        "extensions.page.nativeListUnreadable" => Some((
            "无法验证本地扩展列表。",
            "Could not verify the installed extensions.",
        )),
        "extensions.native.pickZip" => Some((
            "选择要检查的扩展 ZIP 文件。",
            "Choose an extension ZIP to review.",
        )),
        "extensions.native.review" => Some(("检查扩展包…", "Review extension ZIP…")),
        "extensions.native.reviewScope" => Some((
            "可检查最多 8 MiB 的 ZIP 包及其权限。不会安装或运行扩展。",
            "Review a ZIP up to 8 MiB and its requested permissions. Nothing is installed or run.",
        )),
        "extensions.native.reviewFailed" => Some((
            "无法安全读取或验证所选的扩展 ZIP 包。",
            "Could not safely read or validate the selected extension ZIP.",
        )),
        "extensions.native.actionFailed" => Some((
            "无法完成扩展包操作。请刷新已安装扩展后重试。",
            "Could not complete the extension action. Refresh installed extensions and try again.",
        )),
        "extensions.page.nativeReadOnly" => Some((
            "仅查看已安装的扩展。无法打开、启用、禁用、卸载或应用扩展主题。",
            "Installed extensions are read-only. Opening, enabling, disabling, uninstalling, and applying themes are unavailable.",
        )),
        "settings.nativeAppearance.scope" => Some((
            "配色方案可选择浅色、深色或跟随系统。此版本使用内置主题。",
            "Choose Light, Dark, or System under Color scheme. This build uses the built-in theme pack.",
        )),
        "workspace.nativeReadOnly" => Some((
            "可以查看已启用扩展提供的页面。请在 React 版中打开这些页面。",
            "Pages from enabled extensions are listed here. Open them in the React app.",
        )),
        "sqlFile.nativePreparing" => Some((
            "正在读取选定的 SQL 文件…",
            "Preparing the selected SQL file…",
        )),
        "sqlFile.nativeExecuting" => Some((
            "正在对目标数据库执行 SQL…",
            "Executing SQL against the target database…",
        )),
        "settings.nativeTunnels.probeChanged" => Some((
            "隧道已更改，请重新打开测试。",
            "The tunnel changed. Reopen the test.",
        )),
        "settings.nativeTunnels.probeCredential" => Some((
            "无法读取已保存的 SSH 凭据。",
            "The saved SSH credentials could not be read.",
        )),
        "settings.nativeTunnels.probeTrustStore" => Some((
            "无法读取或更新 SSH 主机密钥。",
            "The SSH host keys could not be read or updated.",
        )),
        "settings.nativeTunnels.probeTimeout" => {
            Some(("SSH 隧道测试超时。", "The SSH tunnel test timed out."))
        }
        "settings.nativeTunnels.relayProbeCredential" => Some((
            "无法读取已保存的中继凭据。",
            "The saved relay credentials could not be read.",
        )),
        "settings.nativeTunnels.relayProbeTimeout" => Some((
            "WebSocket 中继测试超时。",
            "The WebSocket relay test timed out.",
        )),
        "settings.nativeTunnels.relayProbeConnection" => Some((
            "WebSocket 中继拒绝了连接或无法访问。",
            "The WebSocket relay rejected the connection or could not be reached.",
        )),
        "settings.nativeTunnels.proxyProbeCredential" => Some((
            "无法读取已保存的 HTTP 代理凭据。",
            "The saved HTTP proxy credentials could not be read.",
        )),
        "settings.nativeTunnels.proxyProbeTimeout" => Some((
            "HTTP CONNECT 测试超时。",
            "The HTTP CONNECT test timed out.",
        )),
        "settings.nativeTunnels.proxyProbeConnection" => Some((
            "HTTP 代理拒绝了 CONNECT，或无法建立连接。",
            "The HTTP proxy rejected CONNECT or could not be reached.",
        )),
        "settings.nativeTunnels.probeConnection" => Some((
            "无法连接 SSH 跳板机或完成身份验证。",
            "Could not connect to or authenticate with the SSH bastion.",
        )),
        "settings.nativeTunnels.deleteUnavailable" => Some((
            "无法核实隧道引用，请关闭并重新打开确认。",
            "Tunnel references could not be verified. Close and reopen the confirmation.",
        )),
        "settings.nativeTunnels.deleteChanged" => Some((
            "隧道或引用已更改，请重新打开确认。",
            "The tunnel or its references changed. Reopen the confirmation.",
        )),
        "settings.nativeTunnels.relayEditCredential" => Some((
            "无法使用已保存的令牌。更改中继地址时，请重新输入或清除令牌。",
            "The saved token cannot be used. When changing the relay URL, enter the token again or clear it.",
        )),
        "settings.nativeTunnels.keepToken" => Some(("保留已保存的令牌", "Keep saved token")),
        "settings.nativeTunnels.clearToken" => Some(("清除已保存的令牌", "Clear saved token")),
        "settings.nativeTunnels.createWebSocket" => {
            Some(("新建 WebSocket 隧道", "Add WebSocket tunnel"))
        }
        "settings.nativeTunnels.createSsh" => Some(("新建 SSH 隧道", "Add SSH tunnel")),
        "settings.nativeTunnels.sshScope" => Some((
            "可编辑 HTTP 代理、SSH 和 WebSocket 隧道。",
            "Edit HTTP proxies, SSH and WebSocket tunnels.",
        )),
        "settings.nativeTunnels.clearPassphrase" => {
            Some(("移除已保存的私钥密码", "Remove saved key passphrase"))
        }
        "settings.nativeTunnels.keepPassphrase" => {
            Some(("保留已保存的私钥密码", "Keep saved key passphrase"))
        }
        "settings.nativeTunnels.agentUnavailable" => Some((
            "无法编辑此隧道。仅支持无已存凭据的单跳 SSH Agent 配置。",
            "This tunnel could not be opened. Editing requires single-hop SSH agent authentication with no stored credentials.",
        )),
        "settings.nativeTunnels.scope" => Some((
            "可新建和编辑 HTTP 代理。其他类型只读；不支持测试或绑定连接。",
            "Create or edit HTTP proxies. Other types are read-only. Testing and connection binding are unavailable.",
        )),
        "settings.nativeTunnels.loadFailed" => Some((
            "无法加载本机保存的隧道定义。未更改已保存内容。",
            "Could not load the saved tunnel definitions. Nothing was changed.",
        )),
        "settings.nativeTunnels.keyUnavailable" => Some((
            "无法安全保存代理密码。请恢复原加密密钥或检查系统钥匙串。",
            "Could not securely save the proxy password. Restore the original key or check the system keychain.",
        )),
        "settings.nativeTunnels.savedPassword" => Some((
            "留空会保留已保存的密码。",
            "Leave the password blank to keep the saved password.",
        )),
        "settings.nativeTunnels.clearingPassword" => Some((
            "保存时会移除已保存的密码，除非输入新密码。",
            "Saving will remove the saved password unless you enter a new one.",
        )),
        "settings.nativeTunnels.timeout" => Some((
            "超时必须是大于零的秒数。",
            "Enter a positive timeout in seconds.",
        )),
        "settings.nativeTunnels.clearPassword" => {
            Some(("移除已保存的密码", "Remove saved password"))
        }
        "settings.nativeTunnels.keepPassword" => Some(("保留已保存的密码", "Keep saved password")),
        _ => None,
    };
    if let Some((zh, en)) = native {
        return Some(match locale {
            BuiltinLanguage::SimplifiedChinese => zh,
            BuiltinLanguage::English => en,
        });
    }
    let table: &[(&str, &str)] = match locale {
        BuiltinLanguage::SimplifiedChinese => &ZH_CN,
        BuiltinLanguage::English => &EN,
    };
    match table.binary_search_by(|(candidate, _)| (*candidate).cmp(key)) {
        Ok(index) => Some(table[index].1),
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_zh_cn_table_has_no_undocumented_empty_values() {
        // `valueSearch.status.idle` is empty on purpose: it is a status line with
        // nothing to report yet (see `i18n.rs`). Everything else must carry text —
        // an empty value renders as a blank label or tooltip.
        let empties: Vec<&str> = ZH_CN
            .iter()
            .filter(|(_, value)| value.is_empty())
            .map(|(key, _)| *key)
            .collect();
        assert_eq!(empties, ["valueSearch.status.idle"]);
    }

    #[test]
    fn view_owned_pack_only_overlays_generated_keys_without_cross_view_state() {
        use super::*;
        let key = "common.cancel";
        let fallback = BuiltinLanguage::English;
        let mut pack = datazen_ui_api::LanguagePackMessages {
            code: "ja".into(),
            label: "Japanese".into(),
            ..Default::default()
        };
        pack.messages.insert(key.into(), "キャンセル".into());
        pack.messages
            .insert("not.a.key".into(), "unexpected".into());
        assert_eq!(translate_for_view(Some(&pack), fallback, key), "キャンセル");
        assert_eq!(
            translate_for_view(Some(&pack), fallback, "not.a.key"),
            "not.a.key"
        );
        assert_eq!(
            translate_for_view(Some(&pack), fallback, "common.save"),
            translate_for_view(None, fallback, "common.save")
        );
        assert_ne!(translate_for_view(None, fallback, key), "キャンセル");
        pack.code = "en".into();
        assert_eq!(
            translate_for_view(Some(&pack), fallback, key),
            translate_for_view(None, fallback, key)
        );
    }

    use super::*;

    #[test]
    fn the_table_covers_the_react_packs() {
        assert!(len() > 3_000, "only {} zh-CN entries", len());
        let mut previous = "";
        for (key, _) in ZH_CN.iter() {
            assert!(*key > previous, "{key} is out of order");
            previous = key;
        }
    }

    #[test]
    fn a_known_key_returns_its_chinese_text() {
        assert_eq!(t("common.save"), "保存");
        assert_eq!(t("common.cancel"), "取消");
        assert!(has("common.save"));
    }

    #[test]
    fn english_table_is_used_only_in_its_render_scope() {
        assert_eq!(
            EN.iter().map(|(key, _)| key).collect::<Vec<_>>(),
            ZH_CN.iter().map(|(key, _)| key).collect::<Vec<_>>()
        );
        with_language(BuiltinLanguage::English, || {
            assert_eq!(t("settings.appearance"), "Appearance");
            with_language(BuiltinLanguage::SimplifiedChinese, || {
                assert_eq!(t("settings.appearance"), "外观");
            });
            assert_eq!(t("settings.appearance"), "Appearance");
        });
        assert_eq!(t("settings.appearance"), "外观");
    }

    #[test]
    fn an_unknown_key_falls_back_to_the_key() {
        assert_eq!(t("datazen.no.such.key"), "datazen.no.such.key");
        assert!(!has("datazen.no.such.key"));
    }

    /// Every `t("key")` written in the crate must resolve to a pack entry, so a
    /// typo shows up in the test run instead of in the UI as a raw key.
    #[test]
    fn every_key_the_ui_asks_for_exists() {
        let mut checked = 0;
        for (path, source) in rust_sources() {
            if path.file_name().is_some_and(|name| name == "i18n.rs") {
                continue;
            }
            for key in translation_keys(&source) {
                assert!(
                    has(key),
                    "{} asks for {key}, which the zh-CN packs do not define",
                    path.display()
                );
                assert!(
                    lookup(BuiltinLanguage::English, key).is_some(),
                    "{} asks for {key}, which has no English translation",
                    path.display()
                );
                checked += 1;
            }
        }
        assert!(checked > 0, "no t(\"…\") call found in the crate");
    }

    /// Every `.rs` file under `src/`, with its text.
    fn rust_sources() -> Vec<(std::path::PathBuf, String)> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut sources = Vec::new();
        collect(&root, &mut sources);
        sources
    }

    fn collect(dir: &std::path::Path, into: &mut Vec<(std::path::PathBuf, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect(&path, into);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    into.push((path, text));
                }
            }
        }
    }

    /// The keys in every `t("…")` call in `source`'s code lines. A `//` line —
    /// `//!` and `///` doc comments included — is prose: a quoted example like
    /// `t("...")` in a doc comment describes the call sites the guard checks,
    /// and is not a key the packs must define.
    fn translation_keys(source: &str) -> Vec<&str> {
        let mut keys = Vec::new();
        for line in source.lines() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            translation_keys_in_line(line, &mut keys);
        }
        keys
    }

    /// The `t("…")` keys in one code line.
    fn translation_keys_in_line<'a>(line: &'a str, keys: &mut Vec<&'a str>) {
        let bytes = line.as_bytes();
        let mut i = 0;
        while i + 2 < bytes.len() {
            let call = bytes[i] == b't'
                && bytes[i + 1] == b'('
                && bytes[i + 2] == b'"'
                && (i == 0 || !is_ident(bytes[i - 1]));
            if !call {
                i += 1;
                continue;
            }
            let start = i + 3;
            let mut end = start;
            while end < bytes.len() && bytes[end] != b'"' {
                end += 1;
            }
            if end >= bytes.len() {
                break;
            }
            if let Some(key) = line.get(start..end) {
                keys.push(key);
            }
            i = end + 1;
        }
    }

    fn is_ident(byte: u8) -> bool {
        byte.is_ascii_alphanumeric() || byte == b'_'
    }

    #[test]
    fn placeholders_survive_translation() {
        let Some((_, text)) = ZH_CN.iter().find(|(_, text)| text.contains("{count}")) else {
            panic!("no zh-CN entry carries a {{count}} placeholder");
        };
        assert!(text.contains("{count}"));
    }
}
