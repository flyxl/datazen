
pub(super) fn labels(key: &str) -> Option<super::Labels> {
    Some(match key {
        "settings.ai.contextAccepted" => ("桌面已接受请求。", "The desktop accepted the request."),
        "settings.ai.contextBrowse" => ("选择目录…", "Browse for folder…"),
        "settings.ai.contextCancelled" => ("已取消。", "Request cancelled."),
        "settings.ai.contextDurableNote" => (
            "仅用于打开文件夹；当前不会将文件读入 AI。",
            "Opens the folder only. AI does not read files from it yet.",
        ),
        "settings.ai.contextDurableRefused" => (
            "无法保存或清除该文件夹。请选择受支持的本机私有文件夹，或继续使用默认文件夹。",
            "Could not save or forget the folder. Select a supported private local folder or keep using the default.",
        ),
        "settings.ai.contextForgetDurable" => ("忘记已保存的文件夹", "Forget saved folder"),
        "settings.ai.contextPending" => ("等待桌面响应…", "Waiting for the desktop…"),
        "settings.ai.contextRefused" => ("无法打开上下文目录。", "The context folder request failed."),
        "settings.ai.contextSaveDurable" => ("记住此文件夹", "Remember this folder"),
        "settings.ai.contextUseUntilClose" => ("使用至离开 AI 设置", "Use until leaving AI Settings"),
        "settings.ai.localCatalogFailed" => (
            "无法读取本地模型目录。",
            "Could not read the local model catalog.",
        ),
        "settings.ai.nativeCatalogReachable" => ("模型目录可访问", "Model catalog reachable"),
        "settings.ai.nativeCatalogTest" => ("测试连接", "Test connection"),
        "settings.ai.nativeCatalogTesting" => ("正在测试连接…", "Testing connection…"),
        "settings.ai.nativeModelInvalid" => ("请输入有效的模型信息。", "Enter a valid model."),
        "settings.ai.nativeModelMissing" => (
            "模型配置已更改，请重新打开设置。",
            "The model profile changed. Reopen Settings.",
        ),
        "settings.ai.nativeModelReadFailed" => ("无法读取模型配置。", "Could not read the model profiles."),
        "settings.ai.nativeModelSaveFailed" => ("无法保存模型配置。", "Could not save the model profiles."),
        "settings.ai.skills.inspectFailed" => (
            "无法读取所选技能目录。",
            "The selected skills folder could not be read.",
        ),
        "settings.ai.skills.inspectFolder" => (
            "选择目录并查看技能名称…",
            "Choose folder to view skill names…",
        ),
        "settings.ai.skills.inspectPending" => ("正在读取技能名称…", "Reading skill names…"),
        "settings.webLanguageLoading" => ("正在读取语言…", "Reading language…"),
        "settings.webLanguageSaving" => ("正在保存语言…", "Saving language…"),
        "settings.webLanguageUnavailable" => ("语言暂不可用", "Language unavailable"),
        "settings.webLanguageUnsupportedChoice" => ("不支持的语言", "Unsupported language"),
        "settings.webLanguageUnsupported" => (
            "已保存的语言不受当前 Rune 支持。选择内置语言。",
            "The saved language is not supported by Rune. Choose a built-in language.",
        ),
        "settings.webLanguageReadFailed" => (
            "无法读取语言。请刷新；如果登录已变化，请重新加载页面。",
            "Could not read language. Refresh, or reload the page if your login changed.",
        ),
        "settings.webLanguageWriteFailed" => (
            "未确认语言已保存。请刷新后重试。",
            "Language save was not confirmed. Refresh before trying again.",
        ),
        "settings.webLanguageRefresh" => ("刷新语言", "Refresh language"),
        "settings.editorSoftWrap" => ("自动换行", "Soft Wrap"),
        "settings.editorSoftWrapHint" => (
            "在 SQL 编辑器中自动换行，不改动 SQL 文本。",
            "Wrap long lines in the SQL editor without changing the SQL text.",
        ),
        "settings.extensions.title" => ("扩展", "Extensions"),
        "settings.nativeAppearance.scope" => (
            "配色方案可选择浅色、深色或跟随系统。此版本使用内置主题。",
            "Choose Light, Dark, or System under Color scheme. This build uses the built-in theme pack.",
        ),
        "settings.nativeCombinedRetention.both" => ("查询和工作流历史", "Query and workflow history"),
        "settings.nativeCombinedRetention.busy" => (
            "历史存储繁忙，请重新审核。",
            "A history store is busy. Review again.",
        ),
        "settings.nativeCombinedRetention.cancelAdmissionFailed" => (
            "未能结束上一次审核，未提交删除。请重试取消。",
            "Could not close the previous cleanup review. No deletion was submitted. Retry cancel.",
        ),
        "settings.nativeCombinedRetention.canceling" => ("正在取消审核…", "Canceling review…"),
        "settings.nativeCombinedRetention.committed" => ("已删除 {count} 条。", "Removed {count}."),
        "settings.nativeCombinedRetention.confirmAll" => (
            "永久删除已审核的全部本机历史：查询 {query} 条，工作流 {workflow} 条？两项可能只成功一项。数据库和工作流定义不受影响。",
            "Permanently delete all reviewed local history: {query} query entries and {workflow} workflow runs? The two stores may complete independently. Databases and workflow definitions are unchanged.",
        ),
        "settings.nativeCombinedRetention.confirmBefore" => (
            "永久删除 UTC {cutoff} 之前的本机历史：查询 {query} 条，工作流 {workflow} 条？两项可能只成功一项。数据库和工作流定义不受影响。",
            "Permanently delete local history older than UTC {cutoff}: {query} query entries and {workflow} workflow runs? The two stores may complete independently. Databases and workflow definitions are unchanged.",
        ),
        "settings.nativeCombinedRetention.days" => (
            "请输入 1 至 365 之间的整数天数。",
            "Enter a whole number of days from 1 to 365.",
        ),
        "settings.nativeCombinedRetention.delete" => ("删除已审核的历史", "Delete reviewed history"),
        "settings.nativeCombinedRetention.failed" => ("未完成清理。", "Cleanup failed."),
        "settings.nativeCombinedRetention.none" => (
            "查询和工作流历史中均无符合条件的记录。",
            "No query or workflow history matches this cleanup.",
        ),
        "settings.nativeCombinedRetention.notAttempted" => ("未尝试清理。", "Cleanup not attempted."),
        "settings.nativeCombinedRetention.removing" => ("正在清理已审核的历史…", "Removing reviewed history…"),
        "settings.nativeCombinedRetention.retryCancel" => ("重试取消", "Retry cancel"),
        "settings.nativeCombinedRetention.review" => ("审核清理范围", "Review cleanup"),
        "settings.nativeCombinedRetention.reviewing" => (
            "正在检查查询和工作流历史…",
            "Checking query and workflow history…",
        ),
        "settings.nativeCombinedRetention.scope" => (
            "仅清理本机查询和工作流历史。",
            "Local query and workflow history only.",
        ),
        "settings.nativeCombinedRetention.stale" => (
            "历史已更改，请重新审核。",
            "History changed. Review cleanup again.",
        ),
        "settings.nativeCombinedRetention.unavailable" => (
            "无法确认清理结果。请先查看当前历史记录。",
            "Could not confirm the cleanup result. Check the current history before trying again.",
        ),
        "settings.nativeEditorFont.bundled" => (
            "内置等宽字体（IBM Plex Mono）",
            "Bundled monospace (IBM Plex Mono)",
        ),
        "settings.nativeEditorFont.system" => (
            "系统等宽字体（不可用时使用内置字体）",
            "System monospace (bundled fallback)",
        ),
        "settings.nativeExecuteShortcut.hint" => (
            "Mod+R 只在当前 SQL 编辑器获得焦点时执行。Mac 上的 Mod 为 Command，其他系统为 Ctrl。",
            "Mod+R works only in the focused SQL editor. Mod is Command on macOS and Ctrl elsewhere.",
        ),
        "settings.nativeExecuteShortcut.label" => ("执行 SQL", "Execute SQL"),
        "settings.nativeFkPredictionSaveFailed" => (
            "未能保存外键预测设置。请查看当前选项后重试。",
            "Could not save foreign key prediction. Review the current setting and try again.",
        ),
        "settings.nativeFormatShortcut.hint" => (
            "输入组合键，按 Enter 保存，Esc 取消。清空后保存可恢复当前预设。",
            "Type a shortcut and press Enter to save, or Esc to cancel. Save an empty field to use the preset.",
        ),
        "settings.nativeFormatShortcut.invalid" => (
            "请输入有效的组合键（最多 64 字节）。原快捷键未更改。",
            "Enter a valid shortcut (up to 64 bytes). The previous binding was kept.",
        ),
        "settings.nativeInstalledLanguagePacksInvalid" => (
            "有已安装的语言包未通过验证，未显示清单。",
            "An installed language pack could not be verified. The inventory was not displayed.",
        ),
        "settings.nativeInstalledLanguagePacksReadOnly" => (
            "此 Rune 版本仅显示已验证的语言包，不支持启用、安装或卸载。",
            "This Rune build lists verified installed language packs only. Activation, installation and removal are unavailable.",
        ),
        "settings.nativeInstalledLanguagePacksUnreadable" => (
            "无法读取已安装语言包目录。",
            "Could not read the installed language packs directory.",
        ),
        "settings.nativeLanguagePackAlreadyInstalled" => (
            "此语言包已安装，没有覆盖原包。",
            "This language pack is already installed. It was not replaced.",
        ),
        "settings.nativeLanguagePackInstallFailed" => (
            "无法安装已审核的语言包。请重新选择文件。",
            "Could not install the reviewed language pack. Choose the file again.",
        ),
        "settings.nativeLanguagePackInstallReady" => ("安装已审核的语言包", "Install reviewed language pack"),
        "settings.nativeLanguagePackInstallScope" => (
            "安装后可预览翻译，不会切换应用语言。",
            "Installed translations can be previewed. Installing does not change the app language.",
        ),
        "settings.nativeLanguagePackInstallSuccess" => (
            "语言包已安装。应用语言未更改。",
            "Language pack installed. The app language did not change.",
        ),
        "settings.nativeLanguagePackPreview" => ("检查语言包 ZIP", "Inspect language pack ZIP"),
        "settings.nativeLanguagePackPreviewBad" => (
            "无法验证所选的语言包 ZIP。",
            "The selected language pack ZIP could not be verified.",
        ),
        "settings.nativeLanguagePackPreviewChecked" => ("已验证，未安装。", "Verified, not installed."),
        "settings.nativeLanguagePackPreviewWaiting" => ("等待选择文件…", "Waiting for the file chooser…"),
        "settings.nativeLanguagePackRemoveFailed" => (
            "无法移除语言包。请检查语言包目录是否可用后重试。",
            "Could not remove the language pack. Check that the language pack folder is available and try again.",
        ),
        "settings.nativeLanguagePackRemoveSettings" => (
            "无法读取或保存语言设置。",
            "The language preference could not be read or saved.",
        ),
        "settings.nativeLanguagePackRemoveStale" => (
            "语言包或当前语言已更改。请关闭此窗口并重新确认。",
            "The language pack or current language changed. Close this dialog and review the removal again.",
        ),
        "settings.nativeLanguageSample" => ("预览翻译", "Preview translations"),
        "settings.nativeLanguageSampleError" => (
            "无法读取此语言包的翻译。",
            "This language pack’s translations could not be read.",
        ),
        "settings.nativeLanguageSampleOnly" => (
            "仅预览，不更改界面语言。",
            "Preview only. The app language is unchanged.",
        ),
        "settings.nativeLogDirectoryOpenFailed" => (
            "无法打开当前日志目录。请重启应用后重试。",
            "Could not open the current log directory. Restart the app and try again.",
        ),
        "settings.nativeLogLevelSaveFailed" => (
            "无法保存日志级别，已保留原有设置。",
            "Could not save the log level. The previous setting was kept.",
        ),
        "settings.nativeLogPathSaveFailed" => (
            "无法保存日志目录，已保留原有设置。请选择现有且由当前用户拥有的文件夹。",
            "Could not save the log directory. The previous setting was kept. Choose an existing folder owned by the current user.",
        ),
        "settings.nativeLogRestartNote" => (
            "原生启动诊断输出到控制台和日志文件。级别与路径变更在重启后生效；有效的 RUST_LOG 会覆盖级别设置。",
            "Native startup diagnostics go to the console and log file. Restart to apply level and path changes. A valid RUST_LOG overrides the level setting.",
        ),
        "settings.nativeLogSettingsUnavailable" => (
            "无法验证已保存的日志设置，日志级别暂不可修改。启动诊断仍输出到控制台。",
            "Saved logging settings could not be verified. The log level cannot be changed here. Startup diagnostics still go to the console.",
        ),
        "settings.nativeMcpClientInventoryInvalid" => (
            "已保存的 MCP 客户端配置无效，未显示清单。",
            "Saved MCP client configurations are invalid. The inventory was not displayed.",
        ),
        "settings.nativeMcpClientInventoryUnreadable" => (
            "无法读取已保存的 MCP 客户端配置。",
            "Could not read saved MCP client configurations.",
        ),
        "settings.nativeMcpClientInventoryUnsupported" => (
            "此宿主不支持读取已保存的 MCP 客户端配置。",
            "This host cannot read saved MCP client configurations.",
        ),
        "settings.nativeMcpClientPartialInventory" => (
            "部分 MCP 配置无法编辑。为保护已保存的配置，当前仅显示服务名称。请检查配置后刷新。",
            "Some MCP configurations cannot be edited. Only server names are shown to protect your saved settings. Check the configuration and refresh.",
        ),
        "settings.nativeMcpClientReadOnly" => (
            "此 Rune 构建只能查看已保存的 MCP 客户端配置，不能编辑或连接服务器。",
            "This Rune build can only display saved MCP client configurations. Editing and connecting are unavailable.",
        ),
        "settings.nativeMcpConsent" => (
            "默认禁止启动。请为已初始化的默认本地配置显式启用；禁用后，新会话无法启动。已在运行的会话请在客户端关闭。",
            "Launch is disabled by default. Enable it explicitly for the initialized default local profile. Disabling stops new launches; close existing sessions in the client.",
        ),
        "settings.nativeMcpDisable" => ("禁止本地启动", "Block local launch"),
        "settings.nativeMcpDisabled" => ("启动权限：禁用", "Launch permission: disabled"),
        "settings.nativeMcpEnable" => ("允许本地启动", "Allow local launch"),
        "settings.nativeMcpEnabled" => ("启动权限：启用", "Launch permission: enabled"),
        "settings.nativeMcpInvalid" => (
            "启动权限文件无效，禁止启动。",
            "Invalid launch permission file. Launch remains blocked.",
        ),
        "settings.nativeMcpLaunch" => (
            "在本地 MCP 客户端中配置以下启动命令。打开设置不会启动服务器。",
            "Configure this launch command in your local MCP client. Opening Settings does not start a server.",
        ),
        "settings.nativeMcpProfileUnavailable" => (
            "此配置不可用。仅已初始化的默认本地配置支持修改启动权限。",
            "Permission unavailable. An initialized default local profile is required.",
        ),
        "settings.nativeMcpRefresh" => ("刷新权限状态", "Refresh permission"),
        "settings.nativeMcpSaveFailed" => (
            "未能确认保存。请查看当前状态后重试。",
            "Could not confirm the change. Review the current status before retrying.",
        ),
        "settings.nativeMcpSaved" => ("启动权限已保存。", "Launch permission saved."),
        "settings.nativeMcpScope" => (
            "此模式仅公开宿主能力说明，不读取连接或查询历史，不执行 SQL，也不监听网络端口。",
            "This mode only exposes host capabilities. It does not read connections or query history, execute SQL, or listen on a network port.",
        ),
        "settings.nativeMcpStdioFailed" => (
            "无法保存配置。请检查 ID、名称和命令；如配置已更改，请重新打开。",
            "Could not save. Check the ID, name and command. Reopen the editor if the configuration changed.",
        ),
        "settings.nativeMcpStdioScope" => (
            "可保存停用的 stdio 配置或修改已保存配置的名称。此版本不启动客户端。",
            "Save disabled stdio configurations or rename existing ones. This build does not start clients.",
        ),
        "settings.nativeMcpStdioUnavailable" => (
            "无法编辑此配置。只能修改有效 stdio 配置的名称。",
            "This configuration could not be opened. Only saved stdio configurations can be renamed.",
        ),
        "settings.nativeMcpUnavailable" => (
            "此宿主不支持 Native MCP stdio 启动。",
            "This host does not support Native MCP stdio launch.",
        ),
        "settings.nativeQueryRetention.busy" => (
            "查询历史存储繁忙，请稍后重新审核。",
            "Query history is busy. Review again.",
        ),
        "settings.nativeQueryRetention.cancelAdmissionFailed" => (
            "未能结束上一次查询历史审核，未提交删除。请重试取消。",
            "Could not close the previous query history review. No deletion was submitted. Retry cancel.",
        ),
        "settings.nativeQueryRetention.canceling" => ("正在取消审核…", "Canceling review…"),
        "settings.nativeQueryRetention.confirmAll" => (
            "永久删除已审核的全部 {count} 条本机查询历史？这不会影响工作流历史或数据库。",
            "Permanently delete all {count} reviewed local query history entries? Workflow history and databases are not changed.",
        ),
        "settings.nativeQueryRetention.confirmBefore" => (
            "永久删除 UTC {cutoff} 之前的 {count} 条本机查询历史？这不会影响工作流历史或数据库。",
            "Permanently delete {count} local query history entries older than UTC {cutoff}? Workflow history and databases are not changed.",
        ),
        "settings.nativeQueryRetention.days" => (
            "请输入 1 至 365 之间的整数天数。",
            "Enter a whole number of days from 1 to 365.",
        ),
        "settings.nativeQueryRetention.delete" => ("删除查询历史", "Delete query history"),
        "settings.nativeQueryRetention.none" => (
            "没有符合条件的查询历史。",
            "No query history matches this cleanup.",
        ),
        "settings.nativeQueryRetention.removing" => ("正在清理本机查询历史…", "Removing local query history…"),
        "settings.nativeQueryRetention.retryCancel" => ("重试取消", "Retry cancel"),
        "settings.nativeQueryRetention.review" => ("审核清理范围", "Review cleanup"),
        "settings.nativeQueryRetention.reviewing" => ("正在检查本机查询历史…", "Checking local query history…"),
        "settings.nativeQueryRetention.scope" => ("仅清理本机查询历史。", "Local query history only."),
        "settings.nativeQueryRetention.stale" => (
            "查询历史已更改，未按旧审核清理。请重新审核。",
            "Query history changed. Review cleanup again.",
        ),
        "settings.nativeQueryRetention.unavailable" => (
            "无法清理本机查询历史。",
            "Could not clean up local query history.",
        ),
        "settings.nativeRetention.cleared" => (
            "已清除本机工作流运行记录。",
            "Local workflow run history cleared.",
        ),
        "settings.nativeRetention.confirm" => (
            "永久清理 UTC {cutoff} 之前的本机工作流运行记录？将保留该时刻及之后的记录。查询历史与工作流定义不会更改。",
            "Permanently delete local workflow runs older than {cutoff} (UTC)? Runs at or after the cutoff stay. Query history and workflow definitions are not changed.",
        ),
        "settings.nativeRetention.confirmAll" => (
            "永久删除确认时的所有本机工作流运行记录，包括最近的记录？此操作无法撤销，查询历史与工作流定义不会更改。",
            "Permanently delete all local workflow runs present when you confirm, including recent runs? This cannot be undone. Query history and workflow definitions are not changed.",
        ),
        "settings.nativeRetention.dayRange" => (
            "请输入 1 至 365 之间的整数天数。",
            "Enter a whole number of days from 1 to 365.",
        ),
        "settings.nativeRetention.delete" => ("删除较早的记录", "Delete older runs"),
        "settings.nativeRetention.scope" => (
            "仅清理本机工作流运行记录。",
            "Local workflow run history only.",
        ),
        "settings.nativeRetention.unavailable" => (
            "此版本暂不支持本机工作流历史清理。",
            "Local workflow history cleanup is not available here.",
        ),
        "settings.nativeSnippet.busy" => (
            "片段存储繁忙，请重试。",
            "The snippet store is busy. Try again.",
        ),
        "settings.nativeSnippet.editStale" => (
            "此片段在编辑期间已更改。请取消后重新打开。",
            "This snippet changed while you were editing. Cancel and reopen it.",
        ),
        "settings.nativeSnippet.invalid" => (
            "片段或片段存储内容无效。请检查名称是否为空或已存在，以及片段文件是否有效。",
            "Invalid snippet or snippet store. Check for a missing or duplicate name, or an invalid snippet file.",
        ),
        "settings.nativeSnippet.name" => ("片段名称", "Snippet name"),
        "settings.nativeSnippet.refresh" => ("刷新片段列表", "Refresh snippets"),
        "settings.nativeSnippet.refreshRequired" => (
            "此片段已更改。请刷新列表并重新查看当前片段。刷新不会覆盖草稿。",
            "This snippet changed. Refresh the list and review the current snippet. Refreshing keeps your draft.",
        ),
        "settings.nativeSnippet.resizeTemplate" => ("调整 SQL 模板高度", "Resize SQL template"),
        "settings.nativeSnippet.tooLarge" => (
            "片段内容或列表过大。",
            "The snippet or the snippet list is too large.",
        ),
        "settings.webEditorLoading" => ("正在读取服务器编辑器设置…", "Loading saved editor preferences…"),
        "settings.webEditorSaving" => ("正在保存，等待服务器确认…", "Saving, waiting for confirmation…"),
        "settings.webEditorReadFailed" => ("无法确认编辑器设置。请刷新。", "Editor preferences could not be confirmed. Refresh to continue."),
        "settings.webEditorWriteFailed" => ("保存结果未确认。请刷新后再修改。", "The save was not confirmed. Refresh before making another change."),
        "settings.webEditorConfirmed" => ("服务器已确认编辑器设置。", "Editor preferences confirmed by the server."),
        "settings.webEditorUnknown" => ("不支持的已保存值", "Unsupported saved value"),
        "settings.webEditorUnconfirmed" => ("未确认", "Not confirmed"),
        "settings.webEditorUnknownHint" => ("不支持的已保存值只用于读取；编辑器暂用默认显示。选择受支持的值才会修改保存内容。", "Unsupported saved values are preserved. The editor uses a local fallback until you choose a supported value."),
        "settings.webEditorRelease" => ("松开后保存。按 Esc 可取消。", "Release to save. Escape cancels."),
        "settings.webEditorRefresh" => ("刷新编辑器设置", "Refresh editor preferences"),
        "settings.webEditorReload" => ("登录已更改。请重新打开页面。", "The signed-in login changed. Reopen the page."),
        "settings.nativeSnippet.remoteInvalid" => (
            "服务器未接受片段。请检查前缀、模板和现有列表。",
            "The server did not accept the snippet. Check its prefix, template and saved list.",
        ),
        "settings.nativeSnippet.remoteUnavailable" => (
            "无法确认服务器保存的片段。请刷新，或登录后重新打开。",
            "Saved server snippets could not be confirmed. Refresh, or sign in and reopen.",
        ),
        "settings.nativeSnippet.unavailable" => (
            "无法访问本机片段存储。",
            "The local snippet store is unavailable.",
        ),
        "settings.nativeTunnels.agentUnavailable" => (
            "无法编辑此隧道。仅支持无已存凭据的单跳 SSH Agent 配置。",
            "This tunnel could not be opened. Editing requires single-hop SSH agent authentication with no stored credentials.",
        ),
        "settings.nativeTunnels.clearPassphrase" => ("移除已保存的私钥密码", "Remove saved key passphrase"),
        "settings.nativeTunnels.clearPassword" => ("移除已保存的密码", "Remove saved password"),
        "settings.nativeTunnels.clearToken" => ("清除已保存的令牌", "Clear saved token"),
        "settings.nativeTunnels.clearingPassword" => (
            "保存时会移除已保存的密码，除非输入新密码。",
            "Saving will remove the saved password unless you enter a new one.",
        ),
        "settings.nativeTunnels.createSsh" => ("新建 SSH 隧道", "Add SSH tunnel"),
        "settings.nativeTunnels.createWebSocket" => ("新建 WebSocket 隧道", "Add WebSocket tunnel"),
        "settings.nativeTunnels.deleteChanged" => (
            "隧道或引用已更改，请重新打开确认。",
            "The tunnel or its references changed. Reopen the confirmation.",
        ),
        "settings.nativeTunnels.deleteUnavailable" => (
            "无法核实隧道引用，请关闭并重新打开确认。",
            "Tunnel references could not be verified. Close and reopen the confirmation.",
        ),
        "settings.nativeTunnels.keepPassphrase" => ("保留已保存的私钥密码", "Keep saved key passphrase"),
        "settings.nativeTunnels.keepPassword" => ("保留已保存的密码", "Keep saved password"),
        "settings.nativeTunnels.keepToken" => ("保留已保存的令牌", "Keep saved token"),
        "settings.nativeTunnels.keyUnavailable" => (
            "无法安全保存代理密码。请恢复原加密密钥或检查系统钥匙串。",
            "Could not securely save the proxy password. Restore the original key or check the system keychain.",
        ),
        "settings.nativeTunnels.loadFailed" => (
            "无法加载本机保存的隧道定义。未更改已保存内容。",
            "Could not load the saved tunnel definitions. Nothing was changed.",
        ),
        "settings.nativeTunnels.probeChanged" => (
            "隧道已更改，请重新打开测试。",
            "The tunnel changed. Reopen the test.",
        ),
        "settings.nativeTunnels.probeConnection" => (
            "无法连接 SSH 跳板机或完成身份验证。",
            "Could not connect to or authenticate with the SSH bastion.",
        ),
        "settings.nativeTunnels.probeCredential" => (
            "无法读取已保存的 SSH 凭据。",
            "The saved SSH credentials could not be read.",
        ),
        "settings.nativeTunnels.probeTimeout" => ("SSH 隧道测试超时。", "The SSH tunnel test timed out."),
        "settings.nativeTunnels.probeTrustStore" => (
            "无法读取或更新 SSH 主机密钥。",
            "The SSH host keys could not be read or updated.",
        ),
        "settings.nativeTunnels.proxyProbeConnection" => (
            "HTTP 代理拒绝了 CONNECT，或无法建立连接。",
            "The HTTP proxy rejected CONNECT or could not be reached.",
        ),
        "settings.nativeTunnels.proxyProbeCredential" => (
            "无法读取已保存的 HTTP 代理凭据。",
            "The saved HTTP proxy credentials could not be read.",
        ),
        "settings.nativeTunnels.proxyProbeTimeout" => (
            "HTTP CONNECT 测试超时。",
            "The HTTP CONNECT test timed out.",
        ),
        "settings.nativeTunnels.relayEditCredential" => (
            "无法使用已保存的令牌。更改中继地址时，请重新输入或清除令牌。",
            "The saved token cannot be used. When changing the relay URL, enter the token again or clear it.",
        ),
        "settings.nativeTunnels.relayProbeConnection" => (
            "WebSocket 中继拒绝了连接或无法访问。",
            "The WebSocket relay rejected the connection or could not be reached.",
        ),
        "settings.nativeTunnels.relayProbeCredential" => (
            "无法读取已保存的中继凭据。",
            "The saved relay credentials could not be read.",
        ),
        "settings.nativeTunnels.relayProbeTimeout" => (
            "WebSocket 中继测试超时。",
            "The WebSocket relay test timed out.",
        ),
        "settings.nativeTunnels.savedPassword" => (
            "留空会保留已保存的密码。",
            "Leave the password blank to keep the saved password.",
        ),
        "settings.nativeTunnels.scope" => (
            "可新建和编辑 HTTP 代理。其他类型只读；不支持测试或绑定连接。",
            "Create or edit HTTP proxies. Other types are read-only. Testing and connection binding are unavailable.",
        ),
        "settings.nativeTunnels.sshScope" => (
            "可编辑 HTTP 代理、SSH 和 WebSocket 隧道。",
            "Edit HTTP proxies, SSH and WebSocket tunnels.",
        ),
        "settings.nativeTunnels.timeout" => (
            "超时必须是大于零的秒数。",
            "Enter a positive timeout in seconds.",
        ),
        "settings.startupDiagnosticBudget" => (
            "仅记录预设启动阶段，不含 SQL、凭据、连接数据、路径或控制台输出。最多保留 16 个文件，每个不超过 4 KiB；达到上限后停止写入，不覆盖旧文件。",
            "Records only fixed startup stages, not SQL, credentials, connection data, paths, or console output. Up to 16 files, at most 4 KiB each. At the limit, recording stops without replacing old files.",
        ),
        "settings.startupDiagnosticBusy" => (
            "启动诊断设置正被使用。请重新检查。",
            "The startup diagnostic preference is busy. Check again.",
        ),
        "settings.startupDiagnosticCheckAgain" => ("重新检查", "Check again"),
        "settings.startupDiagnosticDefaultOff" => (
            "默认关闭。尚未保存偏好。",
            "Off by default. No preference has been saved.",
        ),
        "settings.startupDiagnosticEffects" => (
            "此设置从下次符合条件的 Linux 桌面启动起生效（默认配置、无启动参数）。关闭不会删除现有文件。",
            "Applies from the next eligible Linux desktop launch (default profile, no launch arguments). Turning it off keeps existing files.",
        ),
        "settings.startupDiagnosticFiles" => ("启动诊断文件", "Startup diagnostic files"),
        "settings.startupDiagnosticOff" => (
            "下次符合条件的启动：关闭。",
            "Off for future eligible launches.",
        ),
        "settings.startupDiagnosticOn" => (
            "下次符合条件的启动：开启。",
            "On for future eligible launches.",
        ),
        "settings.startupDiagnosticReadOnlyOff" => (
            "关闭。当前无法更改。",
            "Off. This preference cannot be changed here.",
        ),
        "settings.startupDiagnosticReadOnlyOn" => (
            "开启。当前无法在此关闭。",
            "On. This preference cannot be turned off here.",
        ),
        "settings.startupDiagnosticSaved" => (
            "已保存偏好。未更改现有诊断文件。",
            "Preference saved. Existing diagnostic files were not changed.",
        ),
        "settings.startupDiagnosticStale" => (
            "保存前偏好已发生变化，本次未保存。请核对当前状态后再操作。",
            "The preference changed before this action and was not overwritten. Review the current state before trying again.",
        ),
        "settings.startupDiagnosticUnavailable" => (
            "当前无法验证启动诊断设置是否开启。",
            "Could not verify whether startup diagnostic files are enabled.",
        ),
        "settings.startupDiagnosticUncertain" => (
            "设置可能已更改，但无法确认是否持久保存。请重新检查。",
            "The preference may have changed, but durable storage could not be confirmed. Check again.",
        ),
        "settings.startupDiagnosticUnchanged" => ("偏好未更改。", "Preference unchanged."),
        _ => return None,
    })
}
