# Rune 精简交接 · 第 265 轮

交接日期为 2026-12-31。分支为 `refactor/rune-simplify`，本轮（265）基线与父提交为 `6b787d552`。下一轮为 266，第 270 轮做下一次 Tauri 0.3.0 对照。代码减半目标仍在进行。

## 从干净检出开始

先检查当前分支和本地改动。使用独立检出时执行以下命令。统计需要基线提交，浅克隆请先补齐历史。

```sh
git fetch origin refactor/rune-simplify
git switch refactor/rune-simplify
git pull --ff-only origin refactor/rune-simplify
git submodule update --init --recursive vendor/rune
git -C vendor/rune rev-parse HEAD
git cat-file -e '3ce27c4cf1^{commit}'
python3 scripts/rune-loc/audit.py
cargo build --locked -p datazen-rune-host --bin datazen-native
```

子模块应为 `10a7c6727db4dacc20eae98780d3a8aef454bc2a`。保留 Cargo.lock 和各平台的特性组合。构建、字体和截图步骤见[原生构建指南](../../development/rune-migration/building-native.md)，配置隔离见[原生宿主说明](../../development/rune-migration/native-host.md)。

## 生产代码基线

| 范围 | 3ce27c4cf1 | 第 265 轮 | 第 264 轮 | 第 263 轮 |
|---|---:|---:|---:|---:|
| datazen-ui | 318,427 | 219,511 | 219,509 | 219,533 |
| datazen-ui-api | 75,553 | 29,078 | 29,078 | 29,078 |
| datazen-rune-host | 78,298 | 75,420 | 75,420 | 75,420 |
| 三项合计 | 472,278 | 324,009 | 324,009 | 324,031 |
| 加上其他 crate 的净增量 | 472,278 | 326,441 | 326,441 | 326,463 |

其他 crate 的变更文件维持 12,521 行（+2,432）。累计减少 145,837 行（30.879%），还需减少 **90,303 行**。两个口径都必须不超过 236,138 行。本轮（265）指标净持平：`select_slot!` 宏把五处 select 槽位收口为一处模板（统一性收益），宏定义新增与站点删减相抵。264 表格的 datazen-ui 219,509 与其三项合计 324,009 不自洽（按分项应为 324,007），本轮以当前 audit 实测为准。

[统计入口](../../../scripts/rune-loc/audit.py)需要 Python 3.9+、Git、tar、Cargo 和基线历史。它读取当前工作树，包含未提交的 Rust 源码。独立的 [Rust 计数器](../../../scripts/rune-loc/src/main.rs)用 syn 排除测试项和测试模块，忽略空行和行首双斜杠注释。它不展开宏，块注释和仅有定界符的行可能计入。请沿用同一口径，不靠改格式、挪文件或删测试达标。

## 第 265 轮完成的工作

1. **`select_slot!` 宏收口五处 select 槽位**。`ui/select.rs` 新增 `select_slot!`：一条声明同时生成"哪个 select 打开"的 `pub enum`（含 derives）与该节状态上的 `toggle_select`/`close_select` 方法对（内部走 `toggled_menu`）。迁移全部五个同构站点：`TableDataSelect`（table_data_settings_section.rs）、`SectionSelect`（value_presentation_settings_section.rs）、`EditorSelect`（value_presentation_rule_editor.rs）、`MemorySelect`（memory_section_state.rs）、`WidgetEditorSelect`（widget_editor_drawer/state.rs）。键、像素与行为不变（生成的代码与原手写逐字等价）；`settings_content_state.rs` 的 `SettingsSelect` 因其 `close_select` 额外清理四个字段而保持手写，`open_contribution_select` 是 `Option<String>` 动态槽不合形态，均不迁移。指标净持平（66 行增 / 66 行删），收益是"一处模板、五处实例"的统一性。
2. **下一步清单预估校正（防止后续轮次空转）**。本轮逐文件核实了旧预估，结论：机械合并果实已尽，大项需要真正的设计轮。SectionFetch 的"12+ 份"并非同构——`native_skill_inventory.rs` 是 Receiver 面板（epoch/sequence/pending），`native_ai_context_settings.rs` 是直接同步读，无法一个泛型通吃，重估 200-300 行（原估 450-550 偏高）；ReviewedWrite 六份各有协议细节（如 `native_time_display_live.rs` 的 bespoke route_serial/review/notice），重估 150-250 行（原估 350-450 偏高）；`run_history_drawer` 的 FetchState 合并净约 0；`query_favorite_ui` 的 ScopedRead 是 Lease/generation 模型，不合 FetchState；`native_delete` 配方迁移净 +6；`driver_settings` 循环内三件套已核实为 Rc 统一形态，无可省。
3. **Tauri 0.3.0 对照顺延**。原定本轮的 28 组截图对照需要 macOS 实机（沙盒为 Linux，无此能力），顺延到有 macOS 的机器执行，仍按第 270 轮做下一次对照。已迁对话框核对要点不变（`*-body/-message/-message-row/-message-wrap` 基座容器键为已知新增，其余像素应一致）。

## 第 264 轮完成的工作

1. **CompactReview 配方 + 三个 data-cleanup 对话框迁移**。`ui/confirm_dialog.rs` 的 `ConfirmRecipe` 新增 `CompactReview`（512 宽、fit body 180、BODY 字号消息、无字形、small 32pt 页脚对且无 Enter 激活），页脚尺寸由新助手 `footer_button` 按配方选择（small/large）。迁移了 behavior_live 家族全部三个对话框：`data-cleanup-workflow-confirm`（behavior_live.rs）、`data-cleanup-query-confirm` 与 `data-cleanup-both-confirm`（retention/controls.rs），键与像素保持；顺带退役了只被它们使用的 `control()` 助手与 `CLEANUP_CONFIRM_WIDTH` 常量。
2. **沙盒事故与恢复（重要教训）**。沙盒 11:15 被回收后，`/home/z/projects/datazen/repo` 实际解析到 `/home/z/my-project/repo`（回收过程把真实目录放在 my-project 下）。误删 my-project 侧目录 = 删掉真实仓库（含未提交编辑）。已恢复：重新克隆（远端 `2ee05edfa` 完好）、子模块、身份与凭据，并从上下文重放全部编辑。**教训：任何删除前先 `readlink -f` 确认真实路径；沙盒回收后先检查 projects → my-project 的链接关系再动手。**

## 第 263 轮完成的工作（验证轮）

在 262 轮修复 host 测试目标编译损坏后，全量重跑并记录了真实基线数字，**结论：未发现任何真实代码回归，所有失败均为环境所致**。

1. **host 单测真实数字**：587 项，**427 通过 / 152 失败 / 8 忽略**。152 个失败的根因已定位：host 持久层（`binary_file_save.rs` 的 `publish`）用 Linux `O_TMPFILE + linkat` 做原子无覆盖写入，并按设计对不支持的挂载 fail-closed；本沙盒所有文件系统（overlayfs 与 /dev/shm 的 tmpfs 均返回 EINVAL）都不支持 O_TMPFILE，导致 dashboard/history/workflow 持久化全线 `PersistFailed`/`Unavailable` 级联。失败分布：dashboards 42、live 38、settings 26、history 16、startup_diagnostics_consent 14、workflow_run_history 10、其他 6。**这批测试必须在支持 O_TMPFILE 的文件系统（常规 ext4/APFS；macOS 走 `publish_in` 的独立路径）上重跑**——第 261 轮记录的"505 项通过"已过时，套件实际已增长到 587 项且三周未被执行。
2. **host 集成测试真实数字**：18 个测试二进制全部执行。16 个全绿（34 项通过 + 6 项因平台/特性忽略：data_browsing_settings 3、grid_alternating_rows 4、editor_soft_wrap_settings 1、mcp_client_settings_light 1、native_driver_settings 1、native_log_level 6、native_mcp_stdio_settings 1、native_ssh_agent_settings 1、password_recovery 2、settings_editor_appearance 5、settings_er_prediction 1、wapp_listing 5，其余为忽略型）；2 个失败（`query_history_context_menu`、`workflow_result_order`）与单测同因——history 存储在无 O_TMPFILE 挂载上不可用，历史条目无法持久化导致 UI 不挂载对应元素。
3. **沙盒回收重建**：环境夜间被回收，Rust 工具链丢失（仓库与凭据完好）。重建流程：rsproxy 镜像装 rustup stable minimal → `~/.cargo/config.toml` 配 sparse 镜像 → 重建 `~/.cargo/env.sh`（PATH + `RUSTFLAGS='-C debuginfo=0'` + `CARGO_INCREMENTAL=0`）与 `~/bin/ct` 测试包装器。

## 接手时优先检查

- **职责和依赖**。Host 负责接线，UI 负责渲染和交互，UI API 按功能域提供端口和共享模型。依赖方向为 Host → UI → UI API，Host 也直接使用 API。先看[端口入口](../../../crates/datazen-ui-api/src/ports/mod.rs)。Host 的直接驱动依赖仅限 datazen-driver-api 和 datazen-driver-bundle。具体数据库判断、方言和专属测试归对应驱动，新增差异走能力或元数据。
- **组件复用**。输入框已统一到 rune-kit TextInput，日期与标签导航复用了 headless。设置页下拉框样式集中在 [settings_ui.rs](../../../crates/datazen-ui/src/views/settings/settings_ui.rs)，工作流看板的单列和多列输出共用[投影表格](../../../crates/datazen-ui/src/views/dashboard/native_projection_series.rs)。`ui::select::{exclusive, open_on_enter}` 是下拉组接线与回车打开的标准入口；确认对话框走 `ui::confirm_dialog::{ConfirmRecipe, ...}` 旋钮而不是手拼 Dialog。下次升级先检查 [select.rs](../../../crates/datazen-ui/src/ui/select.rs) 对 Rune 内部子节点键 `reveal`、`option0` 的依赖，验证首次打开、方向键、滚动、选中和焦点恢复。
- **交互保护**。切换标签保留表格暂存修改，关闭未保存 SQL 必须提供保存、放弃和取消。一级菜单对齐 React，保留数据库工作区内的 SQL 入口、紧凑常用连接、最后一列铺满、统一圆角与输入框底色。桌面系统字体优先，保持字号和内置回退。Web 保留原字体。
- **下一步（265 轮校正后，按可把握度排序）**：(a) 大项设计轮，每次只做一个模块、可验证：`SectionFetch` 按"Receiver 面板"与"直接同步读"两族分别设计（重估 200-300 行），`ReviewedWrite` 逐份核对协议差异再决定（重估 150-250 行）——原预估已证实偏高，动手前先读目标文件；(b) 剩余确认对话框逐个像素评估（installed_language_packs remove 有 SettingHint 焦点层与 CopyableError，mcp 系列待评估；native_delete 已核实净 +6，不迁）——无净收益把握不迁；(c) 在支持 O_TMPFILE 的机器（macOS 或常规 ext4）上重跑 host 单测/集成测试并把真实数字写回本表——沙盒内已到能力上限；Tauri 0.3.0 对照同样需 macOS 实机；(d) select 槽位已由 `select_slot!` 收口（265 轮），`driver_settings` 三件套已核实为 Rc 统一形态，无剩余机械项。

## 验证与已知边界

每轮先跑受影响模块的测试和以下检查，随后用新构建连接真实测试库截图。涉及共享控件时加跑完整集成测试。完整测试可能产生大量链接产物，留足空间并限制并发。

```sh
cargo test --locked -p datazen-ui-api --lib
cargo test --locked -p datazen-ui --lib
cargo test --locked -p datazen-rune-host --lib
cargo test --locked -p datazen-ui --tests
cargo test --locked -p datazen-rune-host --tests
cargo check --locked -p datazen-rune-host --all-features --all-targets
node scripts/check-ddd-layers.mjs
node scripts/check-platform-crate-boundaries.mjs
git diff --check
```

- 第 265 轮：UI 单测 934 通过 + 1 个预存 Linux 环境失败（`connection_page_tests::mounted_rail_routes...`，字体度量，与 262 轮基线一致）；受影响集成测试二进制全绿（table_data_settings_section_audit 11、widget_editor_drawer_audit 6、memory_section_audit 27）；DDD 层门禁、平台边界门禁、`git diff --check` 全绿；audit 持平（见上表）。`select_slot!` 迁移为逐字等价重写，未见回归。
- 第 264 轮：UI 单测 934 通过 + 1 个预存 Linux 环境失败（`connection_page_tests::mounted_rail_routes...`，与 262 轮基线一致）；DDD 层门禁、平台边界门禁、`git diff --check` 全绿；audit 见上表。沙盒事故后编辑重放，行为页三个对话框迁移未见回归。
- 第 263 轮：host 单测 427/587（152 失败全部为 O_TMPFILE 环境级联，0 真实回归）；host 集成 16/18 二进制绿（2 失败同因）；audit 数字持平。UI 单测与 UI 集成测试本轮未跑（无 UI 代码改动，沿用 262 轮记录：UI 单测 934 通过 + 1 个预存 Linux 环境失败 `connection_page_tests::mounted_rail_routes...`（字体度量，非回归）、受影响集成测试二进制全绿、495 个集成测试文件编译通过）。
- 第 262 轮：退役 7 个无生产调用方迁移模块及专属测试；`ui::select` 接线合并与共享 `open_on_enter`；`ConfirmRecipe` 样式化统一对话框（已迁 query_history_clear 与 tunnels_delete，键与像素保持）；修复 host 测试目标自 7fc04a5f7 起的编译损坏。
- **沙盒环境约束（重要）**：磁盘 9.9GB，host 测试闭包与 UI 测试产物无法共存，分开跑并即时删大测试二进制；所有 cargo 命令必须带 `RUSTFLAGS='-C debuginfo=0' CARGO_INCREMENTAL=0`（漏带触发全量重建撑爆磁盘），跑测试加 `RUST_MIN_STACK=33554432`；文件系统不支持 `O_TMPFILE`，host 持久化类测试在本沙盒必然失败（fail-closed 设计）；沙盒可能被回收（工具链丢失，按上文第 3 条重建），**回收后 `/home/z/projects/datazen/repo` 可能经符号链接解析到 `/home/z/my-project/repo`——删除任何一侧前必须 `readlink -f` 确认真实路径**；网络对 github.com 偶发 TLS 中断，git push/fetch/submodule 失败多重试几次。
- 每轮使用隔离的 SQLite 订单库：核对 orders 的 12 行、5 列、amount 合计 7,920，覆盖连接、表格、筛选、SQL、设置、导出和看板。下次对照 28 组 Tauri 0.3.0 截图时（顺延，需 macOS 实机），注意两个已迁对话框多了基座容器键（`*-body/-message/-message-row/-message-wrap`），其余像素应一致；若发现像素漂移优先核对 message 字体与 body_pad。
- Tauri 与 Rune 未做到逐像素相同。新建连接字段排列、驱动顺序和系统字体有差异。原始筛选 `id >= 2` 场景中，Tauri 应用条件后显示 11 行，Rune 在 SQL 预览时底表仍为 12 行——需区分预览与执行后再判断回归。
- 运行和截图此前仅在 macOS 完成。Linux、Windows、Web 仅通过 datazen-ui 库目标编译检查（x86_64-unknown-linux-gnu、x86_64-pc-windows-msvc、wasm32-unknown-unknown）。发布前仍需目标系统实机验证字体、输入法、键盘、滚动和窗口行为。本轮未重新打包或安装 release。
- 安全提示："切勿直接对用户库运行写入、备份或恢复测试"。
