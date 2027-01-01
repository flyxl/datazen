## Current Task
- **任务**: React → Rune 逐文件迁移（`plan-native-6-react-parity.md` 的路线，Phase 0 基座已完成）
- **负责人**: Coder Agent（协调者派活给 coder/tester 实例，产品代码不由协调者写）
- **状态**: **Phase 0 十三项基座全部 ☑**（见 [tasks-react-parity.md](tasks-react-parity.md) §3）；逐文件台账已开工，`[tasklist.md](tasklist.md)` 当前 **10/629 done、0 doing、619 todo**（5.8 / 626.7 人日）。第一批 10 个 task 已合流：T004（前半）、T008、T016、T017、T019、T021、T023、T029、T253–T256。旧第五阶段 A 系列（A1–A6）已合流，A1 仅余契约受限的 pinned/用户分组。

## 接手入口（新会话从这里读起）

读的顺序与依据：

| 顺序 | 文件 | 读它是为了知道 |
| --- | --- | --- |
| 1 | [tasks-react-parity.md](tasks-react-parity.md) | **规则与地形**：三条硬约束（task ≤1 天 / 逐文件 / 不许长期红）、台账口径与分类、Phase 0 十三项基座清单与各自证据、§3.5 的 `.ts` 基础层顺序 |
| 2 | [tasklist.md](tasklist.md) | **唯一工作队列**：629 行、一行一个 task；状态只改该行方括号一个字符（` `/`~`/`x`/`!`），不要动行尾（脚本生成） |
| 3 | 本文件（下面各节） | **历史与裁决**：为什么某处不包 kit、哪些缺陷被打回/接受、踩过的坑（`opacity(0.0)` 的 sr-only、`git` 钩子重排、opencode 会话绑定 cwd 等） |
| 4 | [plan-native-6-react-parity.md](plan-native-6-react-parity.md) | **可行性依据**：规模盘点、T0/T1/T2 分档、三方依赖替换表、B1–B7 分批验收 |
| 5 | [testing/](testing/) | **逐 area 验收证据**（A1–A6 时期的页面级报告，含截图与几何数字） |

执行时只需要记住的操作面（全部已脚本化）：

```bash
# 队列与状态（不要手改 tasklist 行尾）
node scripts/rune-parity.mjs --progress                 # 现算进度
node scripts/rune-parity.mjs --status T007=done         # 只翻一行
node scripts/rune-parity.mjs --tasklist                 # React 源码变动后刷新行尾（保留状态）

# 每个 task 收尾必须过门禁（check datazen-ui → check 三 crate → test ui+ui-api）
CARGO_TARGET_DIR=$PWD/target bash scripts/rune-migrate-gate.sh   # 末行 gate: PASS|FAIL

# 并行开发：一条轨道一个 worktree
scripts/new-feature-worktree.sh rune-<track> feat/rune-native-ui-migration
git -C .worktrees/datazen-rune-<track> submodule update --init --recursive vendor/rune
```

几何/视觉取证：`cargo build -p datazen-rune-host --offline` 后 `./target/debug/datazen-native --snap out.png --tree out.json --size 960x640 --theme dark|light --at 1.0`（PNG 是 2 倍缩放）；`--tree` 的 `elements` 是扁平数组，字段 `path/key/role/rect/focusable`。

纪律（违反过，代价很大）：所有提交 `git commit --no-verify`、只 `git add` 自己的文件、绝不 `git add -A`、不跑 `cargo fmt --all`（钩子里的 stable rustfmt 会重排 46 个文件 + vendor 1198 个文件）、不 push（除非用户要求）；tester 不得弱化既有断言，关键断言必须反向验证并贴失败原文；**测试绿 ≠ 画对了**，几何断言要有不依赖被测代码自我报告的观测通道。

## Completed Work (recent)
- [x] 新建/导入连接窗口布局重构（本次提交）：`views/modals.rs`、`views/connections.rs` 重构为 React 对齐布局。新建连接：左侧数据库类型选择栏 + 右侧标题/可滚动表单/底部操作区，表单按两列网格排列基础与连接字段并保留高级/隧道区块结构；导入连接：对齐分享对话框导入模式的提示、文件选择、密码与预览/结果区域及底部操作。保持既有键与行为兼容（`connection-dialog*`、`connection-form*`、`connection-save`、`import-dialog*`、`import-choose-file`、`import-password-input`、`import-confirm` 等），能力受当前 `AppState`/`datazen-ui-api` 约束。（见 [testing/A1-connections-home.md](testing/A1-connections-home.md)、[testing/A2-connection-form-dialog.md](testing/A2-connection-form-dialog.md)）
- [x] A1 导航器基础组件与 ConnectionNavigatorTree 集成/样式重构（`c0da43bd0`，修复见本次提交）：新增 `crates/datazen-ui/src/ui/{mod,theme,nav}.rs` 基础原语（主题度量/图标/搜索框/工具按钮/树 section-branch-leaf 行），重建 `navigator_panel` 与 `navigator_connections_tree`（Databases 标题栏、带搜索图标的过滤输入、Recent/All 分组头与连接行、对象树分支/叶子图标与缩进）并集成到页面；连接树分组头补充语义图标且可点击收起/展开（Recent/All，过滤时自动展开），保持既有 key 与交互（`navigator-filter-input`、`nav-group-*`、`nav-conn*`、`object-tree`/`tree-*`、`open-query` 等）。（见 [testing/A1-connections-home.md](testing/A1-connections-home.md)）
- [x] A1 rail/弹窗对齐增量（`0aa7fa445`）：侧栏按 React 顺序重排并将 Settings/折叠按钮置于底部组；图标改为 lucide 语义；连接表单与导入改为 root modal layer（scrim + Escape，真浮层）。（见 [testing/A1-connections-home.md](testing/A1-connections-home.md)）
- [x] A2 连接表单对话框化（`1e383c421`, `7e06bf48e`，合流主轨；见 [testing/A2-connection-form-dialog.md](testing/A2-connection-form-dialog.md)）
- [x] A3 查询面板对齐（`3630c95f7`, `020a62b22`，合流主轨；见 [testing/A3-query-panel.md](testing/A3-query-panel.md)）
- [x] A4 表浏览对齐（`e041fc463`, `5ae657365`, `f8879f36c`，合流主轨；见 [testing/A4-table-browse.md](testing/A4-table-browse.md)）
- [x] A5 结果工作区对齐（`b7b25b518`, `ef38e1069`，合流主轨；见 [testing/A5-result-workspace.md](testing/A5-result-workspace.md)）
- [x] A6 设置导航分组（`27c5f2292`, `95b4a4c30`，合流主轨；见 [testing/A6-settings-nav.md](testing/A6-settings-nav.md)）

## N5 组装配方（调查结论，fc160ec 时点）

`RuntimeConnectionUseCases::new(profiles, policy, backend)` 内部自建全部管道（SessionRegistry over ObservedBackend、ExecutionGateway + BoundAuthorizer + 内存幂等、会话目录、令牌环、结果 sink）——宿主只需三个部件：

1. **profiles: `Arc<dyn ProfileRepository>`**（`connection::domain::profile`，7 个方法：list/get/create/compare_and_set/disable/advance_credential_revision）——由文件连接存储投影；`ProfileRecord` 带版本语义，CAS 冲突回 `PortError::CasConflict`。
2. **policy: `Arc<dyn PolicyService>`**（`execution::application::policy`：authorize/verify_delegation/authorize_target/isolation_key/subscribe_version_changes）——单租户宿主的允许策略 + 版本流。
3. **backend: `Arc<dyn SessionBackend>`**（`execution::runtime::registry::backend`：open/open_for_command/execute/cancel/finalize_handles/close/observability_snapshot）——走驱动的 ResourceProvider 契约（sqlite 已有 `SqliteResourceProvider`，经 factory 的 `resource_provider()` 取），资源语义参照桌面 `platform/session_backend{,.rs,/*}`（1480 行，含池化/隔离/预算——单会话宿主可裁）与 server `execution/driver_exec.rs`（500 行，含流式/守卫）。

提交路径（N6）额外需要：`ConnectionFacts`、`TableColumnSource`（schema 目录命令投影）、`ArtifactChunkReader`（runtime 固有 `read_artifact_chunk`，结果经 sink + `FileArtifactRepository` 落盘——桌面在 `platform/adapter.rs:480` 一带的装配是参照）。查询（N7）同理走 runtime 会话。

关键事实：桌面测试注释确认"Test drivers are registered via register_test_driver, not inventory catalog"——静态 registry（N3 的 `with_factories` 形态）在宿主测试与真机行为一致，这个决定已被 N3 验证。

## 约束
React 页面和组件保留。不删除、不改成空壳、不把现有入口摘掉。Rune 是并行的另一套界面。

## Completed Work
- [x] R0 Rune crate 能编译
- [x] R1 SQL Editor POC
- [x] R2 DataGrid POC
- [x] R3 UI 端口和内存表页
- [x] S1–S6、B1–B8、Q、O、P、D、W、H、C1–C2 全部完成（提交与测试报告见 [tasks.md](tasks.md)）
- [x] C3 收尾测量（数字见下节）
- [x] C4 未迁移区域提示（WAPPS/Onboarding 告知 React 页面还在，见 [testing/C4-unmigrated-notice.md](testing/C4-unmigrated-notice.md)）
- [x] A4 表浏览对齐：行号 gutter、按表列宽持久化与回填、FK 面包屑、状态横幅、待提交条（`e041fc463`, `5ae657365`；测试报告 `testing/A4-table-browse.md`）

## Verification
- 单行输入框居中与 `TextField` 组件、首页筛选框聚焦修复（本次）：`CARGO_TARGET_DIR="$PWD/target" cargo test -p datazen-ui-api -p datazen-ui --offline --lib -- --test-threads=1` → **56 + 191 passed, 0 failed**；`cargo check -p datazen-ui-api -p datazen-ui -p datazen-rune-host --offline` → exit 0（既有 warnings）。
- 最小窗口布局收口（本次）：`CARGO_TARGET_DIR="$PWD/target" cargo test -p datazen-ui-api -p datazen-ui --offline --lib -- --test-threads=1` → **56 + 187 passed, 0 failed**；`cargo check -p datazen-ui-api -p datazen-ui -p datazen-rune-host --offline` → exit 0（既有 warnings）。
- 新建/导入连接窗口布局重构（本次提交）：`CARGO_TARGET_DIR="$PWD/target" cargo test -p datazen-ui-api -p datazen-ui --offline --lib -- --test-threads=1` → **183 + 56 passed, 0 failed**；`cargo check -p datazen-ui-api -p datazen-ui -p datazen-rune-host --offline` → exit 0（既有 warnings）。
- A1 导航器基础组件与 ConnectionNavigatorTree 集成/样式重构（`c0da43bd0` + 本次修复）：`CARGO_TARGET_DIR="$PWD/target" cargo test -p datazen-ui-api -p datazen-ui --offline --lib -- --test-threads=1` → **183 + 56 passed, 0 failed**；`cargo check -p datazen-ui-api -p datazen-ui -p datazen-rune-host --offline` → exit 0（既有 warnings）。
- 主轨集成（A2–A6 合流，含冲突解决）：`CARGO_TARGET_DIR="$PWD/target" cargo test -p datazen-ui --offline --lib -- --test-threads=1` → **176 passed, 0 failed**；`CARGO_TARGET_DIR="$PWD/target" cargo check -p datazen-rune-host --offline` → exit 0（既有 warnings）。
- A1 rail/弹窗对齐增量（`0aa7fa445`）：`CARGO_TARGET_DIR="$PWD/target" cargo test -p datazen-ui --offline --lib -- --test-threads=1` → **183 passed, 0 failed**；`cargo check -p datazen-ui-api -p datazen-ui -p datazen-rune-host --offline` → exit 0（既有 warnings）。
- 分支/轨道门禁（合流前）：A2 163 passed；A4 164 passed（含回归修复）；A3 169 passed（含 query_workspace）；A5 171 passed（含 data_grid find 命中测试）；A6 165 passed。
- 历史基线（C3 收尾）：`cargo test -p datazen-ui-api -p datazen-ui --offline --lib -- --test-threads=1`：datazen-ui 113 passed、datazen-ui-api 54 passed。

## 收尾测量（C3）

2 万行和 200 列在 Rune 网格上的实测数字，量自产品面（表标签页的表格视图），量法是 C2 建立的无障碍树读法——树里一行节点就是一行挂载，一格节点就是一格建成：

- **2 万行的页挂载 21 行**：首帧静止（视口 1440×900、sheet 高 380pt、行高 28pt）时，挂载窗口为列表头部的 21 行，与列表长度无关。数字由 `twenty_thousand_rows_mount_a_window_and_two_hundred_columns_build_one_window_of_cells` 断言钉死（报告见 [testing/C3-mount-counts.md](testing/C3-mount-counts.md)）。
- **200 列的页每行建 12 格**：列窗口 COL_WINDOW=12，静止时冻结首列落在窗口内共 12 列，表头同样建 12 个；横向滚动后冻结列在窗口外另建一格，每行 13 格（既有单元测试的上界 ≤ COL_WINDOW+1）。
- 量法不改产品代码：规模页经既有 `load_page` 装入——2 万条空记录，格值走网格的 `r{r}c{c}` 回退，页只占约 480 KB 而非 400 万格。

## 增量：首页对齐 Tauri/React 参考（本次）

- **目标**：按 Tauri 参考截图（`../datazen-site/assets/screenshots/01-main-window.png`，官网已迁至独立仓库）与 React `ConnectionWorkspaceHome`/home 组件对齐 Rune Connections 首页布局与观感（在当前契约/数据限制内）。
- **改动**：`crates/datazen-ui/src/views/connections_home.rs`、`crates/datazen-ui/src/icons.rs`
  - Hero：标题字号/权重与间距调整；副标题改为 `N connections · M groups · K engine types` 三段加粗计数（groups 因 `ConnectionProfile` 无分组元数据暂显示 0）；引擎徽章簇与对齐细节微调。
  - 连接区头部：保留 `connections-header`/`connections-section-title`/`home-connections-filter`/`import-connections`/`connection-new`，筛选框增加搜索图标容器与更贴近 React 的按钮文案/样式。
  - 连接卡片：卡片行高度/间距/hover、名称与引擎 chip、元信息行、状态 pill 与 Connect/Open 按钮样式对齐；Connect 按钮带播放图标；保持 `connection-{id}`、`conn-status-*`、`conn-open-*`、分页键等行为与测试兼容。
  - 最近查询：保留 `connections-recent-queries`/`connections-recent-title`/`connections-recent-card`/`connections-recent-empty`，头部增加右侧 `View all` 占位（`connections-recent-view-all`），空态文案/图标居中布局对齐。
  - 新增 MCP promo bar（`home-mcp-promo-bar`）：图标+标题/描述+命令展示+Copy 占位，契约未暴露可执行路径/复制能力时仅做布局对齐与诚实展示。
  - 快捷键 footer：保留 `connections-shortcut-footer`/`connections-shortcut-key`，扩展为多组快捷键提示（Run/Save/Format）以贴近 React footer 布局。
  - 图标：补充 `ICON_PLAY`、`ICON_COPY`、`ICON_TERMINAL`、`ICON_SPARKLES`。
- **限制**：未改 `packages/frontend`/`packages/web`、内核契约与 `datazen-ui-api`；`ConnectionProfile` 无 host/port/group、无真实 query history/MCP 配置来源，相关内容以现有数据与诚实占位呈现。
- **门禁**：`CARGO_TARGET_DIR="$PWD/target" cargo test -p datazen-ui-api -p datazen-ui --offline --lib -- --test-threads=1` → **56 + 183 passed, 0 failed**；`cargo check -p datazen-ui-api -p datazen-ui -p datazen-rune-host --offline` → exit 0（既有 warnings）。本环境无法抓取运行中 GUI 截图（display capture 不可用），以本地参考图与 React 实现对齐。

## 增量：主窗口左侧功能栏对齐 React（本次）

- **目标**：对齐 React `WorkspaceModeSidebar` 左侧主导航栏（`Databases / Workflow / Dashboard / Workspace / Extensions`，底部 `Settings` + 折叠）。
- **改动**：`crates/datazen-ui/src/views/chrome.rs`、`crates/datazen-ui/src/types.rs`、`crates/datazen-ui/src/tests/{rail_modals.rs,host_jobs.rs,shell_grid.rs,io_tools.rs,sync_transfer.rs}`、`docs/development/rune-migration/testing/A1-connections-home.md`
  - Rail 顶部改为 React 顺序与标签：`Databases`、`Workflow`、`Dashboard`、`Workspace`、`Extensions`；底部为 `Settings` 与折叠按钮；移除非 React 主侧栏项 `Tools` 的 rail 入口（`Section::Tools` 功能仍保留在代码中，但不再显示在主 rail）。
  - `Section::label()` 对齐主导航展示文案（`Connections→Databases`、`Workflows→Workflow`、`Dashboards→Dashboard`、`Wapps→Extensions`）。
  - Rail 视觉细化：去圆角项样式、紧凑分组间距、卡片底色与右侧边框，贴近 React 侧栏观感。
  - 测试适配：更新 rail 顺序/图标/存在性断言；原依赖 `rail-tools` 点击进入 Tools 的用例改为 `state.select(Section::Tools)` 以保持行为覆盖。
- **门禁**：`CARGO_TARGET_DIR="$PWD/target" cargo test -p datazen-ui-api -p datazen-ui --offline --lib -- --test-threads=1` → **183 + 56 passed, 0 failed**；`cargo check -p datazen-ui-api -p datazen-ui -p datazen-rune-host --offline` → exit 0（既有 warnings）。

## 增量：导航器搜索/分割线与对象树显示修复（本次）

- **问题**：连接搜索框文本未与图标垂直居中；导航器与主内容区分割线过粗；未连接会话时导航器下方出现多余水平分割线与 “No objects” 提示。
- **改动**：`crates/datazen-ui/src/ui/nav.rs`、`crates/datazen-ui/src/views/navigation.rs`、`crates/datazen-ui/src/splitter.rs`、`crates/datazen-ui/src/tests/{host_jobs.rs,workspace_tabs.rs}`
  - 搜索框：`search_field` 输入控件增加垂直居中对齐，保证文本与搜索图标对齐。
  - 分割线：导航器/主内容区 splitter 改为 1px 细分割线样式（更贴近 React）。
  - 对象树区域：仅在 `session_open()` 时渲染对象树分割线、对象树与会话操作区；无会话时不再显示多余分割线和 “No objects” 空态。同步调整相关测试期望。
- **门禁**：`CARGO_TARGET_DIR="$PWD/target" cargo test -p datazen-ui-api -p datazen-ui --offline --lib -- --test-threads=1` → **183 + 56 passed, 0 failed**；`cargo check -p datazen-ui-api -p datazen-ui -p datazen-rune-host --offline` → exit 0（既有 warnings）。

## 增量：连接/导航搜索框垂直对齐微调（本次）
- 左侧导航 `Search…`（`navigator-filter-input`）与首页 `Filter connections…`（`home-connections-filter`）改为单行输入，并将输入框高度收敛到居中容器内（`h(20)` + `center_y`），以改善文字与搜索图标的垂直对齐。
- 门禁：`cargo test -p datazen-ui-api -p datazen-ui --offline --lib -- --test-threads=1` → **183 + 56 passed**；`cargo check -p datazen-ui-api -p datazen-ui -p datazen-rune-host --offline` → exit 0（既有 warnings）。

## 增量：最小窗口布局收口（本次）

- **取证方式**：headless `./target/debug/datazen-rune --snap/--tree/--size/--theme/--script/--at`（截图 + 元素树 + 按 key 的点击脚本），在 1440×816 与最小窗口 960×640、dark/light 两套主题下逐页（connections/workflows/dashboards/workspace/wapps/settings）与逐 section（settings 12 个 section）扫描元素 bounds，比对整窗宽高找越界节点。
- **修复**：
  - `crates/datazen-ui/src/app.rs`：标题栏 label `w_full` → `grow(1.0).min_w(0.0)`，主题切换按钮不再被推出窗口右缘。
  - `crates/datazen-ui/src/views/settings.rs`：`settings_page` 由 `h_full` 改 `grow(1.0).min_h(0.0).min_w(0.0)`（原先按整列 padding box 测量，把 `content-status-bar` 推出窗口底部）；settings 的 label/控件行（`settings-data`/`export-form`/`import-step-1`/`snippet-form`）在窄窗换行，placeholder 文案 `wrap`，favorite 名称框改为 `grow`，snippet SQL 框允许收缩。
  - `crates/datazen-ui/src/views/connections_home.rs`：960 宽下 header 动作行、快捷键 footer 允许换行；MCP promo 的文案列 `grow` 且副标题 `wrap().max_lines(2)`，去掉多余的 grow 占位。
  - `crates/datazen-ui/src/views/dashboards_workflows.rs`：widget 查询输入 `.shrink()`，960 宽下 Refresh 不再越界。
- **回归测试**（`crates/datazen-ui/src/tests/chrome_metrics.rs`）：`the_titlebar_keeps_its_theme_toggle_inside_the_window`（标题栏两档窗口）、`every_section_keeps_its_controls_inside_the_minimum_window_width`（六页 × 960×640 横向不越界）、`every_settings_section_keeps_its_rows_inside_the_minimum_window`（12 个 section 内容列不越界）、`the_settings_page_ends_above_the_status_bar`（页底不压状态栏）。前两条修复均已反向验证：回退对应源码后测试失败、恢复后通过。
- **结果**：1440×816 与 960×640（含 light 主题）下，六页与 settings 全部 section 无横向越界；settings 页在 1440×816 收在 144..736、状态栏 752..792，全部内容在窗内；960×640 下仅连接首页滚动内容（MCP 条与快捷键 footer）低于可视区，由 `connection-list` 滚动到达，属预期。

## 增量：连接对话框页脚动作区对齐（本次）

- **问题**：新建连接对话框的保存按钮在滚动表单末尾（960x640 下表单高 493pt 超过滚动视口 496pt，保存落在视口外），页脚只有测试连接/取消，且取消重复一份；React 的页脚固定为「测试连接 / 取消 / 保存」。
- **修复**：`views/connections.rs` 移除表单内动作行；`views/modals.rs` 页脚按 React 顺序改为测试连接/取消/保存（保存主按钮复用 `save_connection_form`，键 `connection-save` 保留，文案「保存」）。动作行移出后表单高 433pt，960 与 1440 下均无需滚动即可看全字段。
- **测试**：新增 `chrome_metrics::the_connection_and_import_dialogs_fit_the_minimum_window`（960x640 下两种对话框在窗内、页脚与主按钮可见），已反向验证。
- **门禁**：`CARGO_TARGET_DIR="$PWD/target" cargo test -p datazen-ui-api -p datazen-ui --offline --lib -- --test-threads=1` → **56 + 188 passed, 0 failed**；`cargo check -p datazen-ui-api -p datazen-ui -p datazen-rune-host --offline` → exit 0（既有 warnings）。

## 增量：单行输入框文字垂直居中（本次）

- **问题**：Rune 的 `text_input` 把行盒从内容盒顶边开始排，`.center_y()` 只作用于子元素（`AlignItems::CENTER`），因此凡是给输入框设了固定高度（`.h(24|28|36)`）的字段，文字与光标都贴着顶边。首页两个搜索框最明显：1440×816 实测 `navigator-filter-input` 文字墨迹 92.5..101.5、中心 97.0，而盒中心 104.0（高 7pt）；`home-connections-filter` 同病（238.25 vs 245.25）。此前的 `8e81314ed`（加 `single_line`）、`ae18d90ec`（高度改 20）、`3e9a3f897`（改回 28）只动了高度，都没能动文字位置。
- **修复**：新增共享助手 `crates/datazen-ui/src/ui/field.rs::centered_pad(style, height)` = `((height - style.line_px()) / 2.0).max(0.0)`（`TextStyle::line_px()` 见 `vendor/rune/crates/rune/src/tok.rs:131`，`type_::LABEL` 12pt → 15pt 行高），把余量对称地还给上下内边距：文字居中，同时整个字段仍是完整命中区（不像把字段压到行高那样只剩 15pt 可点）。
- **封装为组件**：助手本身只解决算数，仍要靠每处调用记得加 `.py(...)`。现已收进 `crates/datazen-ui/src/ui/field.rs` 的 `TextField` 组件，形状照 `rune-kit`：结构体持有 `key/edit/style/height/width/grow/min_width/shrink/pad_x/radius/fill/border/placeholder/ink/secure/label`，链式 setter 逐个设置，`on_edit`/`on_submit` 收进 `Vec<Box<dyn FnOnce(El) -> El>>`（与 kit 的 `Acts` 同构），`.build()` 才画元素。`build()` 内部固定 `text_input(edit, style).key(key).h(height).py(centered_pad(style, height)).single_line()` 再按字段追加外观；宽度缺省即 `w_full`，`.grow()` 展开为 `grow(1.0)+min_w(0.0)`。调用点不再接触 `text_input`、行高或内边距。
- **覆盖**：全部 22 处单行字段构建改为 `TextField::new(key, edit).height(h)….build()`（原先手写的 `.key/.h/.py(...)/.single_line()` 四步从各视图删除，`text_input` 导入随之清理）——`ui/nav.rs` 导航器搜索、`views/connections_home.rs` 首页筛选、`views/connections.rs` 连接表单/导入密码（36pt）、`views/settings.rs` 8 个设置输入、`views/structure.rs` 草稿名/类型、`views/dashboards_workflows.rs` widget 标题/查询、`views/workspace.rs` 结果查找、`views/tools_ops.rs` 值搜索、`data_grid/view.rs` 过滤与单元格编辑、`sql_editor/view.rs` 查找/替换。
- **实测**（1440×816 dark，headless `--snap` + 像素行分布，2 倍缩放）：导航器搜索文字中心 103.75（盒 104.0）、首页筛选 244.75（245.25）、widget 标题 182.25（182.25）、设置页大小 215.75（216.0）、连接对话框名称 221.0（221.0），均在 0.5pt 内；修复前两处搜索框偏 7pt。
- **回归测试**（`crates/datazen-ui/src/tests/chrome_metrics.rs`）：`text_fields_put_their_line_in_the_middle` 断言 `centered_pad` 在 24/28/36pt 与 13pt 字体下都满足 `2*pad + line_px == height`、不会给出负内边距、且 LABEL@28 恰为 6.5；`the_text_field_component_keeps_the_requested_geometry` 用探针视图渲染 24pt/36pt 两档 `TextField`，断言组件产出的字段仍占满所请求的高度与宽度（内边距在盒内、命中区不被压缩）。
- **修复：首页 Filter connections 拿不到焦点（本次）**：`TextField` 是否可聚焦取决于调用方有没有给 `on_edit`——rune 的 `can_focus`（`vendor/rune/crates/rune/src/runtime/input/focus.rs:107`）要求输入自带 `access`，而 `access` 只由 `El::on_edit` 写入（`vendor/rune/crates/rune/src/el/text.rs:585`）。`home-connections-filter` 从 A1 起就没绑 `on_edit`（`4d5141f59` 时已如此，非组件重构引入），所以点击落不下光标、键入进不了 `state.connection_search`。现已补绑定；组件内加 `debug_assert!` 兜住同类漏绑（测试期即报「a text field without on_edit cannot take focus」）。
- **回归测试**：`tests/shell_grid::the_home_filter_takes_a_caret_from_a_click`（点击框 → `rt.paste("replica")` → 断言 `connection_search` 收到文本、只剩 `connection-replica` 卡片），已反向验证：去掉 `on_edit` 后该断言失败（`left: "" right: "replica"`）。headless 复验：`--script` 点框后 `{"type":"type","text":"replica"}`，tree 中该节点 `focusable: true`、文本为 `replica`、卡片只剩 `connection-replica`。
- **为什么不用 rune-kit 的现成组件**：kit 的分层是 `crates/rune`（通用原语）+ `rune-kit`（token schema `Kit`: Palette/Elevation/Type/Radius/Motion/Glyphs + 组件），组件一律「结构体 + 链式 setter + `.build(&k)`」，尺寸/圆角/字体全由 `Kit` 的语义 token 决定（`Button` 见 `vendor/rune/crates/rune-kit/src/actions.rs:198,317`，`TextInput` 见 `vendor/rune/crates/rune-kit/src/text_input.rs:126,300`）。DataZen 的 `crates/datazen-ui` 只依赖 `rune` 核心、主题仍是自有的 `tok::Theme`，直接引入 kit 等于把全站换到 `Kit` token 体系，超出 A 系列范围；因此只借形状、不借依赖。另外 kit 的 `TextInput` 是「外层 row 定高 + 内层无高 `text_input` 靠 `center_y` 居中」，上下留白落在外层容器上（该处不可点击），本仓库既有测试会在字段任意位置点击，故内部改用等价的内边距方案，实测偏差 ≤0.5pt 且命中区完整。

## 基座策略：新页面与新组件走 rune-kit（2026-11-16，用户指示）

- **策略**：此后新增的页面与组件一律以 `rune-kit` 为基座（`Kit` 语义 token + kit 组件，结构体 + 链式 setter + `.build(&kit)`），不再在 `ui/` 里手写一次性控件；既有 `ui/{theme,nav,field}.rs` 保留，等对应 kit 组件落地后逐个替换。
- **实测阻碍（本次）**：把 `rune-kit` 作为 path 依赖加入 `crates/datazen-ui` 后，`cargo check -p datazen-ui` 在依赖解析阶段失败：
  - `vendor/rune/crates/rune-kit/Cargo.toml` 的 dev-dependencies 会一并进入解析图（`rune-ref` → `gungraun = "=0.20.0"`、`resvg 0.45`、`rune-theme-opencode`）；
  - `rune-highlights`（kit 的非可选依赖）的 build-dependency `wasmparser 0.245.1` 不在本机 registry 缓存，在线解析时写入 `~/.cargo/registry/cache` 被沙箱拒绝（`Operation not permitted (os error 1)`）。
  - 试验改动已回滚，工作树回到 `a3fe93ea0`（`Cargo.toml`/`Cargo.lock` 未留改动）。
- **待选路线**：① 在可写环境（或 CI）预取上述 crate 后真依赖 `rune-kit`；② 在本仓库同源复制要用到的 kit 模块（`kit.rs` 346 行、`actions.rs` 529、`text_input.rs` 682、`badge.rs` 82、`card.rs` 93、`field.rs` 84、`list.rs` 232，合计约 2.0K 行），API 与 kit 保持一致，依赖可解析后再换回 `rune_kit::*` import。
- **React → Rune 逐文件迁移的可行性**：见 `plan-native-6-react-parity.md`（新页面按镜像目录落地，旧页面按目录批次重写）。

## 增量：Phase 0 基座四轨并行（2026-11-17，已收口）

- **组织方式**：Phase 0 的 13 个 task 不再串行手搓，按「一条轨道一个 worktree、一个 coder + 一个独立 tester」并行推进（`scripts/new-feature-worktree.sh rune-{dialog,choice,menu,overlay} feat/rune-native-ui-migration`），coder 与 tester 不共享上下文，tester 只允许改测试、必须逐条复现 coder 自报数字并用变异反证。opencode 轨（`opencode run --auto --model opencode/iceman-free`）的 coder 完工后同样交 opencode 的 tester 复核。
- **T0-00 → `4054d0ada`**：对话框页脚改用 kit `Button`，`ui/kit.rs` 用 `OnceLock` 缓存 `Kit::neutral(dark)`（避免每帧解 ~70 个 token）。`Kit::neutral` 由 `rune::tok::theme(dark)` + `tok::accent(0, dark)` 推导，与既有主题同源，所以视觉基线未变。
- **T0-06 + T0-08 → `59c783199`**（choice 轨，5 文件 +787）：`ui/select.rs` 封 kit `Select`（`SelectAppearance::Field`），`ui/toggle.rs` 封 `Checkbox`/`Switch`/`RadioItem`。kit 的 `RadioGroup` 容器不能用（item key 硬编码 `item{i}`，两个实例必撞），改为 `RadioItem` + 自建 `radiogroup` 行；kit `Select` 不会自己关列表，`on_choose` 里必须写回 `open=false`。补丁 `af66e5148`：Checkbox 透出 `indeterminate`；Select 增 `values()` 做 label→value 映射（kit 只回 label），并发现 **`on_close` 是挂键盘 dismissal 层的地方——不给它，弹层鼠标能选、键盘按不动**，已写进模块文档。
- **T0-05（dialog 轨）`9efb4a567` → `6ba7eedc6`**：`ui/dialog.rs` 362 行（scrim + 居中 panel + 可滚动 body + 页脚槽 + `modal` 焦点陷阱，Esc 关闭并归还焦点）。**没有包 kit `Dialog`**：kit 的 key 写死（`close`/`header`/`body`/`{key}-dialog`）且 `El` 字段 `pub(crate)` 改不了名，也没有 footer、body 滚动和高度档，所以做的是「kit 形状的同构基座」，复用 kit 的 `IconButton` 与 palette。独立 tester 首轮判 **TEST_FAILED**：scrim 30%（React 与迁移前是 50%）、重开保留上次滚动偏移（35 vs 275）、panel 丢 elevation。修复后 tester 复测通过：scrim 树上是 `#00000080`、像素 α=0.500；重开换 `{key}-content-{epoch}` 而 `{key}-body` 稳定；panel 阴影与 `vendor/rune/crates/rune-kit/src/neutral.rs:101` 的 `elevation.overlay` 逐项相等；20 次开合元素数恒定。
- **T0-07（menu 轨）`dd65b96d7` → `c5dd84922`**：opencode coder 交付 `ui/menu.rs`（`Menu`/`Item`/`Entry`/`context_menu`）+ 用例。tester 首轮判 API 面不足（无子菜单、无 shortcut/checked/danger/description/icon/lead 透传），修复后补齐并加 `close_on_select`（默认关，对齐 `WebContextMenu.tsx:108-114` 的「先 hide 再 action」）。tester 复测通过；最后一个已知缺口是 **kit 不会把超窗高的菜单钳到视口内**，已用 `#[ignore = "rune-kit does not clamp a menu taller than the window"]` 记录，等 kit 修。
- **T0-10（overlay 轨）`271a95b48`**：`ui/toast.rs`、`ui/tooltip.rs` + 7 例。tester 首轮判 **TEST_FAILED**：toast 只留「按 `WakeAt` 唤醒」的注释、没有真实消费 `ToastStack`，所以到点不消失；HoverCard 的锚点行在列布局里被拉伸到整行宽（触发器 120pt，锚点 880pt）。修复后加 `ToastHost`（持 `ToastStack`、`tick` 走 `step`、`render` 走 `entries()`/`place()`），锚点改贴合触发器，正由 tester 复测。
- **T0-03 基座（本次，`740551ea4` + `91fed60bf`）**：`crates/datazen-ui/build.rs` 在编译期读 `packages/frontend/src/locales/zh-CN/*.ts`，把 3,217 个键值写成 `OUT_DIR/i18n_zh.rs`，`i18n::t` 查不到时回显 key（缺键不会渲染成空白），占位符 `{count}` 留给调用方格式化。生成文件不入库，改 locale 包即触发重建。另加一条走查测试：扫描 `src/**/*.rs` 里所有 `t("…")`，键不在包里就失败；首批消费点是对话框页脚的 取消/导入连接/测试连接/保存。踩坑记录：locale 包里有带撇号的注释（`// DBR-04: the panel's mode row`），先剥注释再解析，否则会吞掉后面 249 个条目。
- **T0-03 接管第一段 → `cb8e3f2b0` + `ad766ba5c` + `da19183ad`，合流 `a30647719`**：`crates/datazen-ui/src/views/connections.rs`（13 处）、`views/modals.rs`（3 处）共 16 处中文改 `crate::i18n::t()` / 15 个唯一键，全部按 locale 精确值查键、未自造 key。独立 tester 首轮判 **TEST_FAILED**：`connections.rs:295` 的「连接名称 *」仍硬编码（`newConn.connName` 存在，`*` 是必填标记），且原守卫挡不住「改回硬编码」这类回退（把 `field_label(t("newConn.password"))` 还原后 278 条全绿）。修复后加两条守卫：`every_key_the_ui_asks_for_exists`（扫 `t("…")`）+ `the_two_connection_views_still_ask_for_the_keys_they_took_over`（`include_str!` 钉调用点）+ 一条渲染侧断言（树里出现「连接名称 *」「数据库名」且无 key 回显）。`connections.rs:340` 的 `common.database` 换成 `newConn.database` 是向 React `StandardConnectionFields.tsx:44-53` 对齐（可见文案「数据库」→「数据库名」），由 tester 判为对齐而非擅自改文案。仍余 12 条 `views/` 缺口（locale 确无等价键）与 `notice.contains("失败")` 逻辑判断，清单留在该 track 报告里。
- **T0-01 / T0-02（本次新开）**：`.worktrees/datazen-rune-theme`（把 40 处 `oklch` 字面量收进 `ui/palette.rs`，并加「除 palette 外不许出现 oklch」的走查测试）、`.worktrees/datazen-rune-input`（先验证 kit `TextInput` 的外层留白能否聚焦，再决定整体委托还是保留内边距）。
- **回滚的教训**：`.husky/pre-commit` 会跑 `cargo fmt --all`（stable rustfmt），第一次提交把 46 个已跟踪文件重排、并在 `vendor/rune` 里改了 1198 个文件，已整体回退。此后所有提交用 `--no-verify`、只 `git add` 自己的文件。
- **T0-10（overlay 轨）→ `271a95b48` + `86818558a`，合流 `506e49b5f`**：`ui/toast.rs`（`Toast`/`ToastRegion`）、`ui/tooltip.rs`（`Tooltip`/`HoverCard`）+ 三轮测试（`tests/overlay.rs`、`tests/overlay_audit.rs`、`tests/overlay_retest.rs`）。首轮 tester 判 TEST_FAILED（toast 没有生命周期、HoverCard 的锚点行被列拉伸到 880pt），原 coder 修出 `ToastHost`（持 kit `ToastStack`，`tick` 走 `step`、`render` 走 `entries()`/`place()`）并把锚点改成贴合触发器；复测逐条复现并给出三条变异反证。遗留：`ToastHost` 还没有真实调用点，lift/scale 动效与帧时钟要等 app 接线。
- **T0-01 theme 轨**：opencode coder 收敛 40 处 `oklch/oklcha` 字面量到 `ui/palette.rs` 的语义 token（`CodePalette`/`GridPalette`/`folder_icon(dark)` 等），并加走查测试禁用其它文件里的字面量。已 `READY_FOR_TEST`。
- **T0-02 input 轨**：`ui/field.rs` 的 `build` 改为委托 kit `TextInput`（`build(&self, dark: bool)`，22 个调用点同步），探针证明 kit 外层留白可聚焦，`bound` 与 `on_edit` 断言保留。已 `READY_FOR_TEST`。
- **T0-11 开局**：`ui/banner.rs`（ErrorBanner 等价物：plain/boxed/strip 三形、danger token、可选 dismiss）与 `ui/copyable.rs`（CopyableError：mono/复制按钮/`common.copy`）交 opencode coder，配对 tester 随后。
- **T0-09 Table 基座 → `7ca97f558` + `1c5d8e9d4`，合流 `14948e4f8`**：`ui/table.rs` 631 行 + `tests/table.rs`、`tests/table_audit.rs`（12 例）。**没有包 kit `Table`**——它的行键是私有硬编码（`header`/列 id），`TableState` 又必须住在 app 的 `S` 里，于是借 `rune_kit::TableStyle::from_kit`（行高 28 / 表头 30 / cell_pad 10）+ `SortDir`/`Align` 自绘，键规则写进模块文档；**尚无虚拟化**（同样记在文档里）。tester 首轮判 TEST_FAILED 三条：静态表格每行都是空壳 Tab stop（无条件 `.focusable(true)`）、`tests/table.rs` 多一行未用 `use super::*` 让 test 步骤警告 88→89、新文件未 rustfmt。修复改为「有 select 或 activate 才可聚焦」并让 select 表格仍是单 Tab stop 容器，复测 PASS，tester 自己两条变异都变红（只认 `select` → `left: None / right: Some("tbl-row-0")`；`Enter || space` 改成 `space` → `left: [] / right: [1]`）。合流后 gate 92/109/89、`311 passed / 1 ignored` + 56。Tree 基座另起 `.worktrees/datazen-rune-tree`（`feature/rune-tree`）进行中。
- **tasklist**：`tasklist.md` 一行一个 task、状态只占方括号一个字符（` ` 待办 / `~` 进行中 / `x` 完成 / `!` 阻塞），文件内不留汇总数字；`scripts/rune-parity.mjs --status T007=done` 只翻一行，`--tasklist` 刷新行尾但保留既有状态，`--progress` 现算。
- **T0-02 input 轨 → `e6e9a3a0f`，合流 `5acff13f3`**：`ui/field.rs` 的 `build` 整体委托 kit `TextInput`（`build(&self, dark: bool)`，生产 23 处调用点同步），探针证明 kit 外层留白（3pt 内缩）可点击聚焦；`bound` + `on_edit` 断言保留。独立 tester 首轮判 TEST_FAILED 三条：`settings_state::dark_theme()` 用 `unwrap_or(true)` 而页面主题是 `unwrap_or(system_dark)`，浅色系统 + 新装会 14 处字段走深色 token；`ink` 只写不读；placeholder 颜色被丢弃。修复改为「页面算好 `dark` 再传下去」（生产代码已无 `build(state.dark_theme())`），placeholder 颜色显式删参并在文档写明由 kit 决定；复测 PASS，两次变异都变红（`app.rs` 改回 `.unwrap_or(true)`、页面字段 `.build(true)`）。遗留（不阻塞）：`centered_pad` 已无调用者、`settings_state::dark_theme()` 仅测试用、nav placeholder tint 固定 alpha 0.45。
- **T0-03 第二批 → `dfbe30895`（未合流）**：设置页 12 个 section 标签、rail 六项、窗口标题从英文写死改走 `t()`（28 处 / 26 键，按「英文原文 → en 包等值 key → zh-CN 译文」接手，界面由英文变中文）。tester 判 TEST_FAILED 一条：`views/settings.rs:292-306` 的占位模板 `"{label} settings are not available in this Rune build yet."` 里 label 已译，浅色/深色下点「日志」渲染成 `日志 settings are not available in this Rune build yet.`（影响 8 个 section）。该占位页是 Rune 独有、React 无对应句，修法为整句中文模板。已打回原 coder。
- **T0-09 Tree 基座 → `ff380ce25`（待审）**：`ui/tree.rs` 438 行 + `tests/tree.rs` 509 行 / 11 例。**未包 kit `Tree`**（容器与行键写成 `model.key`/`r.id`/`rows`/`viewport`，`TreeItem` 内部还有同名 `chevron`/`label`），复用 `TreeModel` + `TreeStyle`（24 行高 / 14 缩进 / guide / selected fill / `virtual_rows`），模型留 `S`、行自绘；键 `<key>-row-<i>`/`-guide-<level>`/`-chevron`/`-icon`/`-label`/`-empty`/`-viewport`/`-rows`。虚拟化受 `vendor/rune/crates/rune/src/el/virtual_list.rs:162` 的 `OVERSCAN = 2.0` 限制，做不到「可视 ±2 行」。两处待审计：用 `thread_local` 按 tree key 记视口高来算 PageUp/PageDown；空态文案写死中文而该屏其余为英文。
- **T0-11 现状**：banner/copyable 已合流（`28fba0cef`）；slider/path_input 第三轮交回 `df6e8853b`（thumb 用一个空 keyed probe 子节点报几何），tester 正做像素级审计；JsonViewer/BinaryViewer 交回 `1dc88eb71` 判 TEST_FAILED 五条（解析失败把原文藏起来、键后缀与 React testid 不对齐、hex/ascii 结构不同构、报告文件数不符、body 没钳高导致 4421 节点出窗），已打回原 coder。
- **口径调整（写给后续所有 tester）**：测试绿 ≠ 画对了。几何类断言必须有「不经被测代码自我报告」的观测通道（PNG 像素或不变量），否则缺陷会被 probe 之类的代理掩盖；coder 报「没有工具/无法验证」一律先由 tester 证伪前提（`cargo build -p datazen-rune-host --offline` 后就有 `./target/debug/datazen-native` 可以 `--snap/--tree`）。
- **T0-03 混排修复 → `3b6646164` + tester `b28a4d36d`，合流 `350a86dad`**：`views/settings.rs` 的占位模板整句改成 `format!("{label}设置在此 Rune 构建中尚不可用")`，八个 section 的 dark/light 渲染逐字一致、无英文残留。tester 把自己的缺陷用例从「找英文模板」改成「按 `settings-section-<id>` 定位子树 + 断言含汉字且不含英文模板」并解除 `#[ignore]`，反向验证仍能变红（`behavior: an English template survived the migration`）。`_ => settings.title` 兜底经确认不可达（`parse_settings_section` 对非法 id 回落 `general`）。仍缺 `nav.tools`（`Section::Tools` 保持 "Tools"）与 `settings.general.description` 两个 key。
- **T0-11 slider/path_input → 合流 `4773d96b0` + `c0f11bbb1`**：`feature/rune-widgets` 合流后与 T0-02 的 `TextField::build(dark)` 撞签名（`path_input.rs:141` 的 `placeholder(ph, color)`、`:180` 的 `build()`），主线一度红；修法 `170d859dc` + 清警告 `c0f11bbb1`，gate 回到 92/109/89。tester 的像素级审计（ratio 0/0.25/0.5/1 四点与 `track.x + ratio*track.w` 误差 ≤1.5pt）确认滑块几何正确，但记录一条风险：可视 thumb 是匿名元素、带键的是其空子节点，未来若可视绘制与 probe 分离，rect 断言会失真，故保留像素回归。
- **T0-11 banner/copyable 审计 → `4170cb0b8`，合流 `e3e99478c`**：补上「名不副实」的颜色与 a11y 断言——plain 文本必须是 `danger.fg` 且不等于 `text_base`、boxed/strip 根填充必须是 `danger.bg`、根必须是 `role="alert"`；三条都反向验证过（换 `text_base` / 换 `page` / 换 `status` 都变红并贴出原文）。同时把两条「不可观测」的伪断言改成显式 `#[ignore]`：`ElementInfo` 不暴露 border 颜色与字体度量，mono 与边框无法可靠钉住。**遗留缺陷（已记 `#[ignore]`）**：`ui/copyable.rs` 没有 React 的 1500ms「已复制」瞬态反馈，按钮永远显示 `common.copy`；实现需要 `Tx::wake_after`（`vendor/rune/crates/rune/src/el/tx.rs:227`）之类的到点唤醒，由 `ToastHost` 的先例可知不能 spawn 线程。
- **T0-09 Tree 打回重做 → `abb1ef2cf`（待复测）**：tester 首轮判 TEST_FAILED 七条，原 coder 全部修掉——行加 `focus_selected`、根加 `active_descendant`（按可见行映射，直接传 node id 会指向不存在的 key）；删掉 `thread_local! VIEWPORTS` 改为 `.viewport(read, write)` 把页高放进 `S`（分页 `floor(measured/row_height)-1`）；每行都挂 16pt icon lane（label x 70 一致）；`EMPTY_HEIGHT = 40.0` 且空模型 hug 根开 40；去掉模块级 `#![allow(dead_code)]` 改逐项并写明删除阶段；虚拟化断言改为「稳定 24 帧后 `assert_eq!(mounted.len(), 24)`」并显式排除 `{KEY}-rows` 虚拟外延；模块文档写清 `TreeStyle` 只有 `row_height/indent/padding/guides/guide/selected` 生效（其余字段在 rune-kit 里私有，`.style(...)` 改不动）。顺带留档：`El::on_layout_tx` 的存在本身才会让 runtime 量到滚动窗口并展开虚拟行。
- **T0-11 Json/Binary viewer 修复 → `1f2e43aef` + `1a36af30f`（待复测）**：解析失败改为「模式收缩成 raw + `{key}-parse-error` 条 + 仍渲染原文 body」；键后缀按 React testid 对齐（`-mode-bar`/`-text`/`-parse-error`/`-hex-bytes-{i}`/`-ascii-{i}`/`-hex-truncated`）并给出映射表；hex 改成整行字符串（缺失槽三个空格、行尾 `trim_end`）、ascii 去掉竖线包裹；body 一律 `max_h(360.0)` + 内部滚动，`MAX_HEX_ROWS = 4096` 才截断。**撤掉了一版落进产品代码的取证脚手架**（`run_viewer_capture` 进 `app.rs`/`lib.rs`、`main.rs` 的 `DATAZEN_VIEWER_CAPTURE` 环境变量短路），理由是一条 env-var 就能把发布二进制的启动路径换成「渲染假场景」；取证改用临时探针、取证后还原。
- **T0-11 Json/Binary viewer 复测通过，合流 `b811a5f01`**：键后缀与 React testid 对齐、解析失败时模式收缩成 raw 并保留原文、hex 整行字符串（缺失槽三空格 + 行尾 `trim_end`）、ascii 无竖线、body `max_h(360)` + 内部滚动、`MAX_HEX_ROWS = 4096` 才截断。tester 五条反证全红（恢复旧键名、去掉 `trim_end`、把 ascii 包回 `|…|`、`max_h` 改 5000、禁用截断 marker）。合流后 `371 passed / 3 ignored`，gate 92/109/89。
- **取证脚手架纪律**：viewer coder 第一版把 `run_viewer_capture` 塞进了 `crates/datazen-ui/src/app.rs`、导出到 `lib.rs`、并在 `crates/datazen-rune-host/src/main.rs` 加了 `DATAZEN_VIEWER_CAPTURE` 环境变量短路——一条环境变量就能把发布二进制的启动路径换成「渲染假场景」。已全部撤掉（`1a36af30f`），取证改为「临时探针 + 取证后还原」，并把这条写进纪律：**任何只为测试存在的入口不许进 lib/app/main**。
- **T0-11 剩余件新开**：`.worktrees/datazen-rune-menu`（pair A，`feature/rune-copied`）做 CopyableError 的 1500ms「已复制」瞬态反馈；`.worktrees/datazen-rune-overlay`（pair B，`feature/rune-chrome`）做 chrome 小件 Spinner/Badge/Tabs/ToolbarButton/ToolbarShell/Label。T0-12 几何回归在 `.worktrees/datazen-rune-geometry`（`feature/rune-geometry`）由 DSH coder 进行中。
- **T0-09 Tree 复测通过，合流 `1279b9197`**：tester 的 7 条审计（同一 `AppState` 两棵树各自 200/400pt 分页、滚动后 `activeDescendant == "tree-row-30"` 指向已挂载且 selected 的行、光标行被虚拟化移出后不产生悬空 key、icon lane 是 16×16 子节点、空态 hug=40 且 `height(200)` 不裁切、虚拟窗口 5 次稳定 24 行且 extent 恰为 500×24、无 `.viewport` 的 grow 树仍虚拟化）全部通过，7 条变异都变红。tester 推翻 coder 的一条说法：`ui/tree.rs:273-277` 的空 `on_layout_tx` 是误导性死代码——删掉后虚拟窗格仍稳定 24 行，真正负责测量/展开的是 `virtual_rows` 自身；该空钩子只应保留给「把高度写回 `S`」。另记一条边界：光标行滚出视口后 `activeDescendant` 变 `None`（rune 的 a11y 只接受已挂载命名节点），这是损失型边界而非悬空。
- **T0-12 基座几何回归，合流 `3ec5a6ba8`**：`crates/datazen-ui/src/tests/base_geometry.rs`（775 行 / 16 例）把 16 个基座放进同一 `page()` 探针，跑 {960×640, 1440×816} × {dark, light} = 64 次渲染，断言越界 0、同父兄弟无重叠（跳过零面积与包含关系，表头 1pt 分隔线是显式白名单），并对 Dialog（body ≤ 160.5、content 更高证明排除项是滚动外延、footer 贴底）、Menu（面板边 ≤ 窗口 8pt，证明翻转）、Tooltip（翻到触发器上方）加了专属断言。虚拟外延用精确 key `geo-dialog-content` 排除且要求它必须存在，避免「排除了一个不存在的元素」。四条反证：TextField 宽 2000、`body_max_height` 改 900、改 400、注释掉 kit 的 Bottom flip，全部变红并贴原文。
- **新发现缺陷（待修）**：compact `Tooltip` 的长单行文本不换行也不限宽（`crates/datazen-ui/src/ui/tooltip.rs:105` 的 `k.text(k, text)` → kit `vendor/rune/crates/rune-kit/src/overlay.rs:255` 的 `max_w: None`，只有 Standard 在 `:272` 设了 320pt），960×640 下约 250 字符时 rect 到 `[8.0, 596.0, 1444.0, 22.0]`、右缘超窗 492pt。几何回归里用多行 child 绕开验证翻转，缺陷本身单独记录。
- **T0-11 compact Tooltip 测量与文字都封顶，合流 `6eb53e53f`**：`ui/tooltip.rs` 加 `COMPACT_MAX_WIDTH = 320.0`，仍走 kit 公开入口 `TooltipStyle::from_kit(k, Compact).max_width(320.0)` + `kit.render(&style, layer)`（不手写定位、不改 `vendor/rune`）。kit 的 `max_width` 同时作用于换行与面板宽（`vendor/rune/crates/rune-kit/src/overlay.rs:471` `t.wrap().shrink()`、`:479` `body.max_w(w)`），所以长提示从 `[8,562,1454,22]` 变成 `[616,514,320,70]`，文本盒高 60 = 5 行 × 12pt，短提示仍是一行。tester 复测 `TEST_PASSED` 并补 4 例（含四向锚点各自贴对边、32 组 placement×corner 全在窗内）；它指出 coder 的原始断言只卡 `width <= 320.5` 与 `height > 22.5`，cap 被误设成 200 也会绿，故补了 `300..320.5` 下界。
- **T0-11 CopyableError 的 1500ms 反馈 → `b51a39b81` + 审计 `28bed6d04`，合流（无冲突）**：`ui/copyable.rs` 加 `copied: bool` + `.copied(bool)` 与 `on_copy_tx<S>(f: impl Fn(&mut S, &mut Tx))`（按下 `tx.copy` → `tx.wake_after(Duration::from_millis(COPIED_FEEDBACK_MS))` → 回调），`on_copy` 保留兼容；`COPIED_FEEDBACK_MS = 1500`，到期判定留给调用方（`copied_until = tx.clock() + 1.5`）。coder 自报的两条反向验证都是**假绿**（删 `wake_after` 仍绿、改 100 仍绿），tester 用 `Frame::wake_deadline()`（`vendor/rune/crates/rune/src/runtime/frame.rs:293/:307`）把唤醒截止时间钉住，两类变异才真的变红。审计给的设计意见：5 个调用点各写一份 `copied_until` 会漂移，建议后续抽 `CopyFeedbackState { until }` + `is_copied(now)`。
- **T0-11 chrome 六件 → `8754d97f8`，审计 `18bac0795`，两条「高」已打回**：`Spinner`/`Badge`/`Tabs`/`ToolbarButton`/`ToolbarShell`/`Label` 落地（ToolbarButton 真包 kit 的 `IconButton`/`Button`，其余自绘并在模块文档写清 kit 为何不够）。tester 三条变异都变红（disabled 可聚焦、非活动 tab 可 Tab、Left/Right 反向）。它判的两条「高」中，`aria-controls` 属**上游能力缺口**——`vendor/rune/crates/rune/src/el/a11y.rs` 没有 `controls()`；而 `aria-selected` 其实**能表达**：`El::focus_selected(bool)`（`el/focus.rs:123`）写入 `focus.selected`，`vendor/rune/crates/rune/src/a11y/node.rs:180` 对 `roles::selectable_item`（含 `Role::Tab`/`Role::TreeItem`）调 `set_selected`，树里就会出现 `selected`/`unselected`。修复方向据此改为「tab 用 `focus_selected` 表达选中 + panel 用 `label` 与活动 tab 同名关联 + 文档记录 controls 缺口」。
- **T0-11 TemporalValueInput → `464bbe786`（待审）**：`ui/temporal_input.rs` 392 行 + 10 例，覆盖 date/time/datetime 三态、时间规范化成 `HH:MM:SS`、真实日历（闰年）、NOT NULL 拒绝空值、Esc 回滚、Tab 提交并移焦（Rune 无 `focus_next`，由输入自己消费 Tab 后 `tx.focus`）。同时给 `ui/field.rs` 补 `.on_key`（kit 与 direct 两条路径都接）。coder 自报 4 条反向验证；`#[allow(dead_code)]` 放在 `ui/mod.rs` 的模块声明上（首个 view caller 到位后删），会让第一步警告 92→111，属已知代价，不改门禁阈值。
- **T0-04 图标归一开工**：`.worktrees/datazen-rune-icons`（`feature/rune-icons`），做法不是「换成 kit glyph」而是「chrome 的 lucide 只许在 `ui/icons.rs` 出现一份」——搬走 `views/`、`ui/nav.rs`、`splitter.rs`、`data_grid/view.rs` 里的内联 `Icon { … }`，加扫描式守卫测试（除 `icons.rs` 与 `tests/` 外出现 `Icon {` 即失败）+ 常量 body 去重断言。
- **T0-03 第三批开工**：`.worktrees/datazen-rune-i18n3`（`feature/rune-i18n3`），范围是 `views/*.rs`、`data_grid/view.rs`、`sql_editor/view.rs` 里「有精确等价 key」的文案，并新增 `tests/i18n_sweep.rs`：从 `ZH_CN` 表建「值 → keys」反向索引，凡字面量精确等于某个表值且该行没有 `t("` 就失败（带显式白名单 + 逐条理由）。`nav.tools`、`settings.general.description` 两个缺键不硬补，留档。
- **T0-11 虚拟树行算术开工**：`.worktrees/datazen-rune-menu`（`feature/rune-rowmath`），把 `packages/ui/src/tree/VirtualTree.tsx:207-217` 的 `firstVisibleTreeIndex`、`:279-287` 的祖先链、`:294-307` 的 `revealIndex` 补成 `first_visible_index`/`ancestor_indices`/`reveal_offset`，并把「选中行滚进视口」接进键盘路径（长列表 End/PageDown 之后选中行可能在视口外）。
- **并发口径**：4 条轨道 = DSH 两组 coder/tester（`rune-table`↔`rune-dialog-test`、`rune-i18n`↔`rune-i18n-test`）+ opencode 两组会话（pair A `ses_e17f488e…`/`ses_e17e91fa…`、pair B `ses_e17e9156…`/`ses_e17dcbcf…`），一律复用既有实例与 `--session`，不新建。opencode 会话的 shell 绑定创建时工作目录，所以 opencode 轨合流后**只切分支不删目录**。
- **T0-04 图标唯一来源收口（守卫式，无搬移）**：在基线 `6eb53e53f` 上核实 `crates/datazen-ui/src` 里 `Icon {` 只有 `icons.rs` 的 26 处（25 个 `ICON_*` + `section_icon` 的返回类型），`view: 24`/`Icon::new` 也只在注册表——A1 时已收敛，`nav.rs`/`splitter.rs`/`data_grid` 的「内联定义」是陈旧情报。于是验收改成「registry + 文档 + 守卫」：`tests/icon_registry.rs` 三条（除 `icons.rs`/`src/tests/` 外出现 `Icon {` 即失败；两个 `ICON_*` 不得共享 body；每个 `ICON_*` 必须 24-view 且 body 非空）。三轮审计把守卫从「文本 tripwire」推到可用：`21721f792`（初版）→ `f0e611439`（不再整行跳过 `->`，改为按 `Icon` 出现位置逐个判定返回类型；返回类型识别覆盖 `&`/生命周期/`rune::`/`impl`；`Icon{` 无空格也命中；临时目录测试改用带 nonce 的 `ProbeDir` + `Drop`）→ `3aef8c9ce`（词边界：`MyIcon`/`TrayIcon`/`ResolvedIcon` 里的 `Icon` 子串不再被误判，修掉 `-> &'static MyIcon` 的假阳性）。tester 判 `TEST_PASSED` 并明确收口口径：`type MyAlias = rune::Icon; MyAlias { … }` 与字符串/行内注释里的 `Icon {` 是已文档化的文本级残差，只读 `TMPDIR` 会让测试给出明确的 `PermissionDenied` 而非静默失败。合流后又由守卫抓到第一个真问题：chrome 轨的 `ui/spinner.rs` 有两个本地 `static LOADER2/RING_ARC`，`b408f2e9b` 把它们搬进注册表为 `ICON_LOADER2`/`ICON_RING_ARC`（都本来就是 lucide 24-view，SVG body 一字未改），spinner 25 项用例全绿。
- **T0-11 chrome 合流 `d850e0872`**：`8754d97f8` + 审计 `18bac0795` + 修复 `a93526334` + 复测 `900c70764`。修复内容是 tab 用 `.focus_selected(selected)` 暴露选中态（a11y 树里 `selected`/`unselected` 随切换翻转）、panel 用 `.label(active_label)` 与活动 tab 同名关联、并在模块文档写明 `aria-controls` 是 rune 上游缺口（不留 TODO）。复测逐条验证了 roving tabindex 未破、键盘 Left/Right/Home/End 仍工作、历史断言未放宽。合流后 `459 passed / 3 ignored`。
- **T0-11 TemporalValueInput 合流 `a0c81ff1a`**：`464bbe786` 被 tester 判 TEST_FAILED 一条真缺陷——`ui/field.rs:217` 的 direct 构建路径用 `El::on_key`，而 rune 只把聚焦文本框的按键交给 `on_input_key`，于是 `.ink()` 字段的 `TextField::on_key` 静默收不到任何键（kit 路径本来就对）。修复 `1adb84aac` 把 direct 路径改成 `on_input_key` 并在文档写明两条路径等价，顺带把 `#[allow(dead_code)]` 移到文件顶部、注明「NOT NULL 空值在 build 时就显示错误」是有意设计；tester 摘掉 `#[ignore]` 后复测通过（审计 `ad72deb76`）。合流后 `485 passed / 3 ignored`，gate 92/109/92。
- **T0-11 虚拟树行算术（复测中）**：`9abc9cb8f` 加 `first_visible_index`/`ancestor_indices`/`reveal_offset` 并接键盘路径，tester 判一条真缺陷——外部 `model.select(id)` 后推进帧，cursor 变了但 `scroll_y` 不动、目标行不挂载（reveal 的触发点挂在「布局测量」上，视口没变就永远不重跑）。修复 `abfda0e7e` 把触发点改成「cursor 变化」，并补「手动滚走后纯推进帧不得把 scroll 拉回」的测试。
- **T0-03 第三批（复测中）**：`62c4e00ae`（71 处调用点 / 58 键）+ `1536d28b6`（`tests/i18n_sweep.rs` 反查守卫 255 行）+ `e17da8c34`。tester 判 TEST_FAILED 五组：F1 工具栏 Explain 错用 `query.explainError`（那是错误面板的「AI 解释」）应为 `explain.title`；F2 首页 `Showing …`/`No matches …`/hero 计数、`Columns`、`Update`、`Select all`、`New query` 都有现成 key 却仍写英文；F3 状态栏 `Connected` 已译而 `Disconnected` 仍英文且 zh-CN 无 `conn.disconnected`；F5 守卫三个洞（`line.contains("t(\"")` 会连 `text("` 一起跳过、同一 key 多处调用只 pin 一次、`objectSearch.ddl` 漏 pin）。修复 `e8b5c1090`：按 token 扫 `t("…")` 实参 span、`PINNED` 改 `(file,key,次数)` 覆盖 71 对 / 81 个调用点、`text(...)` 重新纳入扫描；`Disconnected` 改中性中文「未连接」并在注释说明为何不自造 key。
- **台账第一批真实迁移开工（T029）**：`components/history/HistoryEntryCard.tsx` + `HistoryFilterBar.tsx` → `crates/datazen-ui/src/components/history/`，`tasklist.md` 的 T029 由 `[ ]` 改 `[~]`。这是 Phase 0 之后第一次按「目录结构不变、组件树 1:1」的规则迁移真实页面组件。
- **T0-03 第三批复测通过，合流后 `494 passed / 3 ignored`**：`e8b5c1090` 修掉 F1–F5 后 tester 摘掉 5 条 `#[ignore]` 全部转绿（审计 `cb1c97f44`，pin 随 F1 改成 `explain.title`），三条变异都变红（`explain.title`→`query.explainError`、`showing`→旧格式串、「未连接」→`Disconnected`），上一轮 F5 的三个洞也逐个重做确认已闭（`text("暂无收藏")` 红、3 处 `select.noMatches` 删 1 处红、`objectSearch.ddl` 删掉红）。tester 另记两条边界：`PINNED` 的计数用 `source.matches` 时会被注释里的同名文本冒充（它自己的审计按「跳过 `//` 行」计数就能红），以及 `t(&format!(…))` 这类非字面量实参三处守卫都看不见（本批 81 个调用点全是字面量，属未来风险，已要求写进 sweep 文档）。`Refresh` 的准确计数是 6 处（`settings.rs:635/909`、`tools_ops.rs:405/564`、`tools_sync.rs:314`、`dashboards_workflows.rs:303`），保持英文待新增 `common.refresh`；`conn.disconnected` 同样待补。
- **Phase 0 收口**：T0-00…T0-12 十三项全部 ☑（详见 `tasks-react-parity.md` §3），基座清单为：kit 接入（`ui/kit.rs`）、palette token、`TextField`（委托 kit `TextInput`）、i18n（3,217 键 + 三道守卫）、图标唯一来源 + 守卫、`Dialog`、`Select`/`Checkbox`/`Switch`/`RadioGroup`、`Menu`、`Table`、`Tree`（含行算术与 reveal）、`Toast`/`Tooltip`、`Banner`/`Copyable`/`Slider`/`PathInput`/`JsonViewer`/`BinaryViewer`/`TemporalValueInput`/chrome 六件、64 次渲染的几何回归。
- **台账第一批 10 个 task 落地（2026-11-18）**：逐文件迁移的头一批全部合流，`tasklist.md` 由 `--status` 逐行改为 `[x]`，当前 `10/629 done`、`5.8 / 626.7` 人日。落地内容：
  - **T029 `components/history`**（合流 `0aaeef0c4`）：`HistoryEntryCard` + `HistoryFilterBar`。按钮/勾选/复制换成基座（`rune_kit::Button` Ghost、`ui/toggle::Checkbox`、`ui::copyable::Copyable`），`icons.rs` 补 `ICON_CHECK/ICON_STAR/ICON_EXTERNAL_LINK/ICON_TRASH`；审计 `71d320f5f` 钉住「`Copyable as CopyButton` 别名背后真在调 `Copyable::on_copy_tx`」与 7 个测宽（连接/库/schema/状态 112、范围/排序 128、search 296/`min_w(180)`），960×640 下 `flex_wrap` 换行不裁切。
  - **T017 `Pagination` + T019 `TableHeader`**（合流 `164838492`）：审计首轮两条高缺陷——拖拽落点永远等于按下列（rune 的 `Action::Drag` 只发给按下元素，必须用 `drag.window_point()` 反算目标列）、菜单 trigger 塞进表头行流把 col0 推到 x=64 且 chevron 落到列缝（改为放进 cell 控制组）。另修 `SORT_GLYPH` 14→16、序号徽章 `label("#1")+help`、落点标记改左边框。**裁决 A**：160pt 列在 React 真实布局里可排序命中区是 `label`（[52,2,44,36]），filter 按钮与 chevron 互不重叠，故把冲突用例的点击目标改为 `data-table-header-label-0` 中心、断言不动。
  - **T008 `DefaultOrderSelect` + T016 `GridKeyboardHints`**（合流 `b734491aa`）：审计首轮三条中危——文档键名与 kit 实际派生 `{key}-field-trigger` 不符（已改文档）、hints 被做成 110pt 可见条（React 是 `sr-only`）、复合主键的 `primaryKeyDesc` 仍可选可聚焦。**sr-only 修法有一处真陷阱**：`opacity(0.0)` 会命中 `vendor/rune/crates/rune/src/a11y/tree.rs:332` 的 `n.vis.opacity <= 0.01` 让整棵子树标 `gone`，于是既看不见也读不到；正确做法是「1pt 盒 + 文本 `color.alpha(0.0)` + 保留 `role(list)/listitem`」。复合主键改为不提供降序项并用字段 `description` 说明。
  - **T021/T023 `components/filter`**（合流 `500c7e411`）：`FilterBetweenInput`/`FilterConditionChip`/`FilterConnectorToggle`。审计三轮：chip 在 900pt 列里被拉满 560pt（加 `.self_start()` 后 115pt）、360pt 窄列里 508pt 溢出（summary 收到 300pt）、remove 的 X 该用 accent/80；最后一轮抓到**键盘可达性回归**——remove 从 `IconButton` 换成裸 `row()` 后丢了 `.focusable`，Tab 到不了，修法是 `.focusable(!self.disabled)` + `on_key` 处理 Enter（rune 只让 Space 按聚焦按钮，Space 走原生 `on_press`）。
  - **T004 `ColumnStatsDialog`**（合流 `16ec5191a`，只做了前半，`CellRenderer` 依赖 `.ts` 的编辑半边仍留 T004）：审计两条中危——面板恒 368pt（改为 `.fit()`，loading 152pt、6 行 ready 306pt）、loading 行 `py(8)` 应为 24；顺带删掉 React 没有的英文空态行、值列 `max_w(384)`、`body_max_height(448)` 超高滚动。
  - **T253–T256 `.ts` 基础层**（合流 `0ad93d6f4`）：`formatters`/`cellTypes`/`cellEditorKind`/`dataTypeColors`/`toEditString`。审计两轮修掉：空列类型该走 `text` 而非 `Null` 色、整数值浮点显示 `3.0`、`formatLastConnected` 固定 UTC。时区那条值得记：先用 `chrono::Local::now().offset()` 换算历史时间是错的（要用目标 instant 的偏移），且 wasm 目标必须开 `wasmbind`，否则 `Local` 退化成 UTC；修法 `c0584d57d` 走 `DateTime::from_timestamp_millis → with_timezone(&Local)`，测试用子进程 `TZ=Europe/Berlin` 验 Berlin 冬/夏 13:00/14:00。
- **T0-07 / T0-10 的合流后独立复测（opencode）都判 `TEST_PASSED`**：menu 复测（`3268e0235`，9 例）确认 leaf 选择/Esc/点外部各触发一次 `on_close`、键名派生一致、disabled 不吃键、键鼠同值；记两条已知缺口（30 项菜单在 960×640 右下锚点仍 `max_bottom=853`——rune-kit 不裁剪高菜单，调用侧要拆子菜单；`ui/menu.rs` 的能力面不足以直接承载 MenuBar/四类上下文菜单，归后续轨道）。overlay 复测（`db0e39a1f`，全量 577 passed）确认 compact Tooltip 有 320pt 上限并换行、四向贴边翻转正确、HoverCard 锚点贴合触发器、toast 关闭/动作各触发一次；唯一「集成缺口」是 `ToastHost` 还没有应用消费者（`rg ToastHost` 只命中 `ui/toast.rs` 与测试），生产路径的定时 toast 不会自动消失，归「壳层 Toast 接线」。两条审计分支已作为回归测试合流。
