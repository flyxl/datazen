//! Dashboard editing and presentation.

pub(super) fn labels(key: &str) -> Option<super::Labels> {
    Some(match key {
        "dashboard.reloadSaved" => ("重新读取", "Reload saved data"),
        "dashboard.recordedReadOnly" => ("仅查看已保存的看板和运行记录，不执行 SQL。", "Read-only saved dashboards and runs. No SQL is executed."),
        "dashboard.recordedLoading" => ("正在读取已保存数据…", "Reading saved data…"),
        "dashboard.recordedChanged" => ("已保存看板或卡片已变更，请重新读取。", "The saved dashboard or card changed. Reload saved data."),
        "dashboard.recordedUnavailable" => ("无法确认或读取已保存数据。请重新读取。", "Could not verify or read saved data. Reload to retry."),
        "dashboard.recordedView" => ("查看已记录结果", "View recorded result"),
        "dashboard.recordedNotLoaded" => ("选择查看已记录结果。", "Select View recorded result to read the saved output."),

        "dashboard.addPendingQuery" => ("新建 SQL 报表", "New SQL report"),
        "dashboard.displayChart" => ("图表", "Chart"),
        "dashboard.displayDefault" => ("默认视图", "Default view"),
        "dashboard.displayInvalidAxes" => (
            "请选择仍存在的字段，且不要重复添加系列。",
            "Choose available fields and avoid duplicate series.",
        ),
        "dashboard.displayReloadDenied" => (
            "无法重新校验：卡片已变更或不可读。草稿未提交。",
            "The original card changed or is unavailable. The draft was not submitted again.",
        ),
        "dashboard.displaySaveFailed" => (
            "未能确认保存。请重新加载卡片后再检查草稿。",
            "Save could not be confirmed. Recheck the original card before retrying.",
        ),
        "dashboard.displayTable" => ("表格", "Table"),
        "dashboard.editDisplay" => ("编辑显示", "Edit display"),
        "dashboard.editPendingQuery" => ("编辑待运行的 SQL 报表", "Edit pending SQL report"),
        "dashboard.historyUsesCurrentChartSettings" => (
            "使用当前卡片的图表设置。",
            "Uses current card chart settings.",
        ),
        "dashboard.layoutSaveFailed" => ("无法保存看板布局。", "Could not save dashboard layout."),
        "dashboard.legacyBasicAmbiguous" => (
            "无法唯一确认此看板报表。",
            "The dashboard report identity is ambiguous.",
        ),
        "dashboard.legacyBasicConnectionChanged" => (
            "报表运行前，SQL 连接已切换。请重新打开此报表的连接后再试。",
            "The SQL connection changed before the widget could run.",
        ),
        "dashboard.legacyBasicUnbound" => (
            "此报表没有保存 SQL 连接。请打开所需连接，然后保存一份新报表。",
            "This report has no saved SQL connection. Open the intended connection and save a new report.",
        ),
        "dashboard.legacyBasicWrongConnection" => (
            "请先打开此报表保存的 SQL 连接，再运行报表。",
            "Open the report's saved SQL connection before running it.",
        ),
        "dashboard.legacyBasicWrongDatabase" => (
            "请先选择此报表保存的 SQL 数据库，再运行报表。",
            "Select the report's saved SQL database before running it.",
        ),
        "dashboard.legacyReportBusy" => ("正在读取报表…", "Reading the report…"),
        "dashboard.legacyReportDisplayTitleOnly" => (
            "只修改显示标题，不更改 SQL 或历史。",
            "Changes the display title only, not SQL or history.",
        ),
        "dashboard.legacyReportIdle" => ("尚未运行。", "Not run yet."),
        "dashboard.legacyReportNotLoaded" => ("刷新即可加载报表数据。", "Refresh to load the report data."),
        "dashboard.legacyReportRename" => ("重命名报表", "Rename report"),
        "dashboard.legacyReportRun" => ("运行报表", "Run report"),
        "dashboard.legacyReportSourceChanged" => (
            "报表来源已变化。请重新打开看板。",
            "The report source changed. Reopen the dashboard.",
        ),
        "dashboard.legacyReportSourceNeedsInitialization" => (
            "当前只读来源尚未就绪，请初始化后重新连接。",
            "This read-only source is not ready. Initialize it and reconnect.",
        ),
        "dashboard.legacyReportUnavailable" => (
            "当前无法运行此报表。",
            "This report cannot run with the current connection.",
        ),
        "dashboard.moveDown" => ("下移报表", "Move report down"),
        "dashboard.moveUp" => ("上移报表", "Move report up"),
        "dashboard.moveWidget" => ("拖动以移动报表", "Drag to move report"),
        "dashboard.nativeAttachBoardChanged" => (
            "目标看板已变化，请关闭后重新打开。",
            "The target dashboard changed. Close this dialog and try again.",
        ),
        "dashboard.nativeAttachNoCapture" => (
            "无法验证此运行的已保存历史记录，未添加组件。",
            "The saved history for this run could not be verified. No widget was added.",
        ),
        "dashboard.nativeAttachQuerySaveError" => ("未能保存查询图表。", "Could not save the query chart."),
        "dashboard.nativeAttachSaveError" => (
            "未能保存工作流组件。",
            "Could not save the workflow widget.",
        ),
        "dashboard.nativeAttachStaleQuery" => (
            "无法验证当前查询结果，请关闭后重新打开。",
            "The selected query result is unavailable. Close this dialog and try again.",
        ),
        "dashboard.nativeAttachStaleRun" => (
            "工作流运行已变化，请关闭后重新打开。",
            "The workflow run changed. Close this dialog and try again.",
        ),
        "dashboard.nativeAttachWorkflowMissing" => (
            "找不到可绑定的已保存工作流。",
            "The saved workflow is no longer available to attach.",
        ),
        "dashboard.nativeBoardMissing" => (
            "所选看板已不存在。",
            "The selected dashboard no longer exists.",
        ),
        "dashboard.nativeCapturedReportAdd" => ("从已保留查询添加报表", "Add report from a retained query"),
        "dashboard.nativeCapturedReportDescription" => (
            "使用现有查询结果，不运行 SQL，不复制运行历史。",
            "Use an existing query result without running SQL or copying run history.",
        ),
        "dashboard.nativeCapturedReportUnavailable" => (
            "报表未保存：没有可用的保留查询，或来源已变化。",
            "Report not saved: no retained query is available, or its source changed.",
        ),
        "dashboard.nativeCatalogError" => ("无法读取看板清单。", "Could not read the dashboard list."),
        "dashboard.backendUnavailable" => ("当前后端不支持看板报表。", "Dashboard reports are unavailable on this backend."),
        "dashboard.legacyDashboardReadFailed" => ("无法读取看板报表。", "Could not read dashboard reports."),
        "dashboard.nativeChartConfigInvalid" => (
            "图表配置无效。请选择当前结果中的字段。",
            "Invalid chart configuration. Use fields from the current result.",
        ),
        "dashboard.nativeChartConfigSaved" => ("图表配置已保存。", "Chart configuration saved."),
        "dashboard.nativeChartConfigStale" => (
            "此图表已变化。请关闭后重新打开，再修改配置。",
            "This chart changed. Close it and reopen before editing the configuration.",
        ),
        "dashboard.nativeChartConfigUnverified" => (
            "无法确认图表配置是否已保存。请重新打开图表检查后再试。",
            "Could not verify whether the chart configuration was saved. Reopen the chart and check before trying again.",
        ),
        "dashboard.nativeDeleteChanged" => (
            "看板已变更。请关闭此弹框后重新查看。",
            "The dashboard has changed. Close this dialog and review it again.",
        ),
        "dashboard.nativeDeleteMissing" => (
            "要删除的看板或报表已不存在。",
            "The dashboard or report no longer exists.",
        ),
        "dashboard.nativeDeleteSaveFailed" => (
            "无法保存删除操作。请检查存储权限后重试。",
            "Could not save the deletion. Check storage permissions and try again.",
        ),
        "dashboard.nativeIntervalAuthorizationUnavailable" => (
            "此版本暂不支持授权定时刷新。",
            "Schedule authorization is unavailable in this version.",
        ),
        "dashboard.nativeNewPanelNotOpened" => (
            "看板已创建，但未能打开。列表可用后可从中选择该看板。",
            "The dashboard was created but could not be opened. Select it from the board list when it is available.",
        ),
        "dashboard.nativeNewPanelUnverified" => (
            "无法确认看板是否已创建。当前看板仍处于选中状态，请先检查列表再重试。",
            "Could not verify dashboard creation. The current dashboard is still selected. Check the list before trying again.",
        ),
        "dashboard.nativeNoWidget" => ("此看板没有组件。", "This dashboard has no widgets."),
        "dashboard.nativeQueryCaptureRemoved" => (
            "原始查询结果已不再保留。",
            "The original query result is no longer retained.",
        ),
        "dashboard.nativeQueryRefreshDenied" => (
            "原查询的连接或权限已变化，无法刷新图表。",
            "The query connection or permission has changed. The chart could not be refreshed.",
        ),
        "dashboard.nativeQueryRefreshFailed" => (
            "无法刷新查询图表。请重试。",
            "Could not refresh the query chart. Try again.",
        ),
        "dashboard.nativeRenameNotDisplayed" => (
            "新名称已保存，但尚无法重新读取看板。",
            "The new name was saved, but the dashboard could not be reopened.",
        ),
        "dashboard.nativeRenameUnverified" => (
            "无法确认看板是否已重命名，请查看当前名称后再重试。",
            "Could not verify the dashboard rename. Check the current name before trying again.",
        ),
        "dashboard.nativeReportAdd" => ("添加报表", "Add report"),
        "dashboard.nativeReportManualWorkflow" => (
            "已保存的工作流 · 手动运行 · 表格",
            "Saved workflow · Manual run · Table",
        ),
        "dashboard.nativeReportUnavailable" => (
            "当前无法保存或没有可用的工作流。请重新打开后重试。",
            "Could not save this report or no workflow is available. Reopen the editor to try again.",
        ),
        "dashboard.nativeScheduleDisabled" => (
            "请先启用此报表并保存定时刷新策略。",
            "Enable this report and save an interval refresh policy first.",
        ),
        "dashboard.nativeScheduleUnsupportedRecipe" => (
            "定时刷新需要受支持的 PostgreSQL 或 MySQL 连接、明确的数据库和只读查询。",
            "Scheduled refresh needs a supported PostgreSQL or MySQL connection, an explicit database, and a read-only query.",
        ),
        "dashboard.nativeWidgetEditTitle" => ("编辑标题", "Edit title"),
        "dashboard.nativeWidgetTitleField" => ("组件标题", "Widget title"),
        "dashboard.nativeWidgetTitleInvalid" => ("请输入有效的组件标题。", "Enter a valid widget title."),
        "dashboard.nativeWidgetTitleQuerySource" => ("来源：保留的查询结果", "Source: retained query result"),
        "dashboard.nativeWidgetTitleStale" => (
            "组件已变化。请重新打开后再编辑标题。",
            "The widget changed. Reopen the editor to edit its title.",
        ),
        "dashboard.nativeWidgetTitleUnavailable" => (
            "无法编辑此组件的标题。",
            "This widget's title cannot be edited.",
        ),
        "dashboard.nativeWidgetTitleUnverified" => (
            "无法确认标题是否已保存，请查看当前标题。",
            "Could not verify the save. Check the widget's current title.",
        ),
        "dashboard.nativeWidgetTitleWorkflowSource" => ("来源：保留的工作流结果", "Source: retained workflow result"),
        "dashboard.nativeWorkflowCaptureError" => (
            "无法确认关联运行的原始结果。",
            "Could not verify the original result for this widget.",
        ),
        "dashboard.nativeWorkflowCaptureRemoved" => (
            "关联运行已不在工作流历史记录中。",
            "The linked run is no longer in workflow history.",
        ),
        "dashboard.nativeWorkflowCaptured" => (
            "来自添加组件时的已完成工作流运行。",
            "From the completed workflow run that added this widget.",
        ),
        "dashboard.nativeWorkflowMissing" => (
            "找不到已关联的工作流。",
            "The linked workflow no longer exists.",
        ),
        "dashboard.nativeWorkflowNoRows" => ("结果没有数据行。", "The result returned no rows."),
        "dashboard.nativeWorkflowNotRun" => (
            "该组件没有关联的运行结果。打开看板不会运行工作流。",
            "There is no linked run for this widget. Opening the dashboard does not run the workflow.",
        ),
        "dashboard.nativeWorkflowOutputError" => (
            "工作流未生成可显示的表格结果。",
            "The workflow did not produce a usable table.",
        ),
        "dashboard.nativeWorkflowTruncated" => ("仅显示部分结果。", "Only part of the result is displayed."),
        "dashboard.nativeWorkflowUnsupported" => (
            "本机看板不支持此组件。",
            "This widget is not supported on the native dashboard.",
        ),
        "dashboard.pendingQueryInvalid" => (
            "请输入带引号的主键查询。主键放在首列，其后可选普通 INTEGER 列；须包含 ORDER BY、ASC 和 LIMIT。未保存。",
            "Use a quoted primary-key projection with ORDER BY, ASC and LIMIT. Nothing was saved.",
        ),
        "dashboard.pendingQueryNotRun" => ("尚未运行", "Not run"),
        "dashboard.pendingQueryScope" => (
            "当前只读 SQLite · main · 手动。选择整数主键，可附加最多七个普通 INTEGER 列，按主键升序且须有 LIMIT。保存不会执行 SQL。",
            "Current read-only SQLite · main · Manual. Select an integer primary key and up to seven ordinary INTEGER columns. Sort by primary key ascending, with LIMIT. Save does not execute.",
        ),
        "dashboard.pendingQuerySourceRequired" => (
            "请重新连接原来的只读 SQLite 数据库。",
            "Reconnect the original read-only SQLite database.",
        ),
        "dashboard.pendingQuerySql" => ("SQL（单条只读查询）", "SQL (one read-only query)"),
        "dashboard.pendingQueryStale" => (
            "报表或连接已变化，未保存。请重新打开。",
            "The report or connection changed. Nothing was saved. Reopen to try again.",
        ),
        "dashboard.previewSqlColumns" => ("检查可用列", "Check available columns"),
        "dashboard.previewSqlColumnsUnavailable" => (
            "无法验证此 SQL 的列。",
            "Could not verify columns for this SQL.",
        ),
        "dashboard.projectionPresentationSaveFailed" => (
            "无法保存显示设置。请重新检查该报表。",
            "Could not save display settings. Check this report again.",
        ),
        "dashboard.projectionRemoveSeries" => ("移除系列 {field}", "Remove series {field}"),
        "dashboard.projectionSeriesChartUnavailable" => (
            "无法精确绘制此结果；请切换到表格查看。",
            "This result cannot be plotted exactly. Switch to Table to see the values.",
        ),
        "dashboard.projectionSeriesUnavailable" => ("无法显示此结果。", "This result is unavailable."),
        "dashboard.reloadDisplay" => ("重新校验原卡片", "Recheck original card"),
        "dashboard.reportDatabase" => ("数据库", "Database"),
        "dashboard.resizeWidget" => ("调整报表大小", "Resize report"),
        "dashboard.selectReportDatabase" => ("请选择数据库", "Select a database"),
        "dashboard.tileChart" => ("图", "Chart"),
        "dashboard.tileTable" => ("表", "Table"),
        "dashboard.viewChart" => ("图表", "Chart"),
        "dashboard.viewTable" => ("表格", "Table"),
        "dashboard.widgetEditSaveFailed" => (
            "保存报表失败。草稿已保留，可以重试。",
            "Could not save the report. Your changes are still in the drawer. Try saving again.",
        ),
        "dashboard.widgetEditSqlReadOnly" => ("SQL（只读）", "SQL (read-only)"),
        "dashboard.workflowProjectionCheck" => ("检查运行条件", "Check run availability"),
        "dashboard.workflowProjectionHistoryEmpty" => ("没有已保存的运行。", "No saved runs."),
        "dashboard.workflowProjectionHistoryOutput" => ("历史运行结果", "Saved run result"),
        "dashboard.workflowProjectionOutput" => ("本次运行结果", "Current run result"),
        "dashboard.workflowProjectionOutputEmpty" => ("没有返回行。", "No rows returned."),
        "dashboard.workflowProjectionPending" => ("正在处理…", "Working…"),
        "dashboard.workflowProjectionRun" => ("运行", "Run"),
        "dashboard.workflowProjectionUnavailable" => (
            "该组件当前不可运行或结果不可用。",
            "This widget cannot run now or its result is unavailable.",
        ),
        _ => return None,
    })
}
