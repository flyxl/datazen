# Rune E2E 覆盖矩阵（逐 spec）

口径见 [e2e-parity.md](e2e-parity.md)。状态来自 2026-12-25 的逐领域审计：`full` 行为等价、`partial` 主体覆盖但有具体缺口、`none` 无对应覆盖、`not-applicable` Tauri 机制或产品刻意差异、`needs-fixture` 需真实 PG/MySQL/Redis/Mongo 或打包应用。「主要缺口」为审计原文的截断摘要。审计后已对 39 条漂移用例做过最小对齐（见 e2e-parity.md 的「红灯清理」），矩阵状态仍是审计时点，未按修复后逐条重算。

## 01 连接与连接表单

| spec | 状态 | 主要缺口 |
| --- | --- | --- |
| `connection-window.ts` | partial | 缺口：①it01「连接窗口应显示工具栏」——`navigator-refresh` 从未被任何 Rune 用例断言（`navigator_toolbar.rs::REFRESH_KEY` 存在）；②it10「索引标签应显示索引列表」——只断 |
| `connection-empty-state.ts` | partial | 缺口：①EMPTY-001「有连接但未选中时应显示动态摘要落地页」——只断言 `connections-home-title`/`connections-home-subtitle` **存在**，没有断言 `connWin.home.se |
| `connection-search-group.ts` | partial | 缺口：①it04「搜索框应能输入并清空」——Rune 只通过 `cmd+A`+`Backspace` 清空来间接验证，没有断言输入框的回显值与清空后为空串（可用 accessibility `value` 断言）；②it05「暂时隐藏数据库 |
| `connection-validation.ts` | partial | 缺口：①it04「空密码连接应成功或给出认证错误，不崩溃」——无对应用例（PostgreSQL 空密码场景默认 fixture 不可得）；②it05「高级设置切换分组后测试连接应成功且不出现 cyclic JSON 错误」——Rune 覆盖 |
| `connection-edge-cases.ts` | partial | 缺口：①it01「快速连续新建/删除连接不应导致崩溃」——没有任何「连续 3 次新建 + 3 次删除，列表逐次正确」的用例；②it02「编辑连接后名称应在列表中更新」——持久化断言有（`edit_journey` 断言 store 内容）， |
| `connection-zero-state.ts` | partial | 缺口：①ZERO-002「空状态展示无连接文案与新建/导入入口」——三个入口都断言了，但**没有任何文案断言**（`main.noConnections`/`emptyNoConnectionsHint`）；②ZERO-006「删除最后一个 |
| `connection-home-connecting.ts` | full | — |
| `connection-home-retry.ts` | full | — |
| `new-connection.ts` | partial | 缺口：it09「展开高级设置应显示 SSL、分组和 SSH 选项」**——Native 只能在**编辑态**看到 SSL/颜色/分组/只读（`connection_editor.py::test_saved_advanced_options |
| `edit-delete-connection.ts` | partial | 缺口：①it04「duplicating a connection creates a copy with different id」——**none**：Native 有 `duplicate-connection` 菜单项（`views |
| `connection-sharing-dark.ts` | partial | 缺口：①错误密码的**文案**没有断言（Tauri 断言含「解密失败」，Rune 只断言结果框存在）；②Tauri 在 700x560（`innerWidth<960`）下断言对话框四边都在视口内，Rune 这条用 `960x640`，** |
| `connection-open-without-database.ts` | needs-fixture | 四条都要求「PostgreSQL profile 不带 `database` 也能 connect / 落到服务端默认库 / 重复 connect 仍可用 / `connect_dedicated` 同样接受缺省」。Rune 默认套件只有 |
| `file-connection-fields-theme.ts` | not-applicable | it01–it05 是**静态源码断言**（读 `FileConnectionFields.tsx` / `themes.css` / `tailwind.config.ts`，正则查 `neutral-300 |
| `r05-connection-editor-dark.ts` | partial | 缺口：①「`new-conn-name` 打开即聚焦」——Native 对话框打开聚焦**关闭按钮**（`ui/dialog.rs`，`web_focus()` 未开启），机制差异；②「640x480 下 dialog 仍居中、内部无控件越 |
| `r08-connection-delete-dark.ts` | partial | 缺口：①Tauri 在 **640x480** 下断言确认框四边都在视口内、Rune 只有 960x640/1440x900；②Tauri 断言按钮文案恰为 `['取消','确认']`，Rune 的 zh 配对只断言了标题；③Tauri 断 |
## 02 导航与菜单

| spec | 状态 | 主要缺口 |
| --- | --- | --- |
| `connection-navigator-aria-tree.ts` | none | 全部 10 条无断言：唯一 `role=tree` 容器 / 行 `treeitem` + `aria-level` 不跳级 / 表头 level 1 / 连接→库→分类逐级 +1 / 虚拟化窗口漂移 / 最近分区与分组表头与库行 `ari |
| `connection-navigator-expansion.ts` | none | ① `第一次打开最近连接时不会展开其他分组的连接`：未断言「点击/双击 `conn-open-*` 后活动行 `expanded=true`、其他连接行无 `aria-expanded`」；② `从一个分组切换到另一个连接时始终只保留一个展 |
| `navigator-context-menu.ts` | partial | 见下方逐 it 表（full 4 / partial 9 / none 5 / n-a 6 / needs-fixture 1） |
| `navigator-drop-database-light.ts` | partial | 已覆盖：只读 profile 无 `Drop Database`、15 项菜单顺序与 `Drop Database` 末位、700×560 内不越界、确认框 key/消息含库名/居中、Escape 关闭并回焦到 `tree-db-*`、权限 |
| `navigator-drop-relation-light.ts` | partial | 已覆盖：只读无 `Drop` 且保留 `Open Table`、`Drop` 末位与菜单不出视口、确认框与 Escape 回焦、权限拒绝、table/view/materialized view 删除后树行消失。缺：① `REACT_TAB |
| `navigator-drop-schema-light.ts` | partial | 已覆盖：只读无 `Drop Schema`（保留非破坏项）、11 项菜单顺序、视口内、确认框消息含 schema、Escape 回焦、权限拒绝、success schema 消失。缺：① 按钮标签 `Cancel`/`Drop Schema |
| `navigator-table-export-dark.ts` | partial | 已覆盖：菜单里 `Export Data` 唯一项、对话框标题/描述、列复选框存在且不含 `only_decoy`、Escape 回焦表行、picker 取消回表单、扩展名不匹配报错并回焦、成功状态与 CSV 字节（`id,customer |
| `drag-drop-groups.ts` | partial | 见下方逐 it 表（full 3 / partial 3 / none 2 / n-a 3） |
| `conn-ctx-menu-submenus.ts` | partial | 见下方逐 it 表（full 3 / partial 6 / none 2 / n-a 2 / needs-fixture 3） |
| `context-menu-new-query-db.ts` | none | ① `right-click database B → New Query → panel shows database B`：Rune 有实现（db 菜单 `new-query` 会把 `query_database_targets[ta |
## 03 外壳 / 窗口 / i18n

| spec | 状态 | 主要缺口 |
| --- | --- | --- |
| `main-window.ts` | partial | 缺口：①「应显示连接搜索框」——Rune 只把 `navigator-filter-input` 当输入目标（`fill()`），从未断言它存在/位置/`main.searchPlaceholder` 文案；②「双击连接应在同一主窗口显示连 |
| `main-window-close.ts` | partial | 缺口：①it 断言「对话框在视口内、水平居中、cancel 在 confirm 左侧且同一行」——`running-close-dialog` 没有任何 rect 断言（同类几何断言只出现在 `app_data_archive`/`back |
| `window-operations.ts` | partial | 缺口：①TC-WIN-001「主窗口应只有一个」、TC-WIN-002「连接后不应创建新的 OS 窗口（单窗口模式）」——没有 `tree["windows"]` 断言；传 `desktop=desktop_backdrop(self.ro |
| `ui-window-ops.ts` | partial | 缺口：①TC-UI-001「连接后仍保持单一主 OS 窗口」——同 `window-operations`，未断言 `tree["windows"]`（需 `desktop=`）；②TC-UI-002「重复双击已连接项不应崩溃」——没有「连 |
| `update-reminder-r73-light.ts` | not-applicable | 理由：①该 it 的前置条件是 webdriver-only fixture `window.__DATAZEN_E2E_UPDATER_FIXTURE__`（`update-reminder-r73-light.ts:12-44`），Ru |
| `docs-online.ts` | partial | 6/7 条属 Tauri 机制，NA：①「openDocsWindow uses buildDocsUrl + openPath; no docs-singleton」、②「docsUrls.ts defines manual.html b |
| `path-ipc-hardening.ts` | partial | 缺口：PIH-004「Settings logging button wires open_known_dir(log)」与 PIH-005「Settings AI context button wires open_known_dir(c |
| `dialog-injection.ts` | not-applicable | 理由：四条 it 针对 Tauri webdriver-only 的 `test_inject_dialog_result` / `test_reset_dialog_queue`（`src-tauri/src/commands/dialo |
| `ui-extract-dialogs.ts` | partial | 缺口：①UIX-003「Dialog 关闭按钮的 aria-label 必须是本地化文案，不是硬编码的 "Close"」——**Native 侧正是该回归**：共享 `ui/dialog.rs:349` 的关闭 `IconButton.la |
| `client-parity.ts` | needs-fixture | 该 spec 全部走 `invokeBackend` + **seeded PostgreSQL**（`conn_e2e_pg`），默认套件无 PG。逐条：①「Safe Mode blocks UPDATE without WHERE」—— |
| `multi-database.ts` | needs-fixture | 缺口：①「无默认库连接后侧边栏应列出多个数据库节点」——Rune 侧只有 PG 的**编辑器库选择器**断言（`pg_editor_context`，且 profile 是 `default_database=False`），没有任何用例断 |
| `homepage-features.ts` | partial | 缺口：①HOME-RESTORE-001「恢复应打开选连接/选库窗口而不是直接报错」——没有任何「无连接/未选连接时打开 Restore」的用例；Native 有 `backup-db-empty` + `backup.selectConn |
| `i18n-menu.ts` | partial | 缺口：①I18N-002「main window should display Chinese UI」——Rune 只在 Settings 内断言中文，主窗首页 title/rail 中文没有任何断言；②I18N-003/I18N-005 |
| `i18n-10-locales.ts` | partial | 缺口：①I18N10-003「switching language should update main window UI text」——Rune 只断言 Settings 内标签切换与持久化，**没有**切完语言回到主窗断言首页标题/r |
| `system-locale.ts` | partial | 缺口：①SYS-003 用 `ja` 这种**未支持**值验证「原值持久且界面可用」——Rune 只验证了 `fr` 的读取不重写，没有重启后 `settings.json` 仍是 `ja` 的断言；②SYS-004「unsupported |
| `tester-session-fresh.ts` | not-applicable | 理由：这三条是 **WDIO 夹具/根因** 用例：`connectSeededPgInWorkspace` + `ensureSeededPgSessionFresh()` 在**带外**用 `save_connection` 改 `da |
| `app-data-backup.ts` | partial | 缺口：①ADB-006「excluded `*.tmp`」——夹具没有创建 `*.tmp`/`.import_staging` 条目，归档的 transient 过滤（`profile_archive/format.rs:166`）未被 E |
| `bugfix-admin-commands.ts` | needs-fixture | 缺口：①MySQL 组 6 条（建库后列出、USER_PRIVILEGES 行、刷新后仍列出、无默认库时列全部库、按显式 database 列表、drop database）——MySQL 侧只有 `tcp_metadata`/`tcp_s |
| `bugfix-verification.ts` | partial | 缺口：①FIX-001「Workflow 工作区中不应存在 ThemeToggle 按钮」——Rune 只断言 `workflow-workspace` 渲染与标题栏 `datazen-theme-toggle` 存在，没有断言工作区内不含 |
| `edge-cases.ts` | partial | 缺口：①TC-EDGE-001「超长连接名称应可保存并在列表中可见（截断亦可）」——Rune 只有**直接写 store** 的长名称夹具 + 卡片/标题栏几何/文案断言，没有「在新建对话框里输入超长名 → 保存 → 重启后列表可见」的闭环 |
## 04 查询执行与结果

| spec | 状态 | 主要缺口 |
| --- | --- | --- |
| `sql-query.ts` | partial | ① `Safe Mode 下查询结果不能进入编辑模式 (SQ-QR-SAFE)`：**无任何 Rune 用例**。缺：`settings.json` 默认 `safeMode:true` → `SELECT id, customer_nam |
| `sqlite.ts` | full | — |
| `query-history.ts` | partial | ① `QH-007: 插入 SQL 片段时保留现有查询结果`：partial。`query_history.test_legacy_query_library_switches_panels_without_losing_result` 只 |
| `query-history-global-dark.ts` | partial | ① 第 1 条 `opens the real home dialog in Dark at wide and narrow sizes, filters, cancels without writes and restores focus |
| `query-run-light-parity.ts` | full | — |
| `query-results-light-parity.ts` | partial | ① `sizes the automatic result pane to the active one-row and three-row result`：缺 React 的精确值——960x720 下 1 行 `query-result |
| `query-editor-light-parity.ts` | partial | ① 第 1 条 `captures editor, gutter and toolbar geometry for the shared … fixture`：full（`test_short_query_editor_fills_pane |
| `query-execution-ask-dark.ts` | full | — |
| `query-autocommit-light.ts` | full | — |
| `query-transaction-decisions-light.ts` | partial | `cancels or confirms unclosed work, then skips or rolls back an aborted transaction` → `test_postgresql_native_query_unc |
| `result-message-share.ts` | full | — |
| `query-artifact-export.ts` | partial | ① `exports the retained execution through the real Host dialog IPC and resets on the next run`：partial。已覆盖取消不落盘（`test_pu |
| `query-assets-fresh-process-light.ts` | full | — |
## 05 SQL 编辑器 / 图表 / 标签

| spec | 状态 | 主要缺口 |
| --- | --- | --- |
| `sql-editor-intelligence.ts` | partial | `SE-INT-001: 输入表名后应提供别名补全建议`：Rune 只断言 `c.customer_name` 这类**别名列**候选，从未断言「输入表名后再敲一个字母会出现别名建议」这一源；`SE-INT-050: WHERE 子句后应提 |
| `sql-editor-multicursor-gestures.ts` | none | 全部 8 条无断言：`SE-MC-001: 平台修饰键+点击应新增一个光标`、`SE-MC-002: Shift+点击不应新增光标（仍为扩展选区）`、`SE-MC-003: Alt+点击仍应新增光标（既有宿主手势回归）`、`SE-MC-01 |
| `sql-editor-productivity.ts` | partial | `SE-PROD-020`、`SE-PROD-021` 已等价覆盖（`test_editor_select_next_occurrence_uses_physical_mod_d_without_typing_or_running`：一次/ |
| `sql-editor-safety-params.ts` | partial | 缺口：`SE-SAFETY-031: Safe Mode 开启拦截 DELETE 无 WHERE（仅提示、绝不执行）`、`SE-SAFETY-032: … UPDATE 无 WHERE …`、`SE-SAFETY-033: … TRUNCA |
| `sql-editor-statement.ts` | partial | `SE-STMT-030: Cmd+Enter 应执行当前语句` 已覆盖（`test_native_sql_editor_keyword_completion_undo_preserves_caret_run` 末尾 `cmd+Enter` |
| `chart-expand.ts` | partial | 缺口：`切回表格视图后放大按钮不可见` —— Rune 只断言图表视图里 find/export 隐藏，从未断言回到表格后 `chart-toolbar-expand` 不存在 |
| `chart-views.ts` | partial | `TC-CHART-001/002: 应能切换图表类型（折线）`：查询结果图的类型切换无断言（只有 workflow 图里出现过 `chart-type-bar`，查询图恒为饼图）；`TC-CHART-002: 应能切换为饼图`：同上；`T |
| `execute-sql-file.ts` | needs-fixture | `SF-E01: executes a valid file end to end`、`SF-E02: a failing statement rejects` 是**原始 IPC 层**（`__TAURI_INTERNALS__.invo |
| `hotkeys.ts` | partial | `TC-HOTKEY-001: Cmd+N 或新建按钮应打开新建连接弹窗`：`test_new_query_shortcut_owns_only_the_connected_sql_context` 只在 `linux/win32` 断言 |
| `unified-tab-bar.ts` | partial | UTB-001–006 已覆盖（表 tab `tab-1`/查询 tab `tab-2` 文本、切换、关闭、`workspace-empty` + `conn-toolbar-new-query`、数据未变）；`关闭活动查询后回到原表，最后 |
| `journeys/query-edge-journey.ts` | partial | 单条 `完整 edge：取消长查询 → 恢复执行 → 新 Tab 隔离 → 切回结果仍保留`：取消长查询 + 同编辑器恢复执行已在 PG 下强覆盖（服务端确认语句提前结束、随后 `after_stop` 出结果）；新 tab 编辑器为空且不 |
| `journeys/query-fault-recovery-journey.ts` | needs-fixture | 单条 `执行→部分结果→取消→断线→替代 session→再次执行 后同一编辑器仍可用`：需要 `pg_terminate_backend` 杀掉正在跑标记语句的 backend，断言 `query-error-message` **且** |
| `journeys/query-recovery-journey.ts` | partial | 单条 `完整旅程：执行失败 → 复制错误 → 修正 SQL → 重新执行成功`：PG 下已强覆盖（`query-error-message-copy` 点击后 `Copied` 再回 `Copy`、错误面板消失、修正后真实结果）；SQLit |
| `journeys/query-result-chart-journey.ts` | partial | 单条 `完整旅程：执行查询 → 查看表格结果 → 切换图表 → 返回并打开导出`：表格→图表→表格→导出弹框四段均已覆盖（含 NULL vs 空串、导出取消）、`aria-pressed` 等价物为 tab 切换后的可见性断言。缺：执行前 |
| `journeys/query-toolbar-responsive-journey.ts` | partial | 单条 `完整旅程：缩窄窗口 → 工具栏保持纯图标且不溢出 → 执行/历史仍可用 → 恢复窗口`：图标化 + 不裁切 + 尾部动作可达已覆盖（760/720 宽下 `sql-find-open`、`query-library-favorite |
| `journeys/result-view-loss-journey.ts` | none | 单条 `切走标签页后语句继续执行到底，返回时结果恢复且不重新提交`：Rune 无任何「运行中切走 tab → 语句继续 → 返回恢复且未重投」断言（现有 tab 用例都在语句完成后切）。Rune 面板不卸载（状态常驻），因此 Tauri 的 |
| `journeys/editor-session-isolation-journey.ts` | partial | `临时会话状态与观察上下文按 tab 隔离，失败语句不移动上下文`：每 tab 独立数据库上下文 + 5 轮交错读已覆盖（`run_legacy_postgres_editor_database_isolation`），失败语句不移动上下文 |
| `journeys/query-row-limit-journey.ts` | partial | `QLIMIT-001: 默认 queryResultLimit 应为 1000`：**语义分叉** —— Rune 默认不写 `limitSelectResults`（开关默认 off），`queryMaxRows` 走 legacy 标 |
| `journeys/temporary-result-writeback-journey.ts` | needs-fixture | 单条 `单表结果允许编辑，切库后解除旧结果的写绑定`：PG fixture 下「单表 SELECT 结果可编辑 → 暂存 → 预览计划（指纹/SQL/参数）→ 确认写回 → 精确行值」已强覆盖（`test_postgresql_retain |
| `journeys/zero-state-query-journey.ts` | partial | 单条 `完整旅程：零连接空状态 → 取消建连 → 创建首个连接 → 查看连接 → 执行首条查询`：零连接空态 + 「取消建连回到空态」+ 连接前不出现 `home-quick-new-query` + 连上后查询出真实行，均已覆盖（各自独立 |
| `journeys/first-run-edge-journey.ts` | partial | 单条 `完整 edge：必填校验 → 连接失败 → 修正并保存 → 删除最后连接 → 返回空状态`：必填校验（`Host or address is required.`）、非法端口、不可达 loopback 失败已覆盖；缺：**修正端口后 |
## 06 数据表格核心

| spec | 状态 | 主要缺口 |
| --- | --- | --- |
| `table-data.ts` | partial | 已覆盖：`点击表名应加载数据并显示行 (TD-001)`、`应显示行数范围信息 (TD-001)`（`grid-page-range` = `n–m / total`）、`应显示分页导航 (TD-002)`、`点击下一页/上一页`（`gri |
| `table-filter.ts` | partial | 缺口：①`收起面板后摘要仍可见 (TF-006)` — 仅在 `--first-remove` 模式下断言 `filter-summary-toggle` 文本，默认模式无；②`空值 Apply 不得报加载失败且表仍可见 (TF-008)` |
| `table-edit.ts` | partial | 缺口：①**`手动事务应在事务结束时对外可见，并保留约束失败草稿直到回滚` 整条 0 覆盖**（native 有 `table-tx-controls`/`table-tx-begin`/`table-tx-commit`/`table-t |
| `table-dirty-cells.ts` | partial | 缺口：①`改 3 格后网格高亮与计数一致` — **逐单元高亮不可观测**：native 网格模型只有 `dirty_cells()` 计数（`data_grid/model.rs:1077`）与状态行 `… · N dirty`（`dat |
| `table-cell-selection.ts` | full | — |
| `table-clipboard.ts` | none | 九条几乎全部 0 覆盖：`行模式复制写出整行 TSV（DBR-02）`、`Cmd/Ctrl+D 将选中的已有行复制为新增草稿，主键不随行`、`有活动草稿时 Cmd/Ctrl+D 仍是复制该草稿`、`粘贴一格即进入待提交状态 (DB-03 A |
| `table-batch-ops.ts` | partial | 缺口：`TC-TABLE-014: 分页边界 — 第一页不应有上一页按钮` — Rune 只断言 `page-prev` **存在**（`table_data_empty_light.py`）与「在末页点 prev 回到 Page 1 / |
| `table-insert.ts` | none | 七条 0 覆盖：`TC-INS-001`（「+ 行」追加草稿行、`data-row-kind="draft"`、NEW 徽章、真实行集仍为 3）、`TC-INS-002`（未写列显示 DEFAULT、写入后显示值、双击可编辑、Escape |
| `table-data-layout-parity.ts` | partial | 缺口：①`renders the shared two-row SQLite fixture at the configured size` — 只有 960/1440 的 `data-grid-header` y；缺 **700×560* |
| `table-columns-layout-parity.ts` | partial | 缺口：①**`structure-view-summary` 的计数文本从未断言**（Tauri 断言 `4 fields / 2 primary keys / 1 unique indexes / 2 indexes / 0 foreig |
| `table-indexes-layout-parity.ts` | partial | 缺口：①只读门只断言 `idx-new-index` 不可见，**没有断言整个 `sub-tab-indexes` 页签消失**（Tauri 断言 `sub-tab-indexes` `isExisting() === false`）；②` |
| `table-foreign-keys-layout-parity.ts` | partial | 缺口：①summary 与空态的几何未断言（Tauri：summary y=173/h=40、表 y=213/h=68、空态 h=88）；②表头 y=213/h=33、数据行 y=247 未断言（Rune 只对拍 x/width）；③只读下 |
| `table-session-loss-recovery.ts` | needs-fixture | 该 spec 的核心链路**必须真实服务器**：admin 连接 `CREATE DATABASE` → `save_connection` → 建表插入 → 打开表 → `table-tx-begin` → 用 `pg_terminate |
## 07 表结构 / 索引 / 对象 / ER / 导入导出

| spec | 状态 | 主要缺口 |
| --- | --- | --- |
| `table-structure.ts` | partial | 缺口只剩「可写表上存在 `struct-edit-structure` 入口」这一句没有正向断言。③「编辑表结构应在结构子标签内打开并显示返回 (TS-006b)」：从未点 `struct-edit-structure`，未断言 `stru |
| `table-indexes.ts` | partial | ①「勾选列后应显示 SQL 预览 (IDX-003)」：只断言 `idx-sql-text` 存在 + 焦点在 `idx-col-toggle-id`，未断言预览文本含 `CREATE` 与索引名。②「新建索引对话框应预填可编辑名称 (ID |
| `table-fk-navigation.ts` | partial | ① TC-FK-001 single-column jump seeds a visible filter：Rune 只有**复合**键跳转（3 行父表只显示 `expected-parent`），没有单列键旅程，也没读筛选条件（Nativ |
| `table-quicklook-column-stats.ts` | partial | `e2e/rune/table_quick_look.py` 默认旅程覆盖详情与网格中键/快捷键 JSON Quick Look（完整 JSON、编辑草稿 Escape、焦点回退、无脏写）、Quick Look Save 暂存与提交独立读回（JSON 与长文本）、详情字段搜索/无匹配/清空、以及列头 Column Stats 聚合与 Escape 焦点回退；剩余「设值 → 设为当前时间」表达式子菜单在 native 未挂载（`temporal_edit.py` 覆盖日期/时间选择器暂存路径） |
| `value-presentation.ts` | partial | ① VP-002/VP-003：没有「真实时间列启用 ISO+UTC 后网格显示 `2024-01-02T03:04:05Z`，关闭后回到原始值」的渲染断言；Rune 只比较 raw 与 inherit 两种模式 cell 文本**不同** |
| `detail-panel.ts` | partial | ①「详情面板应在窗口右侧而不是表格内部 (DP-001)」：Rune 用 `detail-panel` 与 `data-grid-scroll` 的相邻几何断言，等价覆盖（更强）。②「点击行后展开详情面板应显示该行各字段 (DP-002)」 |
| `data-types.ts` | needs-fixture | ① PG 段 19 条（`SERIAL`/`SMALLINT`/`INTEGER`/`BIGINT`/`REAL`/`DOUBLE`/`NUMERIC`/`BOOLEAN`/`VARCHAR`/`TEXT`/`DATE`/`TIMESTAM |
| `schema-tree-completeness.ts` | partial | ① TC-TREE-006「执行 DDL 后刷新 Schema 树应反映变更」：**没有任何 Rune 用例点 `navigator-refresh`**（全仓 `grep navigator-refresh e2e/rune` 为空），也 |
| `object-browser.ts` | partial | ①「例程列表右键应打开 Web 菜单 (OBJ-003)」：从未在 `object-browser-item-0` 上 secondary-click 并断言 `object-browser-list-menu` 含 Refresh/Ope |
| `object-filter.ts` | partial | ① OPS-FILTER-003「保存后树只显示命中 include 的表」+ OPS-FILTER-005「清空 include 保存后树恢复」：**完全没有**——Rune 只核对 `connections.json` 里 `optio |
| `er-diagram.ts` | partial | ① ER-012「悬停表节点应强调其关联边、压暗无关节点」：没有任何 Rune 用例把指针 `move` 到 `er-title-*` 后断言节点 opacity 下降、关联边加粗、移开后恢复（Native 已实现 `views/er/in |
| `export-import.ts` | partial | ① EI-002/EI-002a/EI-002b：导出对话框的 format 下拉切到 JSON / SQL INSERT 后摘要应变化、摘要应含「Will export 4 rows × 3 columns, export as CSV」 |
| `truncate-table-dialog-parity.ts` | needs-fixture | ①「matches the Native 700x900 menu and dialog…」的 React↔Native 几何对齐在 Native 侧是基线本身（不需要复刻），但 `NATIVE_MENU_ENTRIES` 的 10 项顺序 |
| `journeys/table-pool-contention-journey.ts` | not-applicable | 唯一断言源是 Tauri 专属 IPC `runtime_observability_snapshot`（只注册在 `crates/datazen-desktop/src/platform/session_commands.rs`，`dat |
## 08 设置页

| spec | 状态 | 主要缺口 |
| --- | --- | --- |
| `settings.ts（`SS-001: should display theme toggle button` / `clicking theme button should show options` / `light theme should remove dark class` / `dark theme should add dark class` / `SS-002: system theme should work`）` | partial | 1) `theme-toggle-button` / `theme-option-light` / `-dark` / `-system` 是 React 头部下拉，native 外壳没有该控件（主题入口在 Settings→Appeara |
| `settings.ts（`SS-003: settings should persist theme changes` / `SS-004: settings should persist page size` / `SS-005: settings should persist query result limit` / `SS-006: settings should persist editor preferences`）` | full | — |
| `settings.ts（`TC-SET-003` 编辑器分区字体控件 / `TC-SET-004` 数据浏览分区分页限制 / `TC-SET-007` Prompt 入口 / `SS-CLN-001` 行为分区数据清理入口）` | full | — |
| `settings.ts（`SS-NAV-001: 设置侧栏应能进入行为 / 日志 / AI / MCP / 扩展分区`）` | full | — |
| `settings.ts（`menu:open-settings opens SettingsPage in main window` / `back button returns to main workspace shell` / `menu:open-settings with section opens target nav`）` | full | — |
| `settings.ts（`SS-EXT-001: Redis settings contribution persists and reloads in the registered driver form`）` | full | — |
| `settings.ts（`SS-MCP-CLIENT-001: MCP Client 保存并管理真实 stdio 服务`）` | none | 1) 建配置：`mcp-stdio-add`→`mcp-stdio-id`/`mcp-stdio-name`/`mcp-stdio-command`→`mcp-stdio-save`，落盘 `settings.json.mcpClientS |
| `settings.ts（`TC-SET-008: 语言切换应更新 UI 文本` / `TC-SET-009: 编辑器字体大小设置应持久化` / `TC-SET-010: 确认删除开关应持久化`）` | full | — |
| `settings-appearance-light.ts（`keeps the <mode> setting while menu options stay anchored, keyboard navigable, and cancellable` / `persists System and <mode> across a Tauri webview reload`）` | partial | 缺口； 5) `document.documentElement.classList` 与 `matchMedia` 断言是 DOM 机制 → not-applicable（Rune 用 `dark_system` + titlebar f |
| `settings-behavior-light.ts（`keeps the shared field order and persists four explicit changes`）` | full | — |
| `settings-data-browsing-light.ts（`saves real browsing preferences in <mode> and restores them after a WebView reload`）` | partial | 1) 未在一个旅程内断言该分区的 18 条标签（`Default Page Size`…`Workflow step result order`）与顺序； 2) `Row count mode = Automatic` 的触发器文案、`Es |
| `settings-data-cleanup-dark.ts（`clears query-only, workflow-only and combined scopes with cancellation, Escape, layout and focus checks`）` | partial | 缺口） |
| `settings-delete-confirmation-light.ts（`skips the delete prompt but keeps explicit commit confirmation`）` | full | — |
| `settings-editor-preferences-light.ts（`mounts the full preference stack in order and keeps controls inside both viewports` / `cancels menus without writes, saves each preference, and reads them after reload` / `edits all six shortcut rows and reads every custom binding after reload`）` | partial | 1) 无单一旅程断言 9 条标签（字号/字体/语法主题/引号策略/表前缀/FK 预测/预设/自定义/片段）的**相对顺序**与 `3 个 listbox + 2 个 switch + 1 个 slider` 的计数（Rune 分散在 dar |
| `settings-editor-snippets-light.ts（`creates, validates, edits, cancels, deletes and reloads a persisted snippet`）` | partial | 1) 前缀语法校验（`#snippet-prefix='42-invalid'` → 保留对话框 + `query.snippets.prefixInvalid`）**无法一比一迁移**：native 片段身份是 `name` + `sql |
| `settings-editor-completion-prefix-light.ts（`toggles prefix insertion, persists after reload, and leaves the SQLite fixture untouched`）` | full | — |
| `settings-language-pack.ts（`LP-000` 版本/更新块位置 / `LP-001` 安装评审 / `LP-002` 日本語 渲染 / `LP-003` 移除当前语言包回退英文）` | partial | 1) `LP-001` 的「选中不存在的 zip → 停在选择步 + `language-pack-install-error` + 不写包/设置」未覆盖（Rune 只覆盖重复安装报错）； 2) `LP-001` 的「取消原生选择器要清掉上 |
| `settings-logging-dark.ts（`keeps the Dark logging controls ordered, cancellable, and persistent after reload`）` | partial | 1) 标题重启提示：hover `settings-logging-title-hint-mark` → tooltip 文案 `日志配置变更需要重启应用生效`，Escape 关闭 —— **缺**； 2) `settings-log-pa |
| `settings-mcp-server-light.ts（`checks the write stage against isolated host settings` —— stdio 部分）` | not-applicable | Tauri 的 `mcp-stdio-toggle` 开关与 `mcp_get_status` 的 `{running, transport:'stdio'}` 在 native 宿主不渲染：`datazen-ui` 的 live 绑定固定 |
| `settings-mcp-server-light.ts（同一 it 的 HTTP/作用域/权限/工具部分）` | none | 1) 布局：`settings-content` 在 960x640 与 640x640 下 `scrollWidth<=clientWidth` 且纵向可滚（Rune 无断言）； 2) 初始态：`mcpServerEnabled=fals |
| `settings-prompts-dark.ts（`validates Cancel, multiline Unicode input, exact save and restart persistence`）` | partial | 1) 场景卡片数量（spec 要求恰 10 个 `settings.prompts.edit`）未断言； 2) `prompt_list({driverType:null})` 的 `source: 'user'` 语义 —— native |
| `settings-tunnels-light.ts（`validates, persists, probes, edits, and safely removes a referenced tunnel` / `creates and edits SSH Agent and WebSocket definitions in the shared settings editor`）` | partial | 1) 「选 SSH/WebSocket 类型」在共享 `tunnel-edit-kind` 下拉里完成（spec `selectTunnelKind`）：native 是每种类型独立创建按钮 + 类型只读文本（`tunnel-edit-ki |
| `settings-ai-context-light.ts（`keeps the full stack scrollable and persists only synthetic local settings in <mode>`）` | partial | 1) 全局指令：`ai-global-instructions` 填入 → `ai-context-save` → `ai/profiles.enc` 密文不含明文 → 重启输入框回显（**仅 Rust ignored 测试覆盖**，`e2 |
| `settings-ai-egress-light.ts（`runs the <stage> stage with the real Settings → AI parent flow`）` | partial | 1) 对话框**双向居中**（`x+width/2 === viewport/2` 且 `y+height/2 === viewport/2`，±1px）未断言：Rune 的 `layout()` 只断言四边在视口内； 2) 标题区域 `a |
| `settings-ai-profile-light.ts（`runs the <stage> stage against isolated encrypted settings`）` | partial | 1) 高危提示正文**逐字**断言（`You are about to allow full raw query result rows…`）缺：Rune 只断言 `ai-profile-high-risk-message` 高度>20（换 |
## 09 AI / MCP

| spec | 状态 | 主要缺口 |
| --- | --- | --- |
| `ai-ask-question.ts` | none | 缺口）。 3) `问题 UI 应渲染选项按钮和自定义输入框`：无 `question-block` / `question-option-db_type-pg` / `question-custom-input-db_type` 断言。 4 |
| `ai-code-block.ts` | partial | 1) `E2E-CB-01: renders inline code block for fenced SQL`：`ai_code_fullscreen` 只断言**全屏 overlay** 里的 `chat-bubble-content- |
| `ai-context-tables.ts` | none | 1) `CTX-T01: @ shows Tables and Files categories`：无 `context-picker` / `context-cat-tables` / `context-cat-files` 断言。 2) |
| `ai-context.ts` | not-applicable | 缺口）。 |
| `ai-features.ts` | needs-fixture | 1) `AI-001: 应能保存和读取 AI 配置`：行为（加密落盘 + 重启读回）已由 `ai_model_profile_dialog` 覆盖（`profiles.enc` 密文/RESTART 读回），但 `ai_get_config |
| `ai-grant-lifecycle-journey.ts` | not-applicable | 1) `grants the current editor session and rejects a foreign database`、2) `refuses a grant whose client instance does not |
| `ai-no-key-fallback.ts` | partial | 1) `TC-AI-007: 无 API Key 时 AI 面板应仍可打开并显示配置引导`：主体已覆盖——`workflow.py:1504-1508` 在无 profile 时 `tap conn-toolbar-ai` 后断言 `ai- |
| `ai-write-approval.ts` | partial | 唯一 it `opens from the real Tauri proposal event, traps keyboard focus, and respects read-only state` 已覆盖的部分：960x640 / 64 |
| `mcp-approval-dark.ts` | partial |  c) Tauri 还顺带验证了 `Mcp-Session-Id` 会话复用与 `mcpPermissionMode: 'safe_write'` 配置；Rune 用默认 `safeMode: true` 覆盖了等价安全语义（`ver |
| `sql-editor-ai-error.ts` | partial | 已覆盖：`SE-AI-ERR-001`（`query-error-message` 渲染，SQLite `query_error_retry` 直接覆盖，比 Tauri 更强——Tauri 需要 PG）；`SE-AI-ERR-010/011 |
## 10 数据同步 / 传输

| spec | 状态 | 主要缺口 |
| --- | --- | --- |
| `data-sync-edge-cases.ts` | partial | ① `DS-EDGE-001: 未选端点时下一步应禁用`：partial。`migration_windows.test_detached_sync_empty_selects_are_dismissible_without_selecti |
| `data-sync-pg-outcomes.ts` | needs-fixture | ① `applies the reviewed update and insert, then verifies PostgreSQL independently`：**full** → `test_postgres_formal_sync |
| `data-sync-prefill.ts` | partial | `数据同步从 A/B 打开时只在关闭旧子窗后更新源范围`：partial。已覆盖：单实例（重复请求只聚焦，`len([w for w in duplicate["windows"] if w["key"] == child]) == 1`） |
| `data-sync-real.ts` | needs-fixture | **not-applicable 14 条（无 Tauri IPC 面）**：`SYNC-REAL-002`/`007`/`010(legacy sync_table for PG read-only)`/`011(MySQL read-o |
| `data-sync-tuple-range.ts` | needs-fixture | `rejects partial tuple shapes before comparison and applies exact bounded rows`（两种库各 1 条）：**none**。Tauri 走 IPC：① `tupleR |
| `data-sync-unknown-outcome.ts` | partial | `[tester] ${databaseType} ${fault} requires a fresh review and never replays the old run`：partial。已覆盖（`migration_history |
| `data-sync-window.ts` | partial | ① `DSW-001: 应能通过 URL 打开数据同步窗口`：full（`migration_windows.test_detached_sync_refocuses…` 断言子窗 key/视口/无 rail/标题居中，`data_sync |
| `data-transfer-window.ts` | partial | ① `DTW-001: 应能通过 URL 打开数据传输窗口`：full（`migration_windows.test_detached_transfer_refocuses_the_same_child_and_reopens_after |
| `data-transfer-diverse-types.ts` | needs-fixture | ① `DT-LIM-001: 应通过弹窗显示当前版本限制说明`：partial（同 DTW-004：缺 `noFkIndexes` 等 4 条文案与顺序；标题与 `noViews` 已断言）。② `DT-COMP-001: 应迁移 ${TR |
| `data-transfer-failure-outcome.ts` | needs-fixture | `shows Not applied and keeps the target unchanged after a rejected write`：**行为 full** → `transfer_failure.test_detached_ |
| `data-transfer-job-window.ts` | needs-fixture | ① `DTJ-001: 成功结果不重跑，执行中关窗重开仍附着同一后台 Job`：needs-fixture，partial。已覆盖：终态报告只落一条 job/一条历史（`transfer.py:test_confirmed_sqlite_t |
| `data-transfer-layout-parity.ts` | needs-fixture | ① `matches the Native Rune endpoints geometry at 1000×720`：partial。Rune 已有：视口 `[1000,720]`、标题在视口水平居中 ±1、标题右缘不越过 actions、 |
| `data-transfer-mode-paths.ts` | needs-fixture | ① `DT-MODE-${pair}-data`（pg-pg / pg-mysql / mysql-pg 各 1 条）→ 应到达 Preview：needs-fixture，full（`tcp_transfer` 双向都到达 `data-t |
| `data-transfer-postgres-write-modes.ts` | needs-fixture | ① `TruncateInsert replaces target rows while preserving target-only defaults`：**full** → `test_detached_postgresql_trunc |
| `data-transfer-structure-objects.ts` | needs-fixture | ① `DT-OBJ-1: 结构预览按 表 → 二级索引 → 外键 发射，且 DDL 在目标库真正落库`：**none**。Tauri 断言：3 个 index DDL 块 + 1 个 FK 块（`data-transfer-ddl-prev |
| `data-transfer-type-mapping.ts` | needs-fixture | `DT-TYPE-001: 映射 VARCHAR(64)/DATETIME 应出现在 Preview CREATE TABLE`：**none**。Tauri 断言的链路：structure 模式 → target-default-coll |
| `journeys/data-sync-journey.ts` | needs-fixture | ① `PG 源下 MySQL 目标应标记 unsupportedPair`：**none**（同 DS-EDGE-004）。②/③ `完整旅程：校验 → 比较 → Review → 执行`（PG、MySQL 各 1 条）：partial。已 |
| `journeys/data-transfer-journey.ts` | needs-fixture | ① `Step 1: 预填源端并手动选择目标连接`：partial。Rune 覆盖「从数据库上下文打开传输」（`navigator_connection_menu.test_data_transfer_prefills_the_databa |
| `journeys/data-transfer-fk-order-journey.ts` | needs-fixture | ① `orders parent rows first and preserves child-only selection`：**none**。断言 `preview_data_transfer` 的 `writePlans` 顺序 `[ |
| `journeys/data-transfer-pg-mysql-journey.ts` | needs-fixture | Step 1–6 全部有等价：窗口打开/两端选择/setup data 模式（`test_postgresql_to_mysql_preserves_exact_reviewed_values` 的 steps 与 `test_postgr |
| `journeys/data-transfer-mysql-pg-journey.ts` | needs-fixture | Step 1–6 全部有等价：`run_reverse_exact` 断言 `Inserted 3 rows.`、PG 目标精确值含 `雪`、`sticky` 默认 `default-before`、public 命名空间 decoy 未被 |
| `journeys/data-transfer-structure-mapping-r3-portability.ts` | needs-fixture | 七条全部 **none**：`warns or blocks before DDL when PostgreSQL types narrow on MySQL`（lossy types/enum → preview 必须 blocked，目 |
| `journeys/data-transfer-structure-mapping-r3-structure.ts` | needs-fixture | 四条全部 **none**：`accepts the default target-native suggestion for PostgreSQL identity columns`、`preserves PG identity, PK, |
| `journeys/data-transfer-tuple-recordset-journey.ts` | needs-fixture | `transfers only the selected inclusive/exclusive composite key range`：**none**。Tauri 断言：`data-transfer-recordset-enable` |
| `journeys/data-transfer-type-mapping-journey.ts` | needs-fixture | `DT-TYPE-MYSQL-PG-001: TINYINT/JSON/DATETIME 应映射到 PG Preview DDL`：**none**。断言 `data-transfer-target-type-active` 默认含 `bo |
| `journeys/dataTransferTerminalParity.ts` | not-applicable | 只有 `captureDataTransferTerminalParity()`（`browser.execute` 抓 `data-transfer-window/result/job-verdict/…` 的 rect + 可选截图/J |
## 11 结构对比 / 备份恢复

| spec | 状态 | 主要缺口 |
| --- | --- | --- |
| `schema-diff-cross-dialect.ts` | needs-fixture | `SD-XPG-001: 跨方言对比应显示警告或差异`（跨方言提示/对象侧禁用，native 有 `schema-diff-cross-dialect-note`）；`SD-XPG-002: 计划应含 MySQL 类型映射（DATETIME |
| `schema-diff-dependency-order.ts` | needs-fixture | `SD-DAG-*-001: creates missing tables and deploys their FK in dependency order`（父表 CREATE 先于子表、FK 内联或独立 ALTER 的先后断言，再核对 |
| `schema-diff-diverse-types.ts` | needs-fixture | `SD-COMP-001: 对比应显示缺失列差异`（19 列宽表，detail 面板含 `missingOnTarget`）；`SD-COMP-002: 生成计划应含 ADD COLUMN 语句`；`SD-COMP-003: 部署后目标表应 |
| `schema-diff-empty-plan.ts` | full | — |
| `schema-diff-layout-parity.ts` | partial | `matches Native Rune geometry through rollback and regenerated commit at 900×640` 断言 root/chrome/stepper/content/navigat |
| `schema-diff-options-matrix.ts` | partial | `SD-OPT-001: 默认计划应跳过破坏性 DROP`：无对应断言（Rune 从未看到 `Skipped destructive operation` 警告，也从未断言「无 DROP/ALTER」）；`SD-OPT-002: allow |
| `schema-diff-safety.ts` | none | `SD-SAFE-001: NOT NULL 无默认值时计划不得伪造 0/空字符串默认值`（计划不得含 `DEFAULT 0/''/false`，且需出现 backfill/default/NOT NULL 说明）；`SD-SAFE-002 |
| `schema-diff-schema-selection.ts` | needs-fixture | `shows only the selected schema objects on each side of step two`：端点下拉标签带驱动类型（`Schema selection x (postgresql)`）、databas |
| `schema-diff-sqlite-rebuild.ts` | partial | `rebuilds an existing SQLite table and preserves rows`：**无覆盖**（TEXT→BLOB 类型变更触发表重建，需保留 `id=7/'kept'` 行且 `sqlite_master.s |
| `schema-diff-unified-planner-bug009-diagnostic.ts` | needs-fixture | `returns complete exact MySQL table dependencies and omits a self-edge`：直接调 `execute_driver_command('get_object_dependen |
| `schema-diff-unified-planner.ts` | needs-fixture | `SD-UNIFIED-postgresql-create`/`-mysql-create`：勾选 parent+child 表 + view/type/sequence/function/trigger 对象链 → 计划语句按 CREAT |
| `schema-diff-window.ts` | partial | 已覆盖：`SD-001`（窗打开、无主窗 home）、`SD-002`（步骤/`next`/plan 步骤文案，部分）、`SD-003`（未选表必填提示，见 selection-error 用例）、`SD-004`（限制说明弹窗 → `te |
| `journeys/schema-diff-journey.ts` | full | — |
| `journeys/schema-diff-mysql-pg-journey.ts` | needs-fixture | `Step 3: 对比结构并生成部署计划（验证零错误）`、`Step 4: 审阅部署并执行迁移`、`Step 5: 验证 PostgreSQL 目标端物理表结构、联合主键与复合索引`：PG 侧核对复合主键恰 2 列 `tenant_id/o |
| `journeys/schema-diff-pg-mysql-journey.ts` | needs-fixture | `Step 4: 生成跨方言部署计划并验证字段类型建议卡片与交互覆写`：`schema-diff-type-suggestions` 卡片含 `search_tag`，可把建议改成 `VARCHAR(128)` 并 Apply；`Step |
| `backup-database.ts` | needs-fixture | 12 个 `it` 全是 **PG `pg_dump`/`restore_sql_file` IPC**：`BACKUP-001`/`-002`（connect 返回 id、`list_databases` 含库名）、`-003`（含 `- |
| `backup-window.ts` | partial | 已覆盖：`BKU-001: URL 应打开备份窗口`（Rune 断言 `backup-window` + 750×520 + focused）、`BKU-006` 的取消/失败/成功三态（`test_detached_backup_canc |
| `restore-window.ts` | needs-fixture | `confirms its worker database and handles cancellation, failure, and overwrite`：开始按钮先 disabled；选连接+库后可用；确认框含 `valid.sql |
| `restore-reference-window.ts` | needs-fixture | 该 spec 默认 `describe.skip`，只在 `E2E_RESTORE_REFERENCE=1` 时跑，本身是「React 参照物」：文件取消、确认取消、SQL 失败（状态不含 completed、探测表不存在）、成功（mark |
| `ops-ddl-backup.ts` | needs-fixture | `连接菜单含「备份 / 还原 / 服务器状态 / 进程列表」`：Rune 只在 PG/MySQL fixture 下覆盖（`server_monitor.py` 的 `navigator-server-status`/`navigator- |
## 12 看板 / 工作流 / Wapp / 驱动

| spec | 状态 | 主要缺口 |
| --- | --- | --- |
| `data-dashboard-entry.ts` | partial | UJ-01 主体已覆盖（进入看板即 `dashboards-page`、选中板 `dashboard-selected-board*`、`dashboard-add-widget` 可见、空板无 tile、路由往返后仍是同一块板）；缺：①「 |
| `data-dashboard-boards.ts` | partial | 缺口）。**UJ-08 面板级暂停不可用**：Native 板头没有 pause 控件，`_expect_selected_dashboard_chrome` 显式断言 `dashboard-pause-toggle` 不存在——这是「能力 |
| `data-dashboard-layout.ts` | full | — |
| `data-dashboard-refresh.ts` | partial | UJ-07「全部刷新触发组件运行」已覆盖且更强：Rune 先用独立 `sqlite3` 连接改 `customers`，再点 `widget-refresh`，断言新值出现、旧值消失、`dashboards.json` 未变。缺：Tauri |
| `data-dashboard-resource-loss.ts` | partial | **需要 opt-in PostgreSQL fixture（macOS-only，本机 `initdb/pg_ctl/psql`）**。已覆盖：真实 PG 停服→点刷新→唯一 `widget-chart-notice-*` 替换图表且旧数 |
| `data-dashboard-sql-add.ts` | partial | UJ-03 已覆盖且更强：tile 出现、标题入 `dashboards.json`、SQL 落到 `workflows.json` 且含 `database: main`、结果为独立 SQLite 真实行（`fixture-ada 1` |
| `data-dashboard-widget-ux.ts` | partial | ①UJ-05「图表/表格视图切换」→ **not-applicable**：Native 看板 tile 只有柱状体（`widget-chart-{id}`）或捕获结果表（`dashboard-exact-workflow-table`）， |
| `data-dashboard-workflow-add.ts` | partial | UJ-10 已覆盖且更强：被看板引用的 workflow 删除被拒，错误文本同时包含 widget 标题与板名，`workflows.json`/`dashboards.json` 字节不变；无关 workflow 仍可删；重开后引用板仍显 |
| `workflow.ts` | partial | SW-01 已覆盖（真实保存/列表/确认删除/重启后无关定义保留）；SW-02 partial（结构化结果已断言 success/steps/status/sql，**未断言 `stepType`/`executionTimeMs`/`er |
| `workflow-window.ts` | partial | 已覆盖 16 条：导航入口/嵌入工作区/Workflows+执行记录侧栏/列表项/选中空态/结果 tab 打开/步骤子导航/步骤 DataTable/关闭回空态/历史 tab/重复点同一历史只开 1 个 tab/默认展示首个 step（倒序 |
| `workflow-results-dark.ts` | partial | ①「dependent chosen=95」partial：Rune 只有 `{{steps.s1.rows[0].label}}` 括号语法，**没有 `{{steps.s1.rows.0.person}}` 点号下标**；列几何（cho |
| `wapps.ts` | none | 13 条全部无 Rune 覆盖：J1-001 两步安装（路径复习/权限徽章/取消不装）、J1-002 `list_wapps enabled`、J2-001 导航列出页面并开 tab、J2-002 桥握手 + 持久化探针、J2-003 st |
| `ops-pin.ts` | partial | OPS-PIN-002/003/004 已覆盖且更强：Pin 后 `connections[i].pinned=true`、`group` 不变、连接列表 id 顺序不变（不重排持久数组），重开后置顶区 `nav-tree-section- |
| `ops-process-server.ts` | needs-fixture | **全部需要 opt-in `--postgres-config`（并需超级用户做 kill/授权用例）**。已覆盖：进程列表渲染行 + Kill 按钮 + 确认框 + **独立 psql 复核 `pg_stat_activity` 中该 |
| `mysql.ts` | needs-fixture | **需要 opt-in `--mysql-config`（`client` 指向 mysql CLI + 标记表 `datazen-rune-disposable`）**。已覆盖：连接/侧栏目录/表数据/内联编辑+只读拒绝/查询结果与独立 |
| `admin-privileges-postgres-light.ts` | needs-fixture | **需要 opt-in PG（授权/改角色还需超级用户）**。已覆盖且部分更强：Create User 弹窗全生命周期（初始焦点、700×560 边界、Cancel/Create 同排左序、Escape 回焦连接行、重复角色可见报错、创建后 |
| `object-browser-postgres-light.ts` | full | — |
| `document-browser-mongo.ts` | full | — |
| `redis-workbench-dark-parity.ts` | full | — |
| `driver-commands.ts` | not-applicable | 两条都是 Tauri IPC 契约面：`get_connection_commands` 返回含 `query`、`execute_driver_command` 正向执行、以及不支持命令必须报 `/Unsupported driver c |
| `host-contract-matrix.ts` | needs-fixture | 缺口是「矩阵本身的**能力位裁剪**语义」：没有一条用例断言「某驱动不支持的 journey 被跳过而不是失败」。 |
## 13 旅程与剩余 spec

| spec | 状态 | 主要缺口 |
| --- | --- | --- |
| `e2e/specs/journeys/connection-browse-journey.ts` | partial | it「完整旅程：连接列表 → 连接首页 → Schema 树 → 表数据 → 结构 → 返回数据」：① 断连态首页的「选择连接」文案未断言（Rune 只断 `connections-home-title`/`-subtitle` 存在）；② |
| `e2e/specs/journeys/connection-create-journey.ts` | partial | it「完整旅程：连接工作区 → 填写配置 → 测试 → 保存 → 重载后仍存在」：① **「测试连接成功 → 再保存」这一环在默认套件不存在**：Rune 的新建流程直接 `connection-save`；`probe_draft`（`c |
| `e2e/specs/journeys/connection-query-journey.ts` | partial | it「完整旅程：新建连接 → 测试并保存 → 打开连接 → 新建查询 → 执行 SQL」：① 不存在单条连续旅程：前半（新建+落库）与后半（连接→`home-quick-new-query`→执行 SQL→独立 SQLite 读校验）分散在 |
| `e2e/specs/journeys/tunnel-connection-journey.ts` | partial | it「完整旅程：切换隧道类型 → 条件字段显示 → 切换无误」：① 都没有在**连接对话框**里把内联种类依次切 HTTP proxy / WebSocket / SSH / None 并断「只显示对应字段、其余隐藏」（Rune 只覆盖 S |
| `e2e/specs/journeys/onboarding-journey.ts` | none | J1「全新安装：S0 三入口 + 底部对齐 → 内联导入表单（非弹窗）→ 导入成功 → 第二步 AI → Done → 工作区」：三入口 `onboarding-entry-{import,manual,sample}`、无 `[role= |
| `e2e/specs/r17-create-database-dark.ts` | partial | it「cancels, creates, and rejects duplicate databases from the connected PostgreSQL root」：① 未断对话框标题 `Create Database`（Tau |
| `e2e/specs/r18-create-schema-parity.ts` | partial | it「cancels, creates, and rejects a duplicate schema from the database context menu」：① 未断对话框标题 `Create Schema` 与 footer 文 |
| `e2e/specs/query-mysql-explain-light.ts` | needs-fixture | it「shows the real tabular access plan and leaves the UPDATE target unchanged」：① 空 plan 面板 + 逐行文本已断（`query-explain-panel` |
| `e2e/specs/journeys/connectionJourneyHelpers.ts` | not-applicable | 纯 helper：`getJourneyConnections`/`deleteAllJourneyConnections`/`deleteJourneyConnectionsByName`/`restoreDefaultJourneyCo |
| `e2e/specs/journeys/dataSyncJourneyHelpers.ts` | not-applicable | **承载大量行为断言**（35 处 `expect`：`runCompare` 的 summary 计数、`runExecuteAndVerify` 的行差异、`runPreCompareValidationBranches` 的 `dat |
| `e2e/specs/journeys/data-transfer-structure-mapping-r3-shared.ts` | not-applicable | **承载行为断言**（16 处 `expect`，全部是「独立 PG/MySQL CLI 查 catalog 真值」：`assertPgToMysqlObjectsAndRows` 的 PK/索引/FK/identity/generated |
| `e2e/specs/journeys/dataTransferTerminalParity.ts` | not-applicable | 纯几何采集函数 `captureDataTransferTerminalParity`：**不承载断言**（0 个 `expect`，只 `getBoundingClientRect` + 可选写 PNG/JSON 工件）；断言全在消费者 |
