# Query 原始值贯通、详情与写回边界实施计划（专项）

**状态：只读设计，未实施类型迁移。** 对应 `rune-plan.md` 的“统一 DTO 与 JSON 边界”。以 round 292 产品
`24e48b2838efec5c15c09d1d16a00143cbe41dae` 为源码调查基线；新的真实只读 Query Details 为独立候选，先单独编译和真实验收，不能把本专项叠进其首次验收。目标是省去真实重复数据和转换、兼容桌面/Web、保原功能和依赖方向，而不是搬文件、造第二个类型体系或按行数制造“优化”。

## 1. 实际丢型位置与不可逆风险

| 边界 | 当前证据 |
|---|---|
| Driver 的原始结果 | `datazen-driver-api/src/resource.rs::ResultChunk` 原始按列位置的 `Vec<Vec<Option<Value>>>`；`types.rs::Value` 是 Null、Bool、Integer(i64)、Float(f64)、String、Bytes、Timestamp、Json 八种真实变体。旧 serde **untagged** 契约与插件公开路径必须保留。 |
| Native → Core（首次真实丢型） | `datazen-rune-host/src/backend.rs::SinkAdapter::write` 对原 ResultChunk 执行 `serde_json::to_value(&chunk)`，经 `write_output` → Core `RuntimeResultSink::publish_output`。`execution/application/orchestration/results.rs::publish` 写 JSON artifact；`views::ResultChunk.output` 是 JSON。此处 String/Timestamp、Bytes/JSON array、SQL NULL/JSON null 已发生不可逆歧义。 |
| Core → Native UI | `live_query_command::capture_observed` 等必须通过真实执行回执及已授权 artifact chunk 读取，`consume(output)` 再向 `query_script::ResultPages::push` 交 JSON。它反序列化旧 untagged chunk，`Page::push_row` 再生成 `Vec<Vec<String>>` 和 `null_cells`。所以只修改后半段接收类型不能恢复前面的原始值。 |
| Server → Web | Server `execution/driver_exec.rs::Sink::write` 先拿原始 typed ResultChunk，再在 `serde_json::json!({kind:"rows", rows:chunk.rows})` 首次丢变体；`publisher.rs`、Core artifact 及读端都只剩 JSON。SQLite completion 提供真实 statementColumns（含 0 行），PG 同时早期提供 statementColumns 和结束 statementMetadata；一致重复 header 可幂等，矛盾须拒绝。Rune Web `app/web_backend.rs::decode_query` 当前从 HTTP Uint8Array 原字节直接 Rust 解析（这条路径并未经过 JS Number），随后 `display_cell` 并将 `null_cells` 留空，旧 untagged 无法证明 SQL NULL 与 JSON null。缺 header 时旧路径仍编造 Column N；应拒绝非空 rows 缺/冲突 metadata，不合并“合法空列名”和“没有 header”。 |
| 当前真实 Query 详情及后续消费者 | 新候选从当前 result/editor owner 和原始行序号读取已加载的值、NULL mask 与字段名，未认证的空值作 unavailable。不会假称还原 BLOB 或提供写权限。AI `ai_chat_state::ai_chat_snapshot` 当前也明确仍是字符串预览；Chart/Copy/Export/Quick Look 应最终复用真实原始值。 |

**不能用列名、声明类型、展示字符串或旧 untagged JSON 猜测原始类型。** 历史 artifact 可继续用旧读取/导出行为，不可把歧义的值说成真实字节或授予编辑。驱动决定的 Decimal 等表示不做二次数值猜测或转换。真实 Web/PG 旧 artifact 已验证 MAX INT8、SQL NULL、JSON null、timestamp、text、bytea、JSON array 的 wire 形状依次为 string/null/null/string/string/array/array；其中 PG driver `crates/drivers/postgres/src/type_decode.rs::safe_integer` 已主动将超过 JS 安全范围的 i64 变为精确十进制 String，temporal/NUMERIC 也存在早期 String 表示。不能说成 Web Number 丢精度，也不能在此时加 tag 即声称恢复原型：若未来更改标准 typed producer，旧兼容转换须移到明确 legacy wire 出口，并独立验证公共 Driver 行为。真实 SQLite 的空 alias/重复 alias 和 0 行带真实 header 也已确认。另旧 driver 的 `Option<Value>::None` 可能既表示 SQL NULL 又表示实际解码失败（PG non-inline try_get.ok()），新 typed 生产入口必须依据真实 driver 解码事实区分明确 NULL 与 unavailable/decode error；不能在 UI 将历史 None 默认为已证明 SQL NULL。Some(Value::Null) 与 Some(Value::Json(Null)) 的不同语义保持，不另造第二个完整 Value enum。

## 2. 唯一共享类型，不让 UI 依赖 Driver API

API 审核已核实已有最合适的中立层是 MIT `datazen-sql`（已承载 schema、recordset、filters、transfer，并被 Driver API、UI API 共同依赖；F15/F16 依赖规则允许）。
优先在该 crate 建立 result 专域，采用明确的窄 result-types feature（或经依赖审核的 schema 子 feature）开启可选 serde/serde_json 承载原 JSON 单元格；保持纯 SQL 扫描、formatter/no-default、仅 schema 调用者的既有依赖闭包，不因迁移引入额外运行时：

- **迁移而非复制**现有 Driver API Value 与同形 ColumnInfo（name / data_type / nullable）定义，Driver API 旧路径 re-export 同一个 Rust 类型。ColumnInfo 的全字段支持 Eq，保留 UI API 原有 Eq；Value 含 f64，只保真实 PartialEq，不伪实现 Eq。精确保持 Driver API 原有 untagged 顺序、Default、serde 和既有公开 import。UI API 用明确命名的 CellValue 导出共享类型，标准查询从头到尾持同一类型。
- 不替换 UI API 广泛使用的 `connection_types::Value = serde_json::Value`：MCP、配置、动态扩展、过滤参数等合法 JSON 有不同语义。也不把整个 Driver API（trait、插件、运行时依赖）引入 UI API/wasm。
- `ResultChunk` 的语义内容和 artifact storage envelope 的 chunk index/byte offset/长度/生命周期并非同一语义 DTO，不能为了“统一”混为一体。复用实际语义类型，保留必要的边界元数据。
- NativeQueryPage/ScriptPage 等内部现有 Eq 包装如实际承载 Value，改 PartialEq，并检查调用者；不用 NaN bit equality 偷换原 Value 的比较语义。
- Driver API 的 crate 发布有真实 `.github/workflows/publish-driver-api.yml` cargo package 步骤，若公共类型迁移影响依赖版本/分发，走现有包兼容与版本/发布顺序审核。开发期间不发布、不启动外部 CI。

## 3. 唯一真实数据链与版本化边界

阶段设计必须从生产 Sink 的原始 typed 入口开始，而非 UI 最后一步。

1. Core 向真实标准查询提供 typed row/header/summary sink，Native 与 Server 的薄通用 adapter 投递已有类型；仍用现有 execution/session/source/statement index admission。合法动态命令的 `write_output(JSON)` 保留，不把所有通用 Driver 指令都变成查询结果。
2. 新标准查询 artifact 仅保存**一份**带明确类型判别的版本化行数据，编码版本在实际 execution admission 绑定（新 Native/Web 标准请求选 typed；尚有真实旧协议调用者默认其旧格式，不能在 GET 时从已丢型的旧记录恢复）。保留旧协议序列化和版本约定的迁移窗口，每次执行仅写一个表示。实际磁盘持久化、外部 HTTP/SSE 等边界可序列化；进程内不先构造 JSON DOM 然后反序列化来传递。优先直接 typed 序列化器/解码器。历史 untagged artifact 有单独受控兼容解码；其歧义类型不能逆推出事实；不改写所有历史数据，不持久化 raw + display 两份全矩阵。
3. 新 typed read 复用 Core 现有 RequestContext/组织与用户作用域、execution/artifact 所有权、读取授权和 lifecycle；不能为“更快”绕过原 artifact 校验。原 chunk index、顺序、byte offset、published count/length 与读/写预算语义必须明确保留或版本化分离。旧 JSON read/export/Wapp/监控/SSE 等真实消费者在实际兼容边界读取其原格式或按需投影新记录；如投影改变字节协议，必须明确版本及对应元数据，不能声称旧 published byte offsets 仍有效，不开第二结果存储。
4. 保持真实 backpressure、单 chunk 32MiB 以下、256MiB aggregate 上限及 Server 1024-row chunk 禁限等当前 guard（Core results.rs、Server driver_exec.rs），保留 query display budget、额外一行截断证明、终态与错误、取消、会话回收、artifact/结果写回 lease。新编码增加字节时必须由原预算计数，不能隐式放宽。加兼容版本验证，不能错误地拿旧 byte_offset 当新协议语义行索引。
5. HTTP/SSE 新标准查询响应在网络边界明确标记类型，旧插件和旧 public wire 不全局改 serde。i64 在可能经过 JavaScript 的边界用明确十进制表示/BigInt、或经现 Rust bytes decoder 直接精确读取，不能绕 JS Number 丢 2^53 以上的精度。Bytes/Timestamp/JSON 值/SQL NULL 与缺失字段明确区分，JSON null 与 SQL NULL 不混；非有限浮点须显式能力或错误策略，不能默默转 NULL。Web endpoint/version 以实际旧消费者审查后确定，Web 不直接接 Driver。
6. UI Grid 对标准查询最终拥有唯一 typed rows，列也为同型 DTO。单一消费者按值交付；同一个不可变结果确有多个同时消费者才共享有界所有权。过滤、排序、Chart、Quick Look、Copy、Export 和 AI 预览按真实序号借用或显式派生局部表示；只有可见单元格需要显示文本，不维护另一份完整 `Vec<Vec<String>>` 影子矩阵。保原始显示行为（尤其合法空 alias、locale、数字、JSON、错误、滚动及编辑）并测量渲染成本；不得通过只保截断/抽样显示掩盖实际需要的完整结果。

## 4. Query 详情与业务写权

### 当前独立真实接线：只读

真实查询详情先消除空 DrawerState，使用已有 DetailPanel。从选中 editor / result generation / 原始行序号 / raw column ordinal 取真实载入数据，而非按列名组 JSON（重复 alias 不会串行）。搜索/关闭/焦点作用域与普通 Table Detail 分开，保编辑器停放与历史结果，不发额外 DB 请求。未知 NULL/缺值明确不可用。该切片不自称已经支持 Quick Look/编辑或 Web 强类型。

旧 291 实际红：真实 SQLite 查询过滤为 1/2 行后打开 `content-view-detail`，仍不存在对应 `detail-owned-field-0-name repeated`。首片新正式验收应实际走完原行/重复序号/NULL/空串、搜索清除、关闭焦点、切结果不串数据、DB 不变；不能以单测或旧壳静态首屏代替。

### 共享 drawer 真实布局（后续独立片）

React 的顺序是内容 → Detail → AI handle/aside；当前实际 Rune AI 是 workspace_body 内部真实 `workspace-with-ai-chat`，Detail 是 ContentView 外层 append。提取现有裸 workspace 内容与唯一 AI 组合函数，真实 ContentView 串内容、真正 Table 或 Query Detail、现 `ai_chat_aside`（同 splitter/keys/overlay）。保 connecting/monitor/native objects override、KV 专用路径及 AI 的原 gate，不能新建假 AI/Key Props 组件。两处 drawer 同开用实际浅色 960×640、1440×900 验证顺序、可达性/不重叠、独立关闭/焦点、AI splitter、不发送模型请求和数据库无写。

### 可写必须由 Core 统一授权

React 真实基线（归档 322af9f 的 ContentViewDrawers）读取 focused result、runtimeBinding、origin verdict、行 addressability、可写 base column，而不是 query 显示字符串。Core 已有 `table_editing/result_edit::{evaluate_result_editability, validate_result_cell_request, build_result_cell_change_plan}` 与 `result_write` 的原 execution/verified mapping/真实 relation/identity/NULL/上下文核验；Host `live_result_write::Leases` 借真实 session。复用这些规则，不另写 UI/Host 驱动特殊规则，不调用旧 fake `resolve_row_addressability(Vec<Value>)` 再造 JSON 行。

后续在 typed 标准结果上需要 Core 给出可验证的列和行级资格（复用 ResultEditability 的 identity_columns、editable_columns、table、reason；不可凭值或类型推断授权）。UI 只通过真实 raw ordinal/原始行、当前且未失效的 result owner、已有 `result_edit::stage` / Preview / Commit 入口；不可编辑 PK/NULL 或不唯一 identity、重复列的写歧义、无 runtime binding、只读模式、无真实类型/provenance、旧 session、切换/重执行/权限撤销均 fail closed。触发动作时重核 owner、事务/权限，最终 Core 始终复检数据库定位与原值；不将只读查询转为普通 Table 写回。不能为每帧展示再扫描整个 typed 结果确定权限，可从同一不可变结果生成一次已核验的行级资格摘要，失效后清理。

Quick Look 也复用实际已有共享组件和同一已认证原始值。长文本/JSON/BLOB 的打开、复制/预览、回到原焦点、Esc/Cancel/Save（仅可写时）按真实 owner；未授权/未知的旧二进制预览绝不可当原始 bytes；保大小/隐私边界，不为打开只读详情重新读数据库。编辑的 staged value 不是数据库已提交值。

### 旧 Drawer 收口

`content_view_drawers.rs` / `content_view_drawers_logic.rs` 合计 803 物理行、实际旧生产调用只有空 VM；旧测试不证明真实接线。迁移验收必须覆盖真正详情 row/NULL/重复/key/拒绝/无选择；AI 尺寸/close/auto-context caps, fallback, trim, complex cells 迁到真实 `ai_chat_aside`、`ai_chat_state` 及 Core AI；KV key props 对照现真实 workbench pathway；两 drawer 几何与焦点在真实窗口验证。待每条真实路径承接后再删除旧空壳及无消费者 fake 构造/测试（测试语义落到真实路径，不能为了减量抹断言）。搬移/首片功能补齐增加的行数不是减量，最终以独立生产 LOC 与真实性能测量记录。

## 5. 实施拆法及验收门禁

| 切片 | 主要 owner / 最小范围 | 验收（实际，不只是结构测试） |
|---|---|---|
| A：共享契约 | API 轨；同 Value/ColumnInfo 中立 re-export，不改真实执行 | 原 Driver API import/旧 untagged serde 兼容测试、workspace dependency 门禁、Native+WASM、cargo package 前置兼容验证（不发布）。 |
| B：typed Core persistence | Core/Dev 轨；唯一 typed result sink、版本化持久化与授权 typed read，旧合法 output 路径仍用 JSON | 真 SQLite 和 PG 的列齐整、空 alias、0 行有 header、冲突/missing header 明确拒绝、分块序号/顺序/row/byte limits、取消/错误/重连及 artifact authorisation；旧 artifact 读/export bytes 与生命周期、内存拷贝/吞吐。 |
| C：Native typed query owner | UI/Host 协同；移除标准 query 的旧 JSON DOM→Value→String+mask 全矩阵路径 | 真实 SQLite SQL NULL/空串/JSON null/原 bytes/JSON array，PG BIGINT (>2^53) 与 timestamp；重复 alias/order、Raw/Copy/Chart/CSV/JSON、滚动/search、脚本多 result/停放/取消/只读与可写权限、不用第二大矩阵。Native 实际同版；WASM 编译门禁。 |
| D：Web typed boundary | Web/Server；同 Core read，网络明确 tag，保持真实旧客户端兼容，不从无 header 造名 | 真实网页/Server 发起 authenticated fresh fixture 查询；正常/空/missing metadata、BIGINT、NULL/JSON null/bytes/timestamp、SSE/HTTP 同会话/取消/owner、旧 wire 兼容；同Rune组件实际呈现。 |
| E：真实详情/旧壳退役 | Query Detail 轨与Core authority协作；真实 read-only/dual drawer先闭环，可写/QuickLook/AI 切小片后删 fake | 现真实 291 缺陷红→新封签绿；真实 SQLite 带 PK合法文本编辑取消/预览/提交/DB独读、NULL/重复/只读/错误owner/重执行拒绝零写；PG真实读回/类型；QuickLook长文本/JSON/BLOB原值与权限，AI未授权不发送，正当auto-context caps；Light布局对比允许已约定细微差异，截图延期待用户允许。 |

每片独立提交，避免与正在执行的 API/Web/Dev 任务冲突；统一实际构建与多路验收，不为工程测试另复制生产大二进制。先完成当前只读详情首片真实验收，不一次性大改。每个切片明确源码、编译、真实运行与远端推送各自状态；不触发外部 CI、发布或真实用户数据库。
