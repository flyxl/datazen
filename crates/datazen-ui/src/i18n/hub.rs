//! Navigation, table and workspace actions.

pub(super) fn labels(key: &str) -> Option<super::Labels> {
    Some(match key {
        "connWin.home.backToHome" => ("连接概览", "Connection overview"),
        "connWin.home.noRecentQueries" => ("暂无查询历史", "No query history"),
        "connWin.home.recentPanels" => ("最近访问", "Recently visited"),
        "connWin.home.recentQueries" => ("查询历史", "Query history"),
        "connWin.home.subtitle" => (
            "选择快捷操作，或继续最近访问的工作",
            "Choose an action or return to a recent tab",
        ),
        "dataTable.binaryPickerUnavailable" => (
            "无法打开二进制文件选择器。",
            "The binary file picker is unavailable.",
        ),
        "dataTable.confirmDeleteRows" => (
            "确定删除选中的 {count} 行吗？此操作不可撤销。",
            "Delete {count} selected row(s)? This cannot be undone.",
        ),
        "dataTable.deleteRow" => ("删除行", "Delete Row"),
        "dataTable.filtersNeedLiveTable" => (
            "请先连接数据库并打开数据表，再应用结构化筛选。",
            "Connect to a database and open a table before applying structured filters.",
        ),
        "dataTable.freezeThrough" => ("冻结到此列", "Freeze through This Column"),
        "dataTable.unfreezeColumns" => ("取消冻结", "Unfreeze Columns"),
        "extensions.native.actionFailed" => (
            "无法完成扩展包操作。请刷新已安装扩展后重试。",
            "Could not complete the extension action. Refresh installed extensions and try again.",
        ),
        "extensions.native.pickZip" => (
            "选择要检查的扩展 ZIP 文件。",
            "Choose an extension ZIP to review.",
        ),
        "extensions.native.review" => ("检查扩展包…", "Review extension ZIP…"),
        "extensions.native.reviewFailed" => (
            "无法安全读取或验证所选的扩展 ZIP 包。",
            "Could not safely read or validate the selected extension ZIP.",
        ),
        "extensions.native.reviewScope" => (
            "可检查最多 8 MiB 的 ZIP 包及其权限。不会安装或运行扩展。",
            "Review a ZIP up to 8 MiB and its requested permissions. Nothing is installed or run.",
        ),
        "extensions.page.emptyHint" => (
            "安装插件包（.zip）即可添加扩展应用或主题。",
            "Install a plugin package (.zip) to add apps or themes.",
        ),
        "extensions.page.filterWorkspace" => ("扩展应用 ({count})", "Apps ({count})"),
        "extensions.page.groupWorkspace" => ("扩展应用", "Extension apps"),
        "extensions.page.nativeListUnavailable" => (
            "当前平台无法读取本地扩展列表。",
            "Installed extensions are unavailable on this platform.",
        ),
        "extensions.page.nativeListUnreadable" => (
            "无法验证本地扩展列表。",
            "Could not verify the installed extensions.",
        ),
        "extensions.page.nativeReadOnly" => (
            "仅查看已安装的扩展。无法打开、启用、禁用、卸载或应用扩展主题。",
            "Installed extensions are read-only. Opening, enabling, disabling, uninstalling, and applying themes are unavailable.",
        ),
        "extensions.page.nativeRefresh" => ("刷新已安装的扩展", "Refresh installed extensions"),
        "extensions.page.nativeRefreshing" => ("正在刷新扩展…", "Refreshing extensions…"),
        "extensions.page.title" => ("扩展管理", "Manage extensions"),
        "hub.addColumn" => ("添加列", "Add column"),
        "hub.addFavorite" => ("添加到 SQL 收藏", "Add to SQL favorites"),
        "hub.all" => ("全部结果", "All results"),
        "hub.backTree" => ("返回数据库", "Back to databases"),
        "hub.choose" => ("选择数据库", "Choose database"),
        "hub.closeInbound" => ("收起引用", "Hide references"),
        "hub.closed" => ("最近关闭的表", "Closed tables"),
        "hub.command" => ("命令", "Command"),
        "hub.continue" => ("继续工作", "Resume work"),
        "hub.dirtyCells" => ("{n} 个暂存修改", "{n} pending edits"),
        "hub.draft" => ("未保存", "Unsaved"),
        "hub.drafts" => ("草稿", "Drafts"),
        "hub.editingCell" => ("正在编辑", "Editing"),
        "hub.fileError" => (
            "无法读取文件，请选择可读的 UTF-8 SQL 文件。",
            "Choose a readable UTF-8 SQL file.",
        ),
        "hub.fileSaved" => ("SQL 文件已保存", "SQL file saved"),
        "hub.fileTab" => ("文件", "Files"),
        "hub.files" => ("SQL 文件", "SQL files"),
        "hub.frequent" => ("常用连接", "Frequent connections"),
        "hub.gridShape" => (
            "{rows} 行 · {columns} 列",
            "{rows} rows · {columns} columns",
        ),
        "hub.inbound" => ("引用此表", "Referenced by"),
        "hub.nameLength" => ("请输入 1 到 64 个字符。", "Use 1 to 64 characters."),
        "hub.noClosed" => (
            "当前会话没有可重新打开的表。",
            "No tables to reopen in this session.",
        ),
        "hub.noDrafts" => ("已打开的查询均无待保存的更改。", "No unsaved queries."),
        "hub.noFiles" => (
            "暂无打开的 SQL 文件。打开文件后可在这里切换。",
            "Open a SQL file to see it here.",
        ),
        "hub.noMatches" => (
            "没有匹配的资源，请尝试其他关键词。",
            "No matches. Try a different search.",
        ),
        "hub.noOpen" => ("当前没有打开的标签页。", "No open tabs."),
        "hub.noQueries" => (
            "新建查询或打开 SQL 文件后，可在这里继续编辑。",
            "Create a query or open a SQL file to resume it here.",
        ),
        "hub.noSession" => (
            "请先连接数据库，再打开查询或 SQL 文件。",
            "Connect to a database to open a query or SQL file.",
        ),
        "hub.object" => ("对象", "Object"),
        "hub.open" => ("当前打开", "Open tabs"),
        "hub.openFile" => ("打开 SQL 文件", "Open SQL file"),
        "hub.otherOwner" => (
            "此查询属于其他连接。请切回标签上标明的连接后执行，或在当前连接中新建查询。",
            "Switch back to the connection shown on this tab to run it, or start a new query here.",
        ),
        "hub.page" => ("第 {n} 页", "Page {n}"),
        "hub.pages" => ("第 {n} / {total} 页", "Page {n} / {total}"),
        "hub.pendingCreate" => (
            "请先完成建表或关闭新建表标签，再切换连接。",
            "Finish creating the table or close its tab before switching connections.",
        ),
        "hub.pendingQueries" => (
            "切换到此连接会关闭 SQL 标签页，请先保存或关闭未保存的查询。",
            "This connection closes SQL tabs. Save or close unsaved queries first.",
        ),
        "hub.pendingTable" => (
            "当前连接有未完成的表格修改，请先提交或回滚，再切换连接。",
            "Commit or roll back pending table changes before switching connections.",
        ),
        "hub.query" => ("查询", "Query"),
        "hub.queryLegacy" => ("查询（旧版）", "Query (legacy)"),
        "hub.recent" => ("最近访问", "Recent"),
        "hub.recentFiles" => ("最近使用的文件", "Recent files"),
        "hub.rename" => ("重命名查询", "Rename query"),
        "hub.reopen" => ("重新打开", "Reopen"),
        "hub.retype" => ("更改类型", "Change type"),
        "hub.saved" => ("收藏", "Saved"),
        "hub.search" => (
            "搜索名称、连接、数据库或 SQL 内容",
            "Search names, connections, databases or SQL",
        ),
        "hub.selectedCells" => ("已选 {n} 个单元格", "{n} cells selected"),
        "hub.selectedRows" => ("已选 {n} 行", "{n} rows selected"),
        "hub.sqlSearch" => ("搜索 SQL", "Find SQL"),
        "hub.staged" => ("暂存修改", "Staged edits"),
        "hub.stale" => (
            "收藏已更新，请重新选择。",
            "Favorites have changed. Select the entry again.",
        ),
        "hub.table" => ("表", "Table"),
        "hub.target" => ("新查询将使用 {name}", "New queries will use {name}"),
        "hub.unavailable" => (
            "当前连接无法读取收藏。",
            "Favorites are unavailable for this connection.",
        ),
        "hub.unsaved" => ("有未保存的更改", "Unsaved changes"),
        "hub.workflowConnection" => ("默认连接", "Default connection"),
        "hub.workflowConnectionHint" => (
            "未单独指定连接的步骤将使用此连接。",
            "Steps use this connection unless they specify another one.",
        ),
        "hub.workflowDatabaseHint" => (
            "未单独指定数据库的步骤将使用此数据库。",
            "Steps use this database unless they specify another one.",
        ),
        "hub.wrongConnection" => (
            "请先切换到此收藏所属的数据库连接。",
            "Switch to the connection that owns this favorite.",
        ),
        "workspace.defaultHint" => (
            "从左侧或下方选择一个扩展应用。",
            "Choose an extension app in the sidebar or below.",
        ),
        "workspace.defaultTitle" => ("扩展应用", "Extension apps"),
        "workspace.emptyHint" => (
            "在“扩展管理”中安装扩展应用，即可在此打开。",
            "Install an app in Manage extensions to open it here.",
        ),
        "workspace.emptyTitle" => ("还没有扩展应用", "No extension apps yet"),
        "workspace.nativeReadOnly" => (
            "可以查看已启用扩展提供的页面。请在 React 版中打开这些页面。",
            "Pages from enabled extensions are listed here. Open them in the React app.",
        ),
        "workspace.openExtensions" => ("打开扩展管理", "Manage extensions"),
        _ => return None,
    })
}
