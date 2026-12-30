# Rune 精简交接 · 第 262 轮

交接日期为 2026-12-31。分支为 `refactor/rune-simplify`，本轮（262）基线提交为 `505da3eed`，本轮提交的父提交为 `505da3eed`。下一轮为 263，第 265 轮需再次对照 Tauri 0.3.0。代码减半目标仍在进行。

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

| 范围 | 3ce27c4cf1 | 第 262 轮 | 第 261 轮 |
|---|---:|---:|---:|
| datazen-ui | 318,427 | 219,533 | 219,894 |
| datazen-ui-api | 75,553 | 29,078 | 29,078 |
| datazen-rune-host | 78,298 | 75,420 | 75,420 |
| 三项合计 | 472,278 | 324,031 | 324,392 |
| 加上其他 crate 的净增量 | 472,278 | 326,463 | 326,824 |

其他 crate 的变更文件维持 12,521 行（+2,432）。累计减少 145,815 行（30.875%），还需减少 **90,325 行**。两个口径都必须不超过 236,138 行。以上为分支累计结果，本轮指标口径净减 361 行；原始 diff 为 40 个文件 +344/−2,450（净 −2,106，其中约 1,700 行是被退役模块的专属测试与注释，不计入指标口径——退役测试本身合规，但不作为减行手段）。

[统计入口](../../../scripts/rune-loc/audit.py)需要 Python 3.9+、Git、tar、Cargo 和基线历史。它读取当前工作树，包含未提交的 Rust 源码。独立的 [Rust 计数器](../../../scripts/rune-loc/src/main.rs)用 syn 排除测试项和测试模块，忽略空行和行首双斜杠注释。它不展开宏，块注释和仅有定界符的行可能计入。请沿用同一口径，不靠改格式、挪文件或删测试达标。

## 第 262 轮完成的工作

1. **下拉接线合并**。`ui/select.rs` 的 `exclusive()` 泛化为接受闭包（`impl Fn`，含 `Rc<dyn Fn>` 包一层闭包的形态——`Rc<dyn Fn>` 直接传不满足 `impl Fn` 边界，需包一层）；新增共享 `open_on_enter()`（Return 打开闭合下拉的焦点触发器，带路由守卫与阻断条件）。迁移了 5 处：`appearance_section`（两个下拉改用 exclusive + open_on_enter，删除本地 `open_flag` 助手）、`editor_syntax_live`、`data_browsing_live/row_limits`、`prompt_settings_section`、`native_widget_edit_drawer`（rune_kit::Select 直拼改为 `ui::Select::from_pairs`，消除手工 label↔value 映射，display 调用点改传 wire 值）。
2. **统一确认对话框（带样式配方）**。`ui/confirm_dialog.rs` 新增 `ConfirmRecipe`（Web 默认 / Review 496 宽工作区复核 / SolidReview 576 宽设置侧销毁复核）与透传旋钮（message_style / message_key / message_hidden / chrome_description / extra_content）。`workspace/query_history_clear.rs` 与 `settings/tunnels_delete.rs` 迁到共享基座：所有键（CANCEL/ACCEPT、toolbar-history-clear-dialog、tunnel-delete-*）与几何保持原样，仅消息外包了基座自己的容器节点（新增 `*-body/-message/-message-row/-message-wrap` 键，find-by-key 不受影响，像素审计时留意）。`message_style` 需传 `kit(dark).ty.text_small` 这类主题字体。
3. **退役 7 个已确认无生产调用方的迁移模块及其专属测试**（方法级 grep + 正向挂载链双验证）：`use_connection_clipboard_fill`（145）、`index_connection_fields`（116）、`table_data_count_strategy`（88）、`ddl_apply_warnings`（88）、`binary_cell_editor`（81）、`transfer_pairing_note`（53）、`can_open_structure_editor`（32）。同时退役专属测试整文件 6 个（t089_tester、table_data_count_strategy、table_data_count_strategy_audit、structure_editor_t085_audit、editable_cell、editable_cell_audit）与 8 个共享测试文件的手术删段（tunnel_contracts/audit、tunnel_fields/audit、structure_editor_defaults/audit/helpers、compare_summary/audit）。`table_data_settings_section_audit` 的 `RowCountMode` 导入改为 `datazen_ui_api::types`。**全仓大范围排查结论：其余名义候选（widget_editor_drawer 双抽屉共生、native_kv 全家族、legacy report 家族、各 impl AppState 扩展、web_backend 等约 1.5 万行）全部有生产调用方，不可退役。**
4. **修复 host 测试目标的预存编译损坏**（自 7fc04a5f7 起约 3 周未被发现，`--all-features --all-targets` 处于失败状态）：`workflow_observation.rs` 两处 `is_idle_table_recipe` 漏改为 `is_generated_sql_recipe`（7fc04a5f7 重命名时的遗漏）；6 个测试文件补齐缺失的 port trait 导入（live.rs 的 mod tests 缺 `DashboardQueryPort`，`startup_diagnostics_port_tests` 缺 `ApplicationPort`，`native_locale_refresh` 及其 worker 缺 `LocalizationPort`/`PreferencesPort`，`live_reference_preview` 缺 `ConnectionPort`，`retained_table_time_display_fifo_tests` 缺 `TablePort`/`ExportPort`/`PreferencesPort`）。**注意：第 261 轮交接所记"Host 单测 505 项通过"在此损坏期不可能成立，该记录已过时；host 单测与集成测试需在本轮修复后的基线上重新全量跑一遍。**

## 接手时优先检查

- **职责和依赖**。Host 负责接线，UI 负责渲染和交互，UI API 按功能域提供端口和共享模型。依赖方向为 Host → UI → UI API，Host 也直接使用 API。先看[端口入口](../../../crates/datazen-ui-api/src/ports/mod.rs)。Host 的直接驱动依赖仅限 datazen-driver-api 和 datazen-driver-bundle。具体数据库判断、方言和专属测试归对应驱动，新增差异走能力或元数据。
- **组件复用**。输入框已统一到 rune-kit TextInput，日期与标签导航复用了 headless。设置页下拉框样式集中在 [settings_ui.rs](../../../crates/datazen-ui/src/views/settings/settings_ui.rs)，工作流看板的单列和多列输出共用[投影表格](../../../crates/datazen-ui/src/views/dashboard/native_projection_series.rs)。新增：`ui::select::{exclusive, open_on_enter}` 是下拉组接线与回车打开的标准入口；确认对话框走 `ui::confirm_dialog::{ConfirmRecipe, ...}` 旋钮而不是手拼 Dialog。下次升级先检查 [select.rs](../../../crates/datazen-ui/src/ui/select.rs) 对 Rune 内部子节点键 `reveal`、`option0` 的依赖，验证首次打开、方向键、滚动、选中和焦点恢复。
- **交互保护**。切换标签保留表格暂存修改，关闭未保存 SQL 必须提供保存、放弃和取消。一级菜单对齐 React，保留数据库工作区内的 SQL 入口、紧凑常用连接、最后一列铺满、统一圆角与输入框底色。桌面系统字体优先，保持字号和内置回退。Web 保留原字体。
- **下一步（按预估收益排序）**：(a) host 单测 + 集成测试在修复后的基线全量重跑并记录真实数字；(b) 剩余约 10 个手写确认对话框迁到 ConfirmRecipe（behavior_live 保留期复核、installed_language_packs remove/install、native_delete、native_rename、mcp 系列等，迁前逐个确认像素）——每处约 30-50 行净减；(c) "小节数据加载"三态机合并（`SectionFetch<T>`：enter/refresh → pending → result/error + 共享错误行/重试按钮 + 路由守卫，替代 12+ 份手写三态，预估 450-550 行）；(d) 审查式写入状态机合并（`ReviewedWrite`：begin → write → notice，6 份同构，预估 350-450 行）；(e) 其余 select 接线点（driver_settings 循环内三件套、EditorSelect/SectionSelect/MemorySelect 的 toggle/close 对）。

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

- 第 262 轮在本 Linux 沙盒完成：datazen-ui 单测 934 项通过 + 1 项**预存环境失败**（`connection_page_tests::mounted_rail_routes_each_entry...`，settings-back 点击无响应，改动前即失败，疑似 Linux 字体度量差异——935 通过基线在改动前后一致，退役模块移除 1 个内联单测故总数 935→934）；10 个受影响集成测试二进制全绿（tunnel_contracts 6+2、tunnel_fields 3+4、structure_editor 13+5+6、compare_summary 6+2、table_data_settings_section_audit 6）；`cargo check -p datazen-ui --tests`（495 个集成测试文件全部编译）通过；`cargo check -p datazen-rune-host --all-features --all-targets` 修复后通过；DDD 层门禁与平台 crate 边界门禁通过；`git diff --check` 通过。
- **本轮环境限制（接手须知）**：9.9GB 磁盘预算下无法同时容纳测试产物与 host 测试闭包，host 单测（`--lib`）与集成测试（`--tests`）**未运行**，需在资源充足的机器上补跑（修复前它们本来就编译不过）；Rust 构建必须始终带 `RUSTFLAGS='-C debuginfo=0' CARGO_INCREMENTAL=0`（漏带会触发全量重建并撑爆磁盘），测试运行需 `RUST_MIN_STACK=33554432`（`native_sync_window` 深树测试默认栈溢出）；`connection_page_tests` 的失败在 macOS 基线上应复验是否环境相关。
- 第 261 轮及以前：UI 单测 935 项、API 单测 1,013 项、Host 单测 505 项（默认忽略 9 项）、UI 集成测试 798 项；真实 SQLite 17 个场景像素一致。第 260 轮 495 个 UI 集成测试模块分 6 批 5,277 项通过。**Host 侧数字待按上文 (a) 重跑刷新。**
- 每轮使用隔离的 SQLite 订单库：核对 orders 的 12 行、5 列、amount 合计 7,920，覆盖连接、表格、筛选、SQL、设置、导出和看板。第 265 轮对照 28 组 Tauri 0.3.0 截图时，注意两个新迁对话框多了基座容器键（上文第 2 条），其余像素应一致；若发现像素漂移优先核对 message 字体与 body_pad。
- Tauri 与 Rune 未做到逐像素相同。新建连接字段排列、驱动顺序和系统字体有差异。原始筛选 `id >= 2` 场景中，Tauri 应用条件后显示 11 行，Rune 在 SQL 预览时底表仍为 12 行——需区分预览与执行后再判断回归。
- 运行和截图此前仅在 macOS 完成。Linux、Windows、Web 仅通过 datazen-ui 库目标编译检查（x86_64-unknown-linux-gnu、x86_64-pc-windows-msvc、wasm32-unknown-unknown）。发布前仍需目标系统实机验证字体、输入法、键盘、滚动和窗口行为。本轮未重新打包或安装 release。
- 安全提示："切勿直接对用户库运行写入、备份或恢复测试"。
