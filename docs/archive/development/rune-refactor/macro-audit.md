# Rune 重构中的宏与生成代码审计

本报告区分**源文件变短、重复代码共用、职责真正减少**。现有宏确实减少了记账源行，其中一部分只是以更紧凑的格式声明相同的方法、字段或匹配分支。另一些宏消除了两处维护同一枚举值或配置名字的问题。无法仅从提交差异判断作者动机，也不能把各文件全部降幅归给宏。

## 版本、口径和限制

对照减半基准 `203a769a`、远端检查点 `c3e018a`、集成候选 `a8fb876`，并用审计时已抓取的远端 `7b259ae` 复核。在上述版本的 UI、UI API、Rune Host 的 Rust `src/` 内，找出宏定义和静态调用。Core、Server、Driver API 用于复查新增机制是否从 Rune 转移到其他层。不计第三方上游 Rune 子模块的宏。

- 生产定义数为 **3 → 36**：UI **3 → 30**、UI API **0 → 4**（含嵌套的 `default_port`）、Rune Host **0 → 2**。另外新增一个 Host 专属测试宏 `check!`。`c3e018a`、`a8fb876` 和 `7b259ae` 的定义集一致。
- 新宏大多首次可见于合并提交 `322af9f`。这份检出是浅历史，合并的两个父对象均未下发，不能将引入日期、具体原始提交或动机归给某个人。后续可见的 `7245435` 则**移除**了 UI API 的 `filter_operators!`，以共享类型替代，是实际语义去重的例子。
- 未发现新增自有过程宏 crate 或过程宏入口。UI 的 `build.rs` 在基准已经生成语言表，`i18n.rs` 仍从 `OUT_DIR` 加载同一生成文件，生成器未变。基准的四个 `largest_target` Rust 源码 `include!` 已撤掉；仍存在的三处 Host `include!` 属于测试。没有在这些版本的三个 `src/` 中发现 `#[rustfmt::skip]`。
- 源码数字按 [既定方案](rune-plan.md) 的 `scripts/rune-loc` 复核：排除测试、空行和行注释，不展开宏。表中的调用与展开职责为字面模板计数；未运行整个 crate 的宏展开，也没有把跨 feature 的变体重复算成某一目标的编译结果。调用数按 `src/` 中可见的声明型调用扫描，去除独立测试文件，仍可能包含少量内联测试。默认 port 的运行入口另行区分。

## 可核对的量化

| 样本路径 | 基准生产行 `203a769a` | 远端生产行 `c3e018a`／`7b259ae` | 说明 |
| --- | ---: | ---: | --- |
| `datazen-ui/src/state_def.rs` | 999 | 488 | 物理 1,323 → 788；根字段 410 → 399。集成候选已拆 QueryResultSession 并加目录状态，该文件 477 行、根字段 385。 |
| `datazen-ui/src/state_macros.rs` | 无 | 82 | 另计新模板开销，不能只比 AppState 文件。 |
| `datazen-ui/src/ui/mod.rs` | 28 | 141 | 共用表示和多种 builder 宏新增在这里。 |
| `datazen-ui/src/components/admin/admin_create_dialog.rs` | 289 | 283 | 包含纯模板变化；单个方法例见下。 |
| `datazen-ui/src/components/ai/ai_chat_header.rs` | 861 | 686 | 宏与组件其他调整混合，净变化不能全归宏。 |
| `datazen-ui-api/src/lib.rs` | 6,924 | 1,880 | 同时迁往各域 port 与 contract；新 `ports/mod.rs` 105 行、`ports/connection.rs` 175 行，拆出本身不计减量。 |
| `datazen-rune-host/src/live.rs` | 14,128 | 6,366 | 含 worker 等模块迁出；新 `live/job_admission.rs` 356 行、`live/preferences.rs` 36 行。集成候选为 6,368。 |

典型的纯写法变化：`admin_create_dialog.rs` 在基准第 132–135 行手写 `database` 四行；现第 124–126 行用 `setters!` 三行声明。模板展开先做 `Into::into` 和 `Some`，再赋值并返回自身；按常规排版相当于约六行。接口和用途没有删。另如 `default_connection_port`、`supports_native_connection_export` 在基准 UI API `lib.rs:5202,3511` 分别显式返回 `None`、`false`；现为 `ports/connection.rs:36,41` 的分组签名，展开仍是相同的两个默认方法。

| 宏和定义位置（以 `a8fb876` 为准） | 可见使用／展开的职责 | 审查分级 |
| --- | --- | --- |
| UI `src/ui/mod.rs:101` `setters!` | 158 处、121 个文件、403 个 setter 条目；模板和调用约 728 生产样式源行。若每个显式方法按四行计，至少约 1,612 行等价方法；有转换的会更多。这是写法对照，不是实测全 crate 展开。 | 逐步减少非必要 DSL。 |
| UI `src/ui/mod.rs:13,28,54,120` `callbacks!`、`tx_callbacks!`、`callback_group!`、`kit_methods!` | 依次 56 处／122 方法、16 处／46 方法、42 处／360 回调字段与对应方法、6 处／23 kit 转发。回调盒子、写入时机、事务句柄及焦点职责仍在。 | 单一类型骨架可保留；不要宏化业务动作。 |
| UI `src/state_macros.rs:6,45,63` `state_with_defaults!`、`getters!`、`named_enum!` | state 宏为 48 个记录声明与默认值，大致 905 个字段（`a8fb876`）；getter 15 处／107 个 accessor；named enum 43 处／约 189 个变体。 | 爆大的根 state 先拆职责；纯值表可保留。 |
| UI API `src/lib.rs:8,1981` `wire_enum!`、`desktop_fallback!` | wire 111 处、48 文件、约 412 个变体；fallback 67 处、20 文件、407 个缺省方法签名。 | wire 常量去重有价值。关键能力的缺省语义必须显式。 |
| UI API `src/ports/mod.rs:101` `default_desktop_ports!` | 生成可选 port 空实现。静态调用多数是内联测试桩。五个可确认运行入口是 Host Backup/Sync、API Demo/Unimplemented、WASM WebAdapter，合计约 84 个空实现；测试桩不当作生产简化。 | 可留作预览与测试；正式 adapter 公布能力名单。 |
| Host `src/live/job_admission.rs:16,59` `route!` | 一处声明，25 个直接和 10 个有会话的请求。Scoped 分支隐式生成 `QueuedSqlAdmission::capture`，仍是同一批匹配和入队，不是删掉协议。 | 优先让 admit/会话捕获显式。 |
| Host `src/live/preferences.rs:28` `scalar_preferences!` | `live/ports/preferences.rs:443` 给 9 个设置生成 18 个读写方法，含自动提交、危险 SQL 与 AI 外发限制的默认值。 | typed 读写辅助函数 + 显式关键方法。 |
| UI `src/views/settings/ai/model_profile_form.rs:221` `native_profile_slots!` | 两个调用：onboarding 和 Settings。模板内有 provider/协议切换重置、SQL 确认与访问策略处理，不只是赋值。 | 优先改成有类型的表单状态与明示的回调。 |

其余热点包括 `views/native_transfer/wizard_navigation.rs:27` 的 `wizard!`（3 个配置调用）、`views/settings/settings_content.rs:214` 的 `section_slots!`（1 处）、`views/settings/value_presentation_rule_editor.rs:458` 的 `draft_setters!`（1 处，11 个 setter）。这些地方先尝试直接使用可读的数据结构、构造函数或小函数。保留迁移审阅、取消、错误说明和终态，不用宏把分支藏起来。

## 保留和替换原则

1. **优先显式表达有后果的动作。** 会话／权限捕获、授权检查、写入、默认权限、取消、重试和状态失效留在有名字的函数或类型化方法里。对 `route!` 先在少数只读请求上验证显式 admission；保持穷尽匹配和独立失败回执，不用动态 JSON 代替，不把写入走成普通只读。对设置使用 Core 纯规则和 typed read/write 端口，避免重复的 serde 往返。
2. **保留确实只声明一次事实的宏。** wire 枚举、图标与主题常量、稳定键可以保留。固定 serde 名称、旧别名和默认值的合约对照。需要同步 `#[cfg]` 的小状态可暂留 `state_with_defaults!`；大 AppState 必须按生命周期迁移，优先用域内 `Default`，不能把一大表塞进宏就结束。
3. **普通 builder 优先清楚而非短。** 只做转发、赋值的局部 DSL 若让查找或错误定位更难，改显式方法或共用的小组件。typed 回调组只有在确实解决共享生命周期、重复字段三处声明时保留；不得隐藏业务写回或生成过深的控制流。
4. **分开记账与验收。** 照常报告物理行和生产行。另列只靠宏、压行、生成或搬文件产生的差额，不把它计入语义减量。涉及模板时，用一组型号相同的展开例与真实入口作对照，不要求把全库数百个可读声明机械展开。超大文件专项按职责、调用清晰和可测性验收，允许生产行增长，不能为减行删保护或测试。

边界变更单独做小提交：走 Native 和 WASM 的类型／平台门禁；路由在已有的真实 SQLite 和适用的 PostgreSQL／MySQL 夹具上核对会话、逾期、取消和失败回执；UI 关键处核对键名、无额外写入、键盘焦点和 IME。用户已延期的视觉验收只报告待复核。本审计没有编辑宏、改变行为或运行原生对照。

## 下一个超大文件拆分：ER 图几何小片

建议先从 `crates/datazen-ui/src/graph_canvas.rs` 切出纯边路线与节点锚点。它当前 1,580 生产行、2,079 物理行，核心视觉能力高度内聚，不能为拆而做第二套图形引擎。此片不碰占用中的 Store、迁移三工具、Web 目录和导出执行，也不先改 Host 大路由。

- **仅移明确的职责边界。** 单独模块拟名 `graph_canvas/geometry.rs`，放 `edge_points`、`edge_points_with`、`edge_arrow`、`unique_node`、`anchor_y` 与 `graph_anchor_offset`，输入现有 `GraphView/GraphNode/GraphAnchor/GraphMetrics`、输出点和位置。原有公开路径用窄 re-export 保持，Native 渲染与 SVG 导出仍调用同一段纯逻辑。工作区、Store、窗口、Driver、绘制 API 或跨图缓存不进入该模块。
- **不并入顺手优化。** 本片不改 ELK、布局结果或复杂度，不把藏在 `rendered_edge_points` 的路径借用、只读端口双遍历、200 表性能优化一起混入。若后续确需改，先实测并单独提交。原来的重复 ID 拒绝、自环、逆向线、展开/折叠坐标、路由缺失和短路径异常保持原样。
- **独立验收与回退。** 用现有 graph/ER 的单测（`er_interaction_state`、`er_node_metrics`、`graph_header_accessory`）和新增纯几何边界例钉住语义；WASM 编译验证相同公共入口，统一 Native 产物用 `e2e/rune/er_200.py`（隔离 SQLite）及预测关系／Fit／拖动旅程验证。真实 PostgreSQL 可作适用的元数据回归，不把测试夹具当新算法效果。确认 SVG/PNG 输出和交互无变化，保留一笔能独立撤回的提交。该拆分不记为减行成绩。

图形拆分若发现公开接口与独立插件强耦合，则先保留该接口。备选为细化 UI API 的域契约模块和门面，保持原路径、避免广泛重导出和宏扩张；Host 装配、入队、worker 和回执待在轨道协调后另做。
