# AI 模块

> [返回架构总览](../README.md)

### 1.1 概述

AI 模块与数据库驱动一样采用 **Provider 抽象 + Registry**，但自 D1.5（2026-10-26）起不再有独立 crate。契约、厂商实现和用例都在 `crates/datazen/src/ai/`：

- `domain/`：`AiProvider` trait、请求/响应类型、`AI_PROTOCOL_VERSION`（当前 1，最低兼容 1）、工厂注册，以及预算 / `.ctx.yaml` / 出境安全门词汇。
- `providers/`：OpenAI、Anthropic、DeepSeek、Ollama、Custom；`compatible.rs` 承载 Gemini/Qwen/MiniMax 等 OpenAI 兼容端点，`local_cli.rs` 承载 8 个本地 CLI Agent preset；共享 HTTP 协议与 `HttpClient`，以及 `AiProviderRegistry`。
- `memory/`：分层记忆、FTS 检索、注入、候选抽取和组织记忆审批（§1.15）。
- `skills/`：`SKILL.md` 发现、显式 `list_skills` / `use_skill` 工具面（§1.16）。
- `application/`：Prompt 解析、Schema 上下文、NL2SQL、单轮诊断与分析、智能过滤、Schema 文档、工具循环、MCP/插件/Workflow 工具桥、写入提案、重试、取消和 editor grant。

Schema 元数据源也在这一层：`crates/datazen/src/ai/application/schema_context.rs`（D6 从 `crates/datazen/src/services/schema_context/` 归位）。桌面只在 `crates/datazen-desktop/src/services/schema_context_source.rs` 注入 `ResourceExecutionHost` 与 Runtime 门面。调用点使用 `datazen::ai`（`datazen_ai_api` / `datazen_ai_providers` 这两个 crate 名已不存在）。Tauri 命令只做 IPC、宿主存储、连接查询、上下文文件读取、事件流和取消接线。

### 1.2 架构分层

```
crates/datazen/src/ai/
├── mod.rs                          # AI_PROTOCOL_VERSION = 1，MIN_AI_PROTOCOL_VERSION = 1
├── domain/
│   ├── traits.rs                   # AiProvider
│   ├── types.rs                    # AiProviderConfig, ChatMessage, StreamChunk, AiError, tools
│   ├── factory.rs                  # AiProviderFactory + inventory
│   ├── budget.rs / ctx_yaml.rs / safety.rs
├── providers/
│   ├── openai.rs / anthropic.rs / deepseek.rs / ollama.rs / custom.rs
│   ├── compatible.rs / local_cli.rs / local_cli_presets.rs
│   ├── registry.rs / metadata.rs / http.rs
│   └── protocol/                   # openai_chat, openai_responses, anthropic, test_support
├── memory/                         # domain / extraction / injector / retriever / repository / org
├── skills/                         # SKILL.md 发现、解析、工具面与资源读取
└── application/
    ├── context.rs / schema_context.rs / schema_pipeline.rs / chat_injection.rs
    ├── prompt_resolver.rs / chat_request.rs / sql_generation.rs / single_turn.rs
    ├── filter.rs / schema_doc.rs / tool_loop.rs / tools.rs / db_tools.rs
    ├── mcp_tools.rs / tool_bridge.rs / write_proposal.rs / retry.rs
    ├── cancel.rs / ownership.rs / chat_session.rs
    └── ports.rs

crates/datazen-desktop/src/services/schema_context_source.rs   # 桌面注入
crates/datazen-desktop/src/commands/ai/                        # generate / chat / grant / memory / skills / write / config / prompts
```

Chat 和单轮用例接收宿主已选择的 Provider、语言、driver、schema seed 与安全处理后的输入；共享代码组装 prompt、请求、通用工具声明和结构化响应。共享层也格式化宿主已读取的 context 文件内容与连接诊断摘要；文件/连接配置读取及 egress 脱敏仍由 host 负责。连接 Profile、SchemaCache、查询历史、Provider 配置/凭据、MCP 工具发现、Tauri 事件、Runtime 工具调用与请求取消仍由 host 提供；共享层不读取本地存储或选择数据库会话。流式生命周期和工具宿主继续由平台适配器接线。

### 1.3 AiProvider Trait

```rust
#[async_trait]
pub trait AiProvider: Send + Sync {
    fn provider_type(&self) -> &str;
    fn display_name(&self) -> &str;
    async fn validate_config(&self, config: &AiProviderConfig) -> Result<(), AiError>;
    async fn initialize(&self, config: &AiProviderConfig) -> Result<(), AiError>;
    async fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse, AiError>;
    fn supports_streaming(&self) -> bool { true }
    fn supports_tools(&self) -> bool { false }
    async fn stream_complete(
        &self,
        request: &CompletionRequest,
        tx: tokio::sync::mpsc::Sender<StreamChunk>,
    ) -> Result<(), AiError>;
    async fn cancel(&self) -> Result<(), AiError> { Ok(()) }
    async fn reset(&self) -> Result<(), AiError> { Ok(()) }
}
```

### 1.4 Provider 协议层

多个 Provider 共享底层 HTTP 协议实现，避免重复代码。协议层位于 `crates/datazen/src/ai/providers/protocol/`，宿主引用 `datazen::ai`：

| Provider | 协议 | 模块 |
|----------|------|------|
| OpenAI | Chat Completions | `crates/datazen/src/ai/providers/protocol/openai_chat.rs` |
| DeepSeek | Responses API（含 reasoning） | `crates/datazen/src/ai/providers/protocol/openai_responses.rs` |
| Anthropic | Messages API | `crates/datazen/src/ai/providers/protocol/anthropic.rs` |
| Custom | 三选一：Chat / Responses / Anthropic | 对应 protocol 模块 |

`modules::ai::providers`（原 `packages/ai-providers`，D1.5 起 `ai-api` 契约一并迁入）只依赖 HTTP 客户端，不依赖 Tauri 与宿主存储：
Provider 配置的持久化留在宿主。启动时的两步拆成两个方法——
`AiProviderRegistry::ensure_registered()` 负责内置 Provider 的注册与去重，
并在**首次**调用时返回 `true`；宿主据此只在该次调用后读取已解密配置并交给
`AiProviderRegistry::restore_config()`，保证配置恢复与 Provider 注册同样只发生一次：

```rust
pub async fn ensure_ai_ready(&self) {
    if self.ai_registry.ensure_registered().await {
        if let Some(ai_config) = self.store.get_ai_config().await {
            self.ai_registry.restore_config(&ai_config).await;
        }
    }
    let lang = self.store.get_settings().await.language;
    self.prompt_resolver.ensure_ready(&lang).await;
}
```

`restore_config()` 内部只调用 `AiProvider::initialize()`（纯内存状态，无网络请求），
失败时记录 warn 并保持 Provider 未初始化，因此调用方无需处理错误分支。

### AI HTTP 出站边界

内置 Provider 与三种共享协议的模型列表、连接测试、普通与流式完成请求统一经
`datazen::ai::providers::http::HttpClient` 发送。该传输边界与数据库 `NetworkProvider`
的路由/隧道职责分离；不把 HTTP 请求伪装为数据库路由。

`HttpClient::default()` 使用 `PublicInternet` 策略。每次请求解析全部 A/AAAA 地址，任一地址
命中私网、环回、链路本地、共享地址或特殊用途范围就拒绝；随后将已批准地址固定到该次
连接，禁用环境代理和自动重定向，避免代理解析、DNS rebinding 与跨跳绕过。
地址拒绝与传输错误使用脱敏文案，不回显端点或凭据。每次实际请求新建固定地址的客户端，
目前以放弃跨请求连接池复用换取 DNS 校验和连接目标严格一致。

Provider/Registry 的 `new()` 及无客户端参数的模型获取均采用受限默认策略。
桌面宿主通过 `with_http_client` 和 `fetch_remote_models_with_client` 显式采用 `HttpClient::desktop()`，保留用户配置的本地 Ollama、
私网网关及企业环境代理。桌面同样不自动跟随重定向，并保持 HTTP(S)/userinfo URL 校验；宽松桌面策略由 reqwest/可信环境代理执行目标 DNS，支持仅在代理侧可解析的域名。服务端适配尚未落地；未来适配必须使用
`AiProviderRegistry::with_http_client(HttpClient::default())`，或通过公开的 `EgressPolicy`
trait 注入管理员出站策略，并将相同客户端传给 `fetch_remote_models_with_client`。
模型列表保留 10 秒连接超时与覆盖解析、请求及读体的 30 秒总超时。
各内置 Provider 也提供 `with_http_client`。策略由部署方构造，不能从用户 AI 配置开启私网。
外部 inventory Provider 属于可信原生扩展，其自有网络实现需由部署方另行审查。

### 1.5 AI IPC 命令

| 命令 | 功能 | 流式 |
|------|------|------|
| `ai_generate_sql` | NL2SQL | Tauri Events |
| `ai_diagnose_error` | SQL 错误诊断 | - |
| `ai_analyze_explain` | EXPLAIN 计划 AI 分析 | - |
| `ai_chat` | AI 对话（Ask/Agent；DB/MCP/Skill/插件/Workflow tools） | Tauri Events |
| `ai_cancel` | 按调用 ID + owner 取消流 | - |
| `ai_parse_filter` | 自然语言筛选解析 | - |
| `ai_generate_schema_doc` | Schema 文档生成 | - |
| `ai_diagnose_connection` | 连接故障排查 | - |
| `ai_analyze_queries` | 查询历史分析 | - |
| `ai_get_config` / `ai_save_config` / `ai_delete_config` | Provider 配置与凭据 | - |
| `ai_get_settings_config` / `ai_save_settings_config` | Profile、安全门、记忆、Skills 设置 | - |
| `ai_connection_notes_get` / `ai_connection_notes_set` / `ai_connection_context_counts` | 连接笔记与上下文统计 | - |
| `ai_memory_*` | 记忆列表/搜索/创建/更新/确认/拒绝/纠正/失效/统计/导出/清理 | - |
| `ai_org_memory_list` | 组织记忆只读缓存列表（发布/撤销走 server API） | - |
| `ai_sessions_*` | 会话 upsert / list / get / delete / export | - |
| `ai_list_skills` | 列出可用 Skill（受设置开关约束） | - |
| `ai_propose_write` / `ai_apply_write` / `ai_deny_write` / `ai_list_write_audit` | 写入提案、一次授权、拒绝与审计 | - |
| `ai_grant_editor_session` / `ai_revoke_editor_grant` / `ai_touch_editor_grant` | 编辑器会话借用授权 | - |
| `workflow_list` | 列出所有 Workflows | - |
| `workflow_execute` | 执行 Workflow | - |
| `workflow_save` / `workflow_delete` | Workflow CRUD | - |
| `workflow_reload` | 重新加载 Workflows | - |
| `workflow_get_history` / `workflow_delete_history` | 执行历史管理 | - |
| `prompt_list` / `prompt_get` / `prompt_set` / `prompt_reset` | Prompt 覆盖管理 | - |

### 1.6 SchemaContextBuilder

构建紧凑 DDL 作为 LLM 上下文：
- 首次仅发送表名列表（减少 token 消耗）
- LLM 需要时再补充详细列/约束信息
- 支持 token 预算控制

### 1.7 PromptResolver

AI Prompt 模板管理（替代原 `PromptBuilder`），统一使用英文系统 Prompt，并通过注入强约束语言指令输出当前应用设置的语言：

**解析优先级**：
1. 用户覆盖 — `prompt_overrides.json`（通过设置界面修改，按场景存储）
2. 驱动覆盖 — `DatabaseDriver::prompt_overrides()`（运行时按连接的驱动类型动态应用）
3. 资源文件模板 — `crates/datazen/resources/prompts/*.md`（编译期嵌入 + 运行时覆盖）
4. 编译时嵌入 — `embedded_default()`（编译期二进制兜底）

**语言控制机制**：Prompt 模板统一保持英文以最大化模型指令遵循与工具调用稳定性；自然语言输出通过 `inject_language_hint` 动态注入系统指令，强制模型输出当前应用配置语言（如简体中文、英文等）。

**Prompt 场景**（`PromptScenario`枚举）：

| 场景 | 模板文件 | 用途 |
|------|---------|------|
| `Nl2Sql` | `nl2sql.md` | 自然语言转 SQL |
| `Diagnose` | `diagnose.md` | SQL 错误诊断 |
| `NlFilter` | `nl_filter.md` | 自然语言表筛选 |
| `SchemaDocSelectTables` | `schema_doc_select_tables.md` | 选择 Schema 文档表 |
| `SchemaDoc` | `schema_doc.md` | 生成 Schema 文档 |
| `ConnectionDiagnose` | `connection_diagnose.md` | 连接故障排查 |
| `QuerySummary` | `query_summary.md` | 查询历史分析 |
| `ExplainAnalysis` | `explain_analysis.md` | EXPLAIN 计划分析 |
| `Chat` | `chat.md` | AI 侧边栏对话 |
| `WorkflowGenerate` | `workflow_generate.md` | AI 辅助 Workflow 生成 |

**模板存放位置**：`crates/datazen/resources/prompts/*.md`

**运行时加载**：首次使用 AI 时加载至内存缓存。

### 1.8 AI 流式响应

`StreamChunk` 包含 `content` 和 `reasoning` 两个独立字段：
- `content` — 正式回答内容
- `reasoning` — 模型思考/推理过程（`reasoning_content` from OpenAI/DeepSeek）
- 前端 `aiStore` 分别累积两个字段，完成后合并到 `AiChatMessage`
- 聊天界面将推理过程渲染为可折叠区域（默认折叠）
- NL2SQL 在流完成时通过 `extractSqlFromResponse()` 过滤非 SQL 内容

### 1.9 AI 上下文引用（@ Mentions）

所有 AI 输入区域支持 `@` 引用本地文件作为上下文：

**后端**（`commands/context.rs`）：
- `context_get_dir` — 获取上下文目录路径
- `context_list_files` — 列出目录中的文本文件（递归扫描，扩展名白名单）
- `context_read_files` — 读取选中文件的内容（512KB 大小限制，路径遍历防护）

**支持的文件类型**：`.txt`, `.md`, `.sql`, `.json`, `.yaml`, `.yml`, `.csv`, `.toml`, `.xml`, `.html`, `.css`, `.js`, `.ts`, `.py`, `.sh`, `.log`, `.conf`, `.ini`, `.cfg`, `.env`, `.properties`

### 1.10 NL2SQL 大量表优化

针对包含大量表（数千个）的数据库，NL2SQL 模块提供以下优化：

#### search_tables 工具

`search_tables` 是 AI DB tools 中新增的关键字搜索工具（大小写不敏感的子串匹配），支持 `limit` 参数。当数据库表数量超过 500 个时，`SchemaContextPipeline` 的系统提示会自动引导 LLM 优先使用 `search_tables` 按关键字查找相关表，而不是使用 `list_tables` 列出全部表名。

#### .ctx.yaml 表组上下文文件

用户可创建 `.ctx.yaml`（或 `.ctx.yml`）文件来定义命名的表组：

```yaml
groups:
  - name: "User Management"
    tables:
      - users
      - roles
      - permissions
  - name: "Orders"
    tables:
      - orders
      - order_items
```

当用户在 NL2SQL 输入中 `@` 引用 `.ctx.yaml` 文件时，后端会：
1. 解析 YAML 提取所有表名（跨组去重）
2. 将表名合并到 pinned tables 列表
3. 由 `SchemaContextPipeline` 实时获取这些表的 DDL
4. 注入到系统 prompt 中

普通上下文文件（非 `.ctx.yaml`）仍按原有方式作为文本附加到用户消息。

**解析模块**：`crates/datazen/src/ai/domain/ctx_yaml.rs`

**前端识别**：`ContextPicker` 中 `.ctx.yaml` 文件使用 `Layers` 图标区分于普通文件。

### 1.11 AI Chat 工具面与 MCP 集成

`ai_chat` 的流式 tool loop 不是固定五个工具；工具面由 Ask/Agent 模式、连接绑定、schema seed 与安全策略共同决定：

1. **DB tools** — Ask 不挂载任何 DB 工具，只保留 `ask_questions`。Agent 在 `attach_db_tools` 为真时先有 `list_connections`、`list_databases`、`list_tables`、`search_tables`、`get_table_schema` 五个只读元数据工具；本次 Chat 绑定到具体连接时，`agent_db_tool_definitions(true)` 再追加 `query_readonly`、`sample_rows`、`propose_write`，随后由 `dbToolPolicy` 过滤：`disabled` 去掉全部 DB 工具，`read_only` 去掉写入提案 `propose_write`，`require_confirm` / `unrestricted` 保留三者。schema seed 返回 `attach_db_tools=false` 时，Agent 连五个元数据工具也不挂载。DB 工具经共享 Runtime resource execution / Driver Command API 执行。
2. **MCP Client tools** — 只有 Agent 注入；来自 Settings 中已连接且 `enabledForAi` 的外部 MCP Server，qualified name 形如 `mcp/{serverId}/{toolName}`，再按 `mcpToolPolicy` 过滤。Ask 的 `mcp_tools` 在共享用例中被置空。
3. **Skill / 插件 / Workflow 桥接工具** — 只有 Agent 且 Settings 显式启用时才加入当轮工具面；Skills 见 §1.16，插件/Workflow 桥接见 §1.13。

实现要点（Tauri 适配在 `crates/datazen-desktop/src/commands/ai/chat.rs`，共享工具定义与循环在 `crates/datazen/src/ai/`）：

- MCP 工具面已端口化：共享消费者端口 `McpToolBroker` 定义在 `crates/datazen/src/ai/application/ports.rs`，`mcp_tools.rs` 负责 qualified 命名、`ToolDefinition` 映射、策略过滤与 `String` 执行契约；桌面实现位于 `crates/datazen-desktop/src/services/feature_ports.rs`，stdio 子进程发现与生命周期仍在 `McpClientManager`。web 形态可用 HTTP/SSE 实现同一端口（见[边界方案 §8 M3](../../archive/development/host-boundary-followups.md#8-跨形态一致性收敛m-系列)）。
- Native Rune Agent 也实现同一 `McpToolBroker` 端口（`crates/datazen-rune-host/src/native_ai_mcp_broker.rs`），复用 Native Settings 中已连接的 `NativeMcpClientManager`；每次发现工具和派发调用都会重读配置，要求 server `enabled` 且 `enabledForAi`（缺省为 `true`），设置不可读时关闭工具面。`mcpToolPolicy` 沿用共享过滤器，`require_confirm` 通过现有 Native MCP approval bridge 显示单次工具授权并沿用参数脱敏。Native Skills、插件和 Workflow 桥接尚未接入同一 Agent 工具循环。
- `ai/chat_request.rs` 组装通用 Chat 请求与工具定义；`ai/tool_loop.rs` 识别 `mcp/` 前缀并经 `AiToolLoopHost` 调用 MCP，DB tool 与 MCP tool 可在同一轮对话中交替执行。
- Agent 未连接 MCP Server 时只暴露 DB tools；Ask 始终只有 `ask_questions`，不会因为配置了 MCP 或启用了插件而获得工具。

配置与连接管理见 [`mcp.md` — MCP Client AI 集成](./mcp.md#mcp-client-ai-集成)。

### 1.12 会话、目标与取消

AI 侧与数据库的接触分两类，边界互不重叠：

**一、会话语义（诊断 / NL2SQL / EXPLAIN 分析 / Schema 文档）——只消费已存在的会话，不创建。**

- 这些 IPC 的形参是 `db_session_id`（运行时会话 ID），不是 `connectionId`；`ai_chat`、SQL 生成、诊断、过滤与分析通过 Runtime session adapter 获取 live session/driver，不把运行时 ID 当持久化连接 ID。这条边界由契约测试直接对源码断言：会话语义命令的形参必须含 `db_session_id` 且**不得**含 `connection_id`，且命令体内不得出现「把名为 `connection_id` 的变量喂给 `get_session`」的写法（`commands/ai/ipc_contract_guards_tests.rs`）。
- **`ai_chat` 的 schema 上下文是尽力而为，但降级的方向和直觉相反**。`crates/datazen-desktop/src/commands/ai/chat.rs` 借用 Runtime live session 后构建 schema 上下文：会话取不到时这一整块被静默跳过，不追加 schema system prompt，而 `attach_db_tools` 保持初值 `true`，因此 DB tools 仍会加入模型请求。会话失效时的实际后果是「模型拿不到 DDL 上下文」，不是「失去模型自己查表的能力」。
- 管线返回 `Err` 时 host 会记录 `warn!` 并把 `attach_db_tools` 置为 `false`。共享 `crates/datazen/src/ai/application/schema_pipeline.rs` 会吞掉表名和 pinned schema 的读取错误；仅在 provider 不支持 tools、而 fallback schema 也失败时向 host 返回错误。**对支持 tools 的 provider，这条告警并禁用 DB tools 的分支不可达。**
- 与之对照，配置语义的诊断命令（`ai_diagnose_connection`）不碰会话，连接配置缺失时返回 `CommandError::NotFound`（`crates/datazen-desktop/src/commands/ai/generate.rs`）。
- **目标不切库**。AI 与其他消费方一样把目标 database / schema 随命令传递；宿主不实现生产环境的切库路径。

**二、配置语义（`ai_diagnose_connection`）——收 `connectionId`，读的是落盘配置**，用于「连不上」的故障排查，与已建立会话无关。契约测试同样钉住这一侧。

**三、唯一的反向映射：`ai_analyze_queries`。** 它收运行时会话 ID，但**不碰会话**——把该 ID 反查成所属的 `connectionId`，再按连接过滤查询历史。这样「AI 分析这个面板的历史」不会把同名的其它连接的历史混进来。反查失败时退化为不按连接过滤，而不是报错。

**四、AI 独立工具调用与 MCP 共用 `DatabaseToolHost`，SQL 执行经共享 Runtime 执行器；显式授权时改走编辑器会话（见第六点）。** 当前桌面 adapter 按持久化 `connectionId` 解析 schema metadata 所需的 live session/driver，并把 SQL 命令交给共享 `ResourceExecutionHost`/Runtime。`editorGrant` 模式跳过独立目标执行，直接借用授权记录中的编辑器 session handle；它不会拥有或关闭该会话。

**五、取消是 AI 自己的注册表，且按 owner 隔离。** AI 侧用一张按「调用 ID + owner 指纹」登记的取消令牌表（`crates/datazen/src/ai/application/cancel.rs`，宿主按需直接引用 `datazen::ai::cancel::CancellationRegistry`）：

- `register(request_id, owner_fingerprint)` 在开始时登记、`unregister(request_id, owner_fingerprint)` 在结束时注销；owner 指纹由 `OwnerRef` 的稳定身份构成（桌面为本进程 `clientInstanceId`）。
- `cancel(request_id, owner_fingerprint) -> CancelReceipt` 返回三态：`marked`（已登记标志并触发 token）、`alreadyFinished`（未注册：已完成 / 已取消 / 从未开始）、`forbidden`（同名请求属于另一个 owner，**不动它**）。伪造的 `request_id` 不能取消别的客户端的流（CM-53）。
- 两段式取消：先登记标志、再触发 `CancellationToken`；工具循环在轮次开始、流式轮次结束、以及每次工具派发前检查取消。终止 chunk 必须是 `done: true, cancelled: true`——**不得把取消伪装成正常完成**；取消路径不写新历史，只回收本次 AI 自有资源。
- `cancel_owner(owner_fingerprint)` 用于客户端整体离开时只停自己的流（目前由前端释放链路与 grant 撤销配合使用，尚无后端独立调用点）。
- 它与长任务机制互不相通，key 也不同（AI 是调用 ID，Job 是 job ID）。AI 调用取消状态只在内存；P5 迁移三件套 Job API 使用 AppDb `JobHost` 的持久 cancel intent。

**六、显式 editor 会话授权（P6 §14.4 / CM-53）。**

AI 默认**独立操作**：每个 DB 工具调用经共享 `ResourceExecutionHost` → ExecutionGateway 借一次性资源，看不到某个编辑器会话里的临时对象。用户显式授权当前编辑器会话后，工具改在**该编辑器的固定 runtime session** 上执行（同队列、临时对象可见）；授权可撤销，撤销后新调用明确拒绝且编辑器资源仍存活。

- 请求携带 `AiTargetClaim`：`{kind: "independent"}` 或 `{kind: "editorGrant", grantId, claimedClientInstanceId, editorSessionId}`（`crates/datazen/src/ai/application/ownership.rs`）。
- 共享授权策略 `crates/datazen/src/ai/application/ownership.rs` 提供 `AiGrantRegistry` 与 `AiGrantService`：`issue / verify / verify_claim / touch / revoke / revoke_for_editor_session / purge_expired`，并负责 grant 的 database 目标绑定与结构化 DB tool-result attribution。记录含 `client_instance_id`、`editor_session_id`、`owner_fingerprint`、`connection_id`、`database`、`config_revision`、`deadline_ms` 与编辑器活会话句柄 `SessionHandle`。时间全部由调用方注入（`now_ms`），默认 TTL 15 分钟，活动对话经 `touch` 续期。`verify_claim` 先计算本次拒绝原因，再清理过期记录，因此发现过期 grant 的请求仍返回 `aiGrantExpired`，后续请求才会看到记录已回收。
- IPC：`ai_grant_editor_session`（经 `OwnerIntent::Editor` 归属校验，claimed client 与本机实例不符即拒绝；再核验句柄指向活会话并钉住配置版本）、`ai_revoke_editor_grant`、`ai_touch_editor_grant`。`ai_chat` / `ai_generate_sql` 增参 `targetClaim`。
- 执行分流：独立调用走一次性 Runtime 资源；`editorGrant` 调用先 `verify_claim`，失败按 `AiGrantRejection::code()` 明确报错（`aiGrantUnknown` / `aiGrantClientMismatch` / `aiGrantSessionGone` / `aiGrantExpired` / `aiGrantRevoked`），**禁止静默降级为独立操作**；成功则经 `resource_execution::execute_with_existing_session` 借用编辑器句柄执行，目标与授权记录不一致时在派发前拒绝。
- **借用而不拥有**：grant 执行走 `resource_execution::execute_with_existing_session`——只借用编辑器会话句柄，执行器**不关闭也不回滚**该会话。此前用 `RetainedSession` 包装会在 drop 时关闭编辑器会话，已废弃。
- 工具指定的 `database` 与授权记录不一致时在派发前拒绝；未指定时用授权记录补齐，目标规范化由共享执行器统一完成（因此对象寻址命令如 `get_table_schema` 走同一条 `prepare` 路径）。
- 结果归属：DB 工具结果 JSON 附 `attribution`：`{kind: "independent" | "editorGrant", grantId?, editorSessionId?}`。这是**面向模型与审计的来源标注**，不回流前端 UI；前端消息上的归属元数据由 `targetClaim` 直接构造。

- **归属校验由共享 grant 策略完成**（runtime 的 `get_session` 只按 org/principal/clientInstanceId 过滤，同进程两个 pane 在它眼里没有区别）：`verify_session_ownership` 逐项比对 `SessionView.owner` 的 clientInstanceId 与 editorSessionId、会话所在 connectionId、以及 profile 当前 configRevision，任一不符即具名拒绝；非 editor owner（Job/WorkflowBlock/ClientSession）一律拒绝。Tauri 适配器只读取活 `SessionView` 和 profile revision，再调用该纯策略。单测覆盖「同 client 的另一个 pane」「另一 client」「另一连接」「旧 revision」「非 editor owner」五种拒绝。
- **回收已接线**：`close_session` 在关闭（含关闭被拒）后撤销借用该 db session 的 grant；`platform_update_profile` / `platform_disable_profile` 撤销该连接上的全部 grant（revision 变更使会话失效）；`verify_claim` 与 `issue` 顺带 `purge_expired` 回收过期记录。

**七、验收落点。**

- H 层（已跑）：`crates/datazen/src/ai/application/ownership.rs` 的 grant 生命周期与三条撤销轴（按 grant / 按连接 / 按借用的 db session）；`ai/cancel.rs` 的 owner 隔离与三态回执；`ai/tool_loop.rs` 的取消终态（`done && cancelled`，且取消后不再派发工具）；`crates/datazen-desktop/src/commands/ai/grant.rs` 的六条归属拒绝。
- F 层（已编写、**尚未执行**）：`e2e/specs/ai-grant-lifecycle-journey.ts` 通过真实 IPC 驱动 `open_session → ai_grant_editor_session → touch/revoke → 伪造 client / 他 pane 拒绝 → close_session 后 grant 失效`。它不调用 Provider，因此不依赖 AI 密钥。
  **发布前必做**：`pnpm tauri:build:webdriver` 后执行该 spec（`pnpm e2e`）。本地 DMG 打包失败不算功能阻塞，以应用启动与 WDIO 结果判定；执行结果须回写本节，把「尚未执行」改成实测结论。在这条跑通之前，CM-53 的 F 层不合格，P6 不关闭。

> 当前限制（P6 未关闭）：上述 F 层旅程尚未在 packaged app 上执行，§9 那条旅程目前只有 H 层实测证据；MCP 工具仍走各自会话，`editorGrant` 只覆盖 DB 工具。仅 PG + MySQL 在本轮验证范围内。

### 1.13 Ask / Agent 与工具面

`AiAgentMode` 只有 `ask` 与 `agent` 两档，默认 `ask`。模式是**请求级输入**，不是前端提示词：

- **Ask**：Provider 请求不挂载任何数据库、MCP、插件或 Workflow 工具；只保留 `ask_questions`（必要时向用户追问）。适合解释、改写、纯文本推理。
- **Agent**：`attach_db_tools` 为真时先挂载五个只读元数据工具（`list_connections` / `list_databases` / `list_tables` / `search_tables` / `get_table_schema`）；只有当前 Chat 绑定到具体连接时，才追加 `query_readonly`、`sample_rows`、`propose_write`。随后统一由 `dbToolPolicy` 过滤：`disabled` 去掉全部 DB 工具，`read_only` 去掉非只读的 `propose_write`，`require_confirm` / `unrestricted` 保留全部。所有 DB 工具都绑定当前 Chat 的 `connection_id`，请求里不会出现其他连接。

`query_readonly` 必须经共享 SQL guard（只允许 SELECT/EXPLAIN/SHOW 等只读语句），默认 100 行、硬上限 1000 行；`sample_rows` 由宿主用方言安全引用标识符并生成有界查询，默认取安全门的 `maxSampleRows`、硬上限 100 行。宿主在派发前再次核对连接、数据库与目标，跨连接请求直接拒绝，不做静默改写。

安全门 `AiSafetyGateConfig` 的 `dbToolPolicy` / `mcpToolPolicy` 取 `disabled | read_only | require_confirm | unrestricted`；`requireSqlConfirm` 只对模型生成的 SQL 工具生效。`maxToolRounds`、`maxToolTokens`、`maxToolResultBytes`、`maxToolDurationSecs`、`apiRetries` 都是可配置值，默认 30 轮、2 次重试；取消不重试。工具循环对每一轮重新检查取消令牌，停止时返回 `done:true, cancelled:true`，不把取消伪装成正常完成。

外部工具与桥接工具在同一工具循环中路由：

- MCP Client 工具使用 `mcp/{serverId}/{toolName}` 命名空间；只读策略会过滤掉名称/参数启发式判定为写入的工具，`require_confirm` 在调用前走审批端口。
- 插件工具使用 `plugin_<pluginId>__<toolName>`，Workflow 工具使用 `workflow_<id>`；只有设置中显式启用的 id 才会出现在当轮工具面（每轮重新解析，关闭后立即消失）。
- 桥接结果先经 Provider 边界脱敏，再受 64 KiB 上限约束；Workflow 只有所有可达步骤（含错误回退）可静态判定为只读时才直跑，否则走 5 分钟审批（Allow once / Deny / Timeout / Cancel）。

### 1.14 上下文快照、会话与流式

Chat 请求可以携带结构化 `AiChatContextSnapshot`：当前编辑器 SQL、选区、最近错误、结果预览（columns/rows/rowCount/elapsedMs，前端先截断）与手选 `@` 文件。共享层按「连接笔记 → 当前 SQL/选区 → 错误 → 结果预览 → 手选上下文」拼装，受 `maxContextBytes` 限制；发送时前端冻结快照，之后编辑器变化不影响已发出的请求。文件内容仍由宿主读取，共享层只格式化已读取内容。

会话身份优先使用持久化 `connectionId`，而不是运行时 `dbSessionId`：同一连接重开、运行时 ID 变化后仍命中同一 Chat 会话；前端 `computeSessionKey` 保证切换连接不串会话。AppDb v8 的 `ai_sessions` 保存会话标题、连接、数据库、消息与时间戳，支持列表、读取、删除和导出；会话持久化不改变 Provider/MCP 的权限边界。

流式事件仍是 `ai:stream-chunk` / `ai:stream-error`：`content` 与 `reasoning` 分开累积，结束时合并为一条消息；推理区域默认折叠。所有 AI 流共用按「调用 ID + owner 指纹」隔离的取消注册表；同名请求属于其他 owner 时返回禁止，而不是取消别人的流。

### 1.15 记忆：分层、检索、注入与组织记忆

**本地记忆。** AppDb v7 新增 `ai_connection_notes`、`ai_memories`、`ai_memories_fts`（三触发器同步）、`ai_memory_audit`。记忆按 `scope_type` 分为 `user / connection / database / schema / table / column / org`，带有 `kind`、`subject`、`content`、`confidence`、`status`（active/archived 等）和版本信息；检索按组织 + 主体 + 上下文分层打分，FTS 只用于找候选，最终注入前仍逐条校验状态与可见范围。

**注入。** `MemoryMode` 为 `off / ask / auto`；`off` 不读记忆，`ask` 只在用户明确请求时检索，`auto` 在每轮按上下文检索。注入结果带稳定引用 `M1`、`M2`…，前端可显示引用来源；注入审计按 memory id 写 `action=inject`，detail 只含稳定引用与会话 actor，不记录记忆正文。`cloudPolicy` 为 `normal_only / allow_internal / disable_cloud`：`disable_cloud` 完全禁止云端 Provider 使用记忆，`normal_only` 不发送 internal 敏感级别内容。候选抽取只产生待确认候选，`autoLearn` 也不直接写入；用户确认/拒绝/纠正后才改变记忆状态。

**组织记忆。** 组织记忆的权威存储在 server：`V10_ORG_MEMORIES` 创建 `org_memories`（主键 `organization_id + id + version`、active/revoked 状态）和 `org_memory_audit`。组织只来自认证会话 `SessionIdentity`，绝不由请求体指定；成员只能读，发布/撤销要求真实 `Role::OrgAdmin`（`PolicyService::is_org_admin`），没有桌面本地管理员角色。发布即审批并生成 `max(version)+1`，同时把旧 active 版本标记为 revoked；撤销把该记忆所有 active 行置为 revoked。列表与注入只取 active 版本，因此撤销后下一次检索立即不可见。

服务端 API：`GET /api/v1/org-memory`（成员）、`POST /api/v1/org-memory`（管理员）、`DELETE /api/v1/org-memory/{id}`（管理员）、`GET /api/v1/org-memory/audit`（管理员）、`POST /api/v1/org-memory/{id}/injections`（成员上报注入结果）。跨组织对象按 404 处理，不暴露存在性。审计只含组织、memory id、版本、动作、actor、decision 与时间，不含 subject/content/凭据。

桌面端没有组织角色，因此**不伪造本地管理员**：桌面只把 server 同步/缓存的 org 记忆作为只读列表展示（`ai_org_memory_list`），所有本地创建、更新、确认、拒绝、删除、清空、标失效和学习候选都拒绝 `org` scope；本地私有记忆没有上传路径。组织发布/撤销仍由 server API 的真实管理员完成。本地缓存查询只返回 `status=active` 的 org 行，retriever 合并后再次过滤，保证撤销/归档不会继续注入。

### 1.16 Skills

Skills 默认关闭。启用后从 `~/.agents/skills` 与可选的自定义目录发现 `SKILL.md`，解析稳定 id、名称、描述、版本、资源清单与元数据；`customDir` 只能指定一个额外目录，路径穿越和符号链接逃逸被拒绝。`autoUse=false` 时只暴露设置中显式选择的 stable id；`autoUse=true` 也只通过工具按需加载，不在每轮自动把正文塞进 prompt。

工具面固定为 `list_skills`、`use_skill`、`read_skill_file`：列表只含已启用且可见的 skill；`use_skill` 加载正文；`read_skill_file` 只允许读取该 skill 目录内的声明资源，大小与路径都受限。Skill 内容属于用户文件，仍走统一的 Provider 边界脱敏；关闭开关后工具立即消失。

### 1.17 Provider 预设与本地 CLI Agent

API Provider 除内置 OpenAI、Anthropic、DeepSeek、Ollama、Custom 外，还包括 Gemini、Qwen、MiniMax、OpenAI-compatible、Anthropic-compatible；兼容端点只改变协议/默认 endpoint，不绕过 `HttpClient` 的出站策略、私网限制与超时。

本地 CLI Agent 复用同一 `AiProvider` trait，覆盖 8 个 preset：Claude Code、Codex、Cursor、OpenCode、Grok、Qoder、CodeBuddy、Pi。适配器只从 allow-list 继承环境变量（`PATH`、用户目录、区域/临时目录等），不把 `*_API_KEY`、token、代理凭据或 shell 配置带进子进程；prompt 只写 stdin，不出现在 argv/进程表；每次调用有独立工作目录和超时。stdout 作为 `content` 流，stderr 只以脱敏后的 `reasoning` 流回传；取消/超时杀死整个进程组，子进程残留 pipe 不能把完成变成无界等待。Settings 只显示 basename 和可用性，不回传完整可执行路径或凭据。

### 1.18 写入提案与一次授权

Agent 永不直接执行写语句。`propose_write` 生成一个**可审阅、不可执行**的提案：

- 绑定 `connectionId`、database、逐字节 SQL、SHA-256 `sqlHash` 与 300 秒过期时间；`proposalId` 同时是一次性 apply token。
- 返回静态影响摘要（语句数、涉及表、是否有 WHERE、是否 destructive、是否改 schema）、可选 review diff；这些信息由 SQL 解析生成，不执行语句。
- 生产环境或只读连接仍展示提案，但 `production_protected=true`、`apply_allowed=false`，永远不会被应用。
- `ai_apply_write` 必须同时匹配 token、连接、库和精确 SQL；服务端重新跑 SQL guard 与生产/只读检查，首次成功即消费 token，重复、过期、任一字段不匹配都拒绝。`ai_deny_write` 显式丢弃提案。
- 应用动作走现有 `DatabaseToolHost::execute_target` 单一执行入口；审计记录 who、连接、库、语句 hash/摘要、decision 与结果，不记录完整 SQL 或参数值。

Rune 工作区的 Agent 使用当前加密模型配置和共享流式工具编排。模型配置允许审阅写入时，`propose_write` 绑定已打开的 SQL 连接与当前库，由主窗口显示提案。确认时宿主重新校验连接会话、配置版本、生产保护及逐字节 SQL，然后通过执行网关提交，并用回执显示影响行数。该工具只发送对话及逻辑连接和库标识，审计保存在资料目录的 `ai/write-audit.jsonl`。

### 1.19 安全门与审计边界

- 凭据、token、连接串、原始结果行、MCP 原始 payload 不进入 prompt；`redact_for_gate` 是共享层唯一公开脱敏入口，Provider 边界会再次处理。
- `AiDataEgressLevel` 为 `strict / sample_masked / unrestricted`：strict 只发 schema 元数据；sample_masked 只发脱敏样本；unrestricted 才允许用户明确选择的完整上下文。结果类字段（`rows`、`records`、`resultSet`、`payload` 等）在识别为数据负载时整体剔除，不能靠改字段名绕过。
- MCP 审批与桥接审批都要求 Allow once；5 分钟超时/Stop 均拒绝。审计写入 `mcp-audit.jsonl`，只含 who/when/connection/tool/rowCount/decision/requestId，不写 SQL/参数/凭据；写入失败只告警，不阻断调用。
- T25 组织记忆审计与 T24 写入审计都使用结构化字段，不复用含正文的日志。

> T26 只折叠实现结论；其过程文档（含 `ai-assistant-parity-prd.md`）已于 W8 收官后移入 `docs/archive/development/`，结论以本节为准。
