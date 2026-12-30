# Rune 精简交接 · 第 261 轮

交接日期为 2026-12-30。分支为 `refactor/rune-simplify`，本次交接提交的父提交为 `379394412`。自动重构任务已暂停。Rune 升级已完成，代码减半目标仍在进行。下一轮为 262，第 265 轮需再次对照 Tauri 0.3.0。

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

子模块应为 `10a7c6727db4dacc20eae98780d3a8aef454bc2a`，已从上游独立拉取验证。保留 Cargo.lock 和各平台的特性组合。构建、字体和截图步骤见[原生构建指南](../../development/rune-migration/building-native.md)，配置隔离见[原生宿主说明](../../development/rune-migration/native-host.md)。

## 生产代码基线

| 范围 | 3ce27c4cf1 | 第 261 轮 |
|---|---:|---:|
| datazen-ui | 318,427 | 219,894 |
| datazen-ui-api | 75,553 | 29,078 |
| datazen-rune-host | 78,298 | 75,420 |
| 三项合计 | 472,278 | 324,392 |
| 加上其他 crate 的净增量 | 472,278 | 326,824 |

其他 crate 的变更文件从 10,089 增至 12,521 行。计入净增 2,432 行后，累计减少 145,454 行（30.798%），还需减少 **90,686 行**。两个口径都必须不超过 236,138 行。以上为分支累计结果，本次交接相对父提交净减少 5,655 行。

[统计入口](../../../scripts/rune-loc/audit.py)需要 Python 3.9+、Git、tar、Cargo 和基线历史。它读取当前工作树，包含未提交的 Rust 源码。独立的 [Rust 计数器](../../../scripts/rune-loc/src/main.rs)用 syn 排除测试项和测试模块，忽略空行和行首双斜杠注释。它不展开宏，块注释和仅有定界符的行可能计入。请沿用同一口径，不靠改格式、挪文件或删测试达标。

## 接手时优先检查

- **职责和依赖**。Host 负责接线，UI 负责渲染和交互，UI API 按功能域提供端口和共享模型。依赖方向为 Host → UI → UI API，Host 也直接使用 API。先看[端口入口](../../../crates/datazen-ui-api/src/ports/mod.rs)。Host 的直接驱动依赖仅限 datazen-driver-api 和 datazen-driver-bundle。具体数据库判断、方言和专属测试归对应驱动，新增差异走能力或元数据。
- **组件复用**。输入框已统一到 rune-kit TextInput，日期与标签导航复用了 headless。设置页的下拉框样式集中在 [settings_ui.rs](../../../crates/datazen-ui/src/views/settings/settings_ui.rs)，工作流看板的单列和多列输出共用[投影表格](../../../crates/datazen-ui/src/views/dashboard/native_projection_series.rs)。下次升级先检查 [select.rs](../../../crates/datazen-ui/src/ui/select.rs) 对 Rune 内部子节点键 `reveal`、`option0` 的依赖，验证首次打开、方向键、滚动、选中和焦点恢复。
- **交互保护**。切换标签保留表格暂存修改，关闭未保存 SQL 必须提供保存、放弃和取消。一级菜单对齐 React，保留数据库工作区内的 SQL 入口、紧凑常用连接、最后一列铺满、统一圆角与输入框底色。桌面系统字体优先，保持字号和内置回退。Web 保留原字体。
- **下一步**。先从设置页、看板和工作区中重复的选项选择、异步状态和操作回调入手。先查生产调用方、平台特性和端口实现，再逐项合并。仅可退役已确认无生产调用方的独立迁移模块和专属测试。保留所有接入功能及其测试。Tauri 0.3.0 只作参照，无需同步维护。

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

- 第 261 轮通过 UI 单测 935 项、API 单测 1,013 项、Host 单测 505 项（默认忽略 9 项）、相关 UI 集成测试 798 项。真实 SQLite 的 17 个场景与上一轮布局及像素一致。新增测试覆盖投影表格键名、NULL 和 0。依赖检查和 Host 具体驱动分支扫描通过。
- 第 260 轮将 495 个 UI 集成测试模块分 6 批执行，5,277 项通过，3 项原有忽略。Host 集成测试 35 项通过，另 1 项实库补跑通过，历史 11 项失败无复现。Host 默认忽略的 9 项在隔离的 PostgreSQL、MySQL 上另行验证。切勿直接对用户库运行写入、备份或恢复测试。
- 每轮使用隔离的 SQLite 订单库，核对 orders 的 12 行、5 列、amount 合计 7,920，覆盖连接、表格、筛选、SQL、设置、导出和看板。第 260 轮对照 28 组 Tauri 0.3.0 截图，并检查 47 个场景中 46 种输入框共 184 次。每 5 轮和收尾时使用同一份测试数据、主题、语言、窗口尺寸和缩放，先转到 sRGB 再比对。截图、临时脚本和数据库未入库，需在接手机器重建。注意路径文本会随测试目录变化。
- Tauri 与 Rune 未做到逐像素相同。新建连接字段排列、驱动顺序和系统字体有差异。原始筛选 `id >= 2` 场景中，Tauri 应用条件后显示 11 行，Rune 在 SQL 预览时底表仍为 12 行。区分预览与执行后再判断回归。
- 运行和截图在 macOS 完成。Linux、Windows、Web 仅通过 datazen-ui 库的目标编译检查，目标分别为 x86_64-unknown-linux-gnu、x86_64-pc-windows-msvc、wasm32-unknown-unknown。发布前仍需目标系统实机验证字体、输入法、键盘、滚动和窗口行为。交接未重新打包或安装 release。
