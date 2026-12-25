# Rune E2E 与 Tauri E2E 对齐审计

本文件记录 2026-12-25 对两套端到端用例的全量对照：以 Tauri/React 的
WebdriverIO 套件为基线，检查 Rune 原生回放套件覆盖到哪些行为、缺哪些断言。
基线提交 `cedf83625`（`feat/rune-native-ui-migration`）。

## 口径

- **基线**：`e2e/specs/**/*.ts`（223 个文件 / 1175 个 `it`）。断言里的
  `data-testid`、CSS 类、`window.__TAURI_INTERNALS__`、WebDriver 窗口 API
  属于 Tauri 机制，不计为 Rune 缺口；只比对**行为**（可见状态、持久化副作用、
  独立数据库读回）。
- **对象**：`e2e/rune/*.py`（135 个模块，默认套件 330 条用例 + 61 个独立脚本）。
- **状态**：`full`（行为等价覆盖）/ `partial`（主体覆盖、缺具体分支）/
  `none`（无对应覆盖）/ `not-applicable`（Tauri 机制或产品刻意差异）/
  `needs-fixture`（需要真实 PostgreSQL/MySQL/Redis/Mongo/打包应用）。
- 审计单位混用 spec 与 `it`：设置、连接等领域按 `it` 统计，迁移工具按
  运行时用例统计。本文只引用各领域报告自己的口径，不做跨领域相加。

## 结构性结论

1. **默认套件只跑 `run.py`。** `e2e/rune/coverage.py` 调用
   `run.py --list-tests` 分片执行 `NativeJourneys`；CI
   （`.github/workflows/rune-native-e2e.yml`）走的就是这条链路。其余
   **61 个自带 `__main__` 的脚本**（`connection_editor.py`、
   `table_indexes_light.py`、`settings_editor_dark.py`、`navigator_parity.py`、
   `shell_tools_light.py`、`query_execution_safety.py`、`query_shortcuts.py`、
   `app_data_archive.py`、`object_filter.py`、`column_stats.py`、`er_*.py`
   等）不在默认计划里，**不计入 90% 覆盖率门禁**。审计中大量「Rune 已覆盖」
   实际只指这些脚本跑绿，不是 CI 绿灯。
2. **独立脚本分两类**：纯离线（SQLite + 临时配置，可直接并入默认套件）与
   夹具门控（PG/MySQL/Redis/Mongo/formatter oracle）。前者是当前最大的
   结构缺口，后者属于 opt-in 设计。
3. **产品差异不是测试缺口。** 若不能在 Rune 里断言，是因为功能未挂载或
   语义不同，则记录为产品/裁决项，不写空断言。典型：
   - Rune Query 画布没有 pointer→caret 映射与多光标（`SE-MC-*` 8 条）；
   - 表格页未挂载新增行草稿与剪贴板粘贴（`table-insert.ts`、`table-clipboard.ts`）；
   - 看板每板 pause、图表/表格切换控件未挂载到看板路由；
   - AI 聊天输入仍是占位，`@` picker 只在 NL2SQL 面板；
   - Wapp 页面宿主在 Native 侧存在，但无回放用例；
   - 默认语言回退：Rune 缺省/未知 locale 回退 zh-CN，Tauri 断言回退 English；
   - 查询历史清空作用域：Rune 是连接级，Tauri 是 database 级；
   - 语言包：Rune 是 preview-only，Tauri 断言整页切换。

## 领域矩阵

逐 spec 的完整状态与缺口摘要见 [`e2e-parity-matrix.md`](e2e-parity-matrix.md)（220 行，部分 spec 按用例组拆行）。

| 领域 | 覆盖 spec | 审计口径 | 状态分布 | 最主要的缺口 |
| --- | --- | --- | --- | --- |
| 连接与连接表单 | 15 | 94 `it` | full 48 / partial 16 / none 11 / n/a 13 / fixture 6 | 表节点与单元格右键菜单的存在/缺席、删除最后一个连接回空态、640×480 下对话框/删除框、索引计数与外键名文案 |
| 导航与菜单 | 10 | 71 `it` | full 10 / partial 23 / none 22 / n/a 12 / fixture 4 | 导航树 ARIA（单 tree、tree-item、level 1→5、expanded）完全无断言；连接/表/分类右键行为；导出 scope 文案；拖拽负路径 |
| 外壳 / 窗口 / i18n | 20 | spec + `it` | full 0 / partial 14 / n/a 3 / fixture 3 | 标题栏主题菜单本地化、内存菜单文案、Safe Mode 无 WHERE UPDATE、窗口数与模态拦截、CopyableError 复位 |
| 查询执行与结果 | 13 | 74 `it` | full 6 / partial 7（4 条用例级 none） | 安全模式下结果不可写回、收藏外部刷新、执行使旧 artifact 失效、表头类型/列宽 |
| SQL 编辑器 / 图表 / 标签 | 21 | 83 `it` | full 0 / partial 16 / none 2 / fixture 3 | Safe Mode 的 DELETE/UPDATE/TRUNCATE 分支、WHERE 列补全与别名补全、运行中 `sql-cancel`、复制错误反馈、切 tab 不重投 |
| 数据表格核心 | 13 | 93 `it` | full 1 / partial 9 / none 2 / fixture 1 | 全库值搜索、Raw WHERE apply、手动事务、脏计数跨页、约束拒绝可读错误面 |
| 表结构 / 索引 / 对象 / ER / 导入导出 | 14 | spec | partial 11 / fixture 2 / n/a 1 | 对象过滤实际生效、truncate 菜单与焦点、单列 FK 跳转与失效、结构 alter、导出对话框表单 |
| 设置页 | 17 | 25 行 | full 9 / partial 13 / none 2 / n/a 1 | MCP Client stdio 旅程、MCP Server HTTP 端口/作用域/权限、AI 全局指令加密、日志 tooltip/路径、清理无作用域提示 |
| AI / MCP | 10 | 62 `it` | full 0 / partial 5 / none 2 / n/a 2 / fixture 1 | ask-in-chat 错误草稿（含凭据脱敏）、代码块插入、无 key 回退、NL2SQL 上下文表 |
| 数据同步 / 传输 | 26 | 135 运行时 `it` | full 8 / partial 16 / none 15 / n/a 15 / fixture 81 | SQLite 上的同步执行与删除链、左侧表门控、Explain Diff 对话框、失败终态几何 |
| 结构对比 / 备份恢复 | 20 | 82 `it` | full 2 / partial 4 / none 1 / fixture 13 | destructive 选项前后计划、Copy SQL 反馈、导出配置 version 2、SQLite 重建、profile 保存/加载、备份窗表单 |
| 看板 / 工作流 / Wapp / 驱动 | 21 | ~136 `it` | full 4 / partial 11 / none 1 / n/a 1 / fixture 4 | 看板图表与视图切换、步骤顺序开关反转、点号下标模板、历史右键无菜单、Wapp 安装/启停 |
| 旅程与剩余 spec | 12 | spec | partial 6 / none 1 / fixture 1 / n/a 4 | onboarding（Rune 已移植但零回放）、隧道内联类型字段、r17/r18 文案与焦点回收 |

## 本次补齐（2026-12-25）

新增 24 条默认套件用例，全部在真实 `datazen-native`（`target/debug/datazen-native`）上
逐条跑过两次通过。命令均为：

```bash
cd e2e/rune && python3 run.py ../../target/debug/datazen-native -k <test_name>
```

| Rune 文件 | 新用例 | 对应 Tauri 用例 |
| --- | --- | --- |
| `sql_selection.py` | `test_native_safe_mode_blocks_delete_update_without_where_and_truncate` | `sql-editor-safety-params.ts` SE-SAFETY-031/032/033 |
| `sql_selection.py` | `test_native_alias_column_completion_lists_real_sqlite_columns_without_running` | `sql-editor-intelligence.ts` SE-INT-001 |
| `sql_selection.py` | `test_native_sqlite_running_query_exposes_then_retires_sql_cancel` | `sql-editor-statement.ts` SE-STMT-040/041 |
| `field_filter.py` | `test_database_value_search_hits_zero_hits_modes_and_locate_filter` | `table-data.ts` TD-VS-001~004 |
| `grid_drag.py` | `test_table_grid_reports_staged_dirty_counts_and_commits_only_changed_rows` | `table-dirty-cells.ts` 暂存计数/只提交变更 |
| `table_commit.py` | `test_table_commit_rejection_reports_error_retry_and_pending_hint` | `table-edit.ts` 约束拒绝的可读错误面 |
| `offline.py` | `test_settings_navigation_never_exposes_a_monitor_section` | `data-dashboard-entry.ts` UJ-11 |
| `offline.py` | `test_data_cleanup_without_a_scope_reports_and_keeps_both_histories` | `settings-data-cleanup-dark.ts` 无作用域 |
| `offline.py` | `test_logging_section_echoes_the_saved_level_and_log_path` | `settings-logging-dark.ts` |
| `schema_diff.py` | `test_sqlite_plan_options_skip_destructive_changes_until_enabled` | `schema-diff-options-matrix.ts` SD-OPT-001/002 |
| `schema_diff.py` | `test_schema_diff_plan_copy_and_config_export` | `schema-diff-window.ts` SD-007/009 + `schema-diff-layout-parity.ts` |
| `data_sync.py` | `test_sqlite_sync_preview_gates_read_only_execution_without_writes` | `data-sync-edge-cases.ts` 只读/门控 |
| `data_sync.py` | `test_sqlite_sync_delete_confirmation_gates_target_only_rows` | `data-sync-edge-cases.ts` 删除确认与目标独有行 |
| `workflow.py` | `test_workflow_result_order_toggle_reverses_step_tabs` | `workflow-window.ts` WF-EDITOR-002 |
| `workflow.py` | `test_workflow_history_row_secondary_click_opens_no_menu` | `workflow-window.ts` WF-CTX-002 |
| `workflow.py` | `test_workflow_sidebar_tab_switches_while_variable_input_has_focus` | `workflow-window.ts` 焦点中切侧栏 |
| `workflow.py` | `test_workflow_step_template_accepts_dot_index_and_references_are_equal` | `workflow-results-dark.ts` SW-04b 点号下标 |
| `workflow.py` | `test_workflow_saved_definition_add_remove_cancel_keeps_store_bytes` | `workflow-window.ts` WF-EDITOR-001 |
| `dashboard.py` | `test_dashboard_sql_widget_renders_real_chart_bars_in_its_tile` | `data-dashboard-sql-add.ts` UJ-13 图表渲染 |
| `ai_code_fullscreen.py` | `test_ai_code_block_insert_replaces_editor_without_running` | `ai-code-block.ts` E2E-CB-01/04/05 |
| `ai_code_fullscreen.py` | `test_ai_without_profile_shows_empty_state_and_writes_nothing` | `ai-no-key-fallback.ts` TC-AI-007/008/009 |
| `ai_code_fullscreen.py` | `test_failed_query_ask_in_chat_prefills_redacted_draft` | `sql-editor-ai-error.ts` SE-AI-ERR-020~023/030~032 |
| `connection_landing.py` | `test_native_single_window_and_connection_dialog_modality` | `window-operations.ts` TC-WIN-001/002/004、`ui-window-ops.ts` TC-UI-001/002 |
| `navigator_table_export.py` | `test_navigator_table_export_dark_narrow_scope_footer_and_column_order` | `navigator-table-export-dark.ts` |

证据要点：每条用例都用真实 SQLite 文件或隔离配置目录，写入路径用独立只读
`sqlite3` 连接或文件字节核对；几何断言取实际渲染树 `rect`。完整命令与耗时见
各实现记录（本地 `target/e2e-align/impl/*.md`，不随仓库提交）。

## 红灯清理（2026-12-25 第二轮）

原则：先判断「UI 漂移」还是「行为差异」。漂移只做最小对齐（滚动、key、
文案、几何），不删断言、不把精确断言降级成子串、不放宽容差；行为差异
保持红灯并在下节列出，不改测试放行。

- 修复 39 条：`query_row_limit.py` 4、`run.py` 3、`workflow.py` 2、
  `workflow_delete.py` 1、`offline.py` 18、`grid_drag.py` 3、
  `temporal_edit.py` 1、`field_filter.py` 1、`sql_selection.py` 1、
  `connection_landing.py` 1、`create_table.py` 1、`csv_import.py` 3。
  典型修法：Data Browsing / 导入导出区已到 900 折叠线下（补
  `wheel settings-content`）；live 表行数从 `grid-filter` 移到
  `grid-page-range`；`pending-changes-bar` 文案改为
  `N rows with unsaved changes` + `N cells changed`；隔行开关 key 改为
  `settings-grid-alternating-rows-switch`；SQLite 同名 schema 折叠
  （React 同规则）；Recent 段使表树 y 239→295；结果 tab 计数只认
  `query-result-tab-<id>`。
- 复跑仍红 15 条（12 产品缺口 + 3 环境）：
  - **表编辑提交缺确认框**（6 条）：`staged grid`、`dirty count`、
    `rejects batch`、`without PK`、`table_commit standard/narrow`。
    React `TableView.tsx:916-936` 无条件 `confirmCommit`；Rune
    `native_table_transactions.rs:194-201` 仅暂存行删除才确认。
  - **Navigator Open Table 只有 Data/Columns**（1 条）：
    `object_structure.rs:440-457`（types 仅 Data/Columns），React
    `PanelContentRenderer.tsx:242-300` 有 FK/index/DDL 子页与导出。
  - **SQL Find 输入吞空格**（1 条）：`sql-find-input` 值里空格丢失
    （同一 `type` 步骤在 quick-filter/value-search 正常），Find 失效后
    运行回落到光标语句；用 paste 写入时精确选区与字面分号执行正确。
  - **长连接名未截断**（1 条）：`connection_card_list.rs:229-233` 只有
    `text(conn.name)`，名称文本 2676pt 画在 323.58pt 行内；React
    `ConnectionCardList.tsx:153` 使用 `truncate`。
  - **单例工具窗重入不回焦**（3 条）：菜单重入后子窗
    `(visible=True, focused=False)`；Tauri `focus_existing_window`
    做 show+set_focus。
  - **环境**（3 条）：本机 `pg_ctl` 在 `LANG=""` 下报
    `postmaster became multithreaded`（`LC_ALL=C` 下两条 dashboard
    用例可过）；`sshd` 在已沙箱化的会话里无法嵌套启动
    （`saved_ssh_probe`）。
- 结论：默认套件在这台 macOS 主机上从 54 红降到 15 红，其余均为产品
  差异或环境限制。建议 CI 增加一次 `run.py` 全量（Linux）复核，确认
  环境类 3 条是否只在本机出现。

## 审计发现的既有缺口与差异

这些不是本次改动引入的，需要在产品侧裁决后再决定是补实现还是补断言：

- **表编辑提交缺少 Tauri 的确认对话框**：React 有 `tableData.confirmCommit`，
  Tauri `table-edit.ts` 点 `pending-commit` 后 `confirmWebDialog()`；Rune
  `native_table_transactions.rs` 对纯单元格编辑直接 `commit_staged_edits()`，
  只有暂存行删除才走确认。现有 `e2e/rune/table_commit.py` 两条用例因此失败
  （`commit-staged`/`table-commit-confirm` 已被挂载页移除）。
- **翻页丢弃暂存编辑**：`data_grid` 翻页走整页模型替换，暂存修改静默消失，
  与 Tauri「跨页保留暂存」不一致；`pending-changes-offpage` 因此在宿主恒为 0。
- **导航连接菜单信息架构缺失**：mounted 菜单没有 Query History / Refresh /
  Duplicate / Copy connection URL / Server Backup-Restore / Create 子菜单，
  React 等价结构只存在于仅单测使用的 port。
- **能力未挂载**：Raw WHERE apply（`raw_preview_only` 恒真）、新增行草稿与
  表格剪贴板粘贴、Query 多光标/指针选区、看板图表/表格切换与每板 pause、
  表结构页「在结构中编辑索引」、单元格 copy-row/filter-by-value。
- **本地化/反馈**：共享对话框关闭按钮在 zh 下仍硬编码 "Close"；日志分区
  标题 tooltip 未接 hover；macOS headless 下日志目录按钮不渲染；
  `settings-view-logs-button` 同理。
- **默认语言回退**：Rune 缺省/未知 locale 回退 zh-CN，Tauri 断言 English。
- **语言包**：Rune 是 preview-only（显式断言只翻预览、导航不变），Tauri
  `settings-language-pack.ts` 断言整页切换与在用徽标。
- **查询历史清空作用域**：Rune 是连接级，Tauri 是 database 级。
- **SQLite Data Sync 执行被宿主禁用**：`live_data_sync/compare.rs` 对 sqlite
  恒设 `SQLite Data Sync is read-only.`，正向落库只有 PG opt-in 覆盖。
- **onboarding**：Rune `views/onboarding/**` 已移植且 key 与 React testid
  一致，但没有任何默认套件回放用例（账本 X07 标 not_applicable 指 dark
  sweep，不是功能缺失）。

## 后续 backlog

按投入产出排序（默认套件、无外部夹具优先）：

1. 表编辑提交确认：先裁决是否补回确认对话框；补回后 `table_commit.py`
   两条既有用例应恢复绿。
2. 翻页暂存保留：产品缺口，修复后补「翻页再回来暂存仍在」断言。
3. 导航树 ARIA：`connection-navigator-aria-tree.ts` 10 条 + expansion 3 条
   零断言，渲染树已带 `role/level/expanded`，可逐条落地。
4. 常用右键行为：db New Query/Refresh、表节点菜单存在与数据专属项缺席、
   drop 三件套按钮文案/焦点/取消后行数不变。
5. 导出对话框表单：format/scope/摘要/clear-all/cancel-export，以及
   批量导出对话框。
6. `schema-diff` 重建计划：审阅后漂移 `failed/0/N`（需先弄清 Regenerate
   后 reviewed scope 不匹配的门禁）。
7. 备份窗口：搜索过滤、文件名、`Select a connection first`、gzip、进度条。
8. 手动事务 `table-tx-begin/commit/rollback`、结构编辑 alter 路径。
9. 连接领域：删除最后一个连接回空态、索引计数/外键名文案、r17/r18
   对话框文案与焦点回收（需 PG 夹具）、隧道内联类型切换。
10. onboarding 回放：J1–J4（安装/启用/页面/桥）与首启向导。
11. Wapp 安装/启停/卸载与 `.storage.json`（不进 iframe 的部分）。
12. `needs-fixture` 组：MySQL 类型矩阵、PG 管理/授权、Mongo、Redis、
    跨引擎同步/结构对比，保持 opt-in。

## 结构性建议

- **统一套件清单**：61 个独立脚本不在 `run.py`，CI 只跑 `run.py`。建议
  把纯离线脚本改为 mixin 并入 `NativeJourneys`（或加一份 manifest 由
  `coverage.py` 分片执行），夹具门控脚本保留 opt-in。当前 CI 55 分钟
  预算已接近上限，并入前需实测增量耗时。
- **默认套件的红灯与清理**：把 `run.py` 默认套件按 5 片并行跑完
  （379 条，macOS 本机），首轮 **54 条失败/错误**；逐条甄别后修掉了
  **39 条断言漂移**（滚动到折叠线下、key 改名、文案/几何变化），复跑
  仍有 16 条，其中 1 条是本轮新增用例被批量替换误伤（已恢复），最终
  **15 条红灯**：12 条是 Rune 与 React/Tauri 基线的真实差异，3 条是
  本机环境限制。修复明细见下一节。
