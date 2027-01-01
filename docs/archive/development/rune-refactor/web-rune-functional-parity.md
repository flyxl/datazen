# Web Rune-only 功能接线与结项清单

基线：round 296 产品提交 `b6492521c1a164d20d3f6189eaee7e1dba59f4d5`。本清单区分 **真实已验证**、**源码已接/待实际验收**、**尚未接线** 与 **Web 不适用**。不把 HTTP 路由存在、React 组件存在或 Rune 能渲染控件当作功能已经通过。当前云端没有完成真实浏览器 mounted 验收（此前 Chromium AF_UNIX 启动受限）；独立 WebAssembly state carrier + 真实 Server/DB 证明不等同 mounted UI。不得据此宣称已替代整个 Web 前端。

## 入口、依赖和部署

- `packages/web/src/main.tsx` 默认动态加载 `@datazen/frontend/app` + `platform/web/assembly.ts`，仅 `?ui=rune` 选择同一包的 Rune WASM；`rune-ui.ts` 在非 Rune-only mode 仍有默认 Web UI 返回链接。
- `packages/web/vite.config.ts` Rune mode 在解析 import 前替换入口，且 build 拒绝解析 React/frontend module；`build:rune-only` 产出 `dist-rune`。此前独立 Rune-only 构建产物与依赖闭包已证不含 React，不代表根 `pnpm build` 已切换。
- `packages/web/package.json` 默认 build 及依赖仍含 React、CodeMirror、Zustand、frontend，根 `package.json` build/bundle 仍使用该默认。开发部署 `deploy/dev/Dockerfile.dev` 也仍构建并拷 `packages/web/dist`。生产 `deploy/Dockerfile` 当前 frontend stage 仅占位目录 `/webapp/dist`，不能将其记为已发布任一可运行 Web 版本。
- 保留历史 Tauri 0.3.0 视觉基准与仍有独立消费者的 React/Tauri 资产/测试。待下表适用能力真实结项、Rune-only 默认入口和部署完成时，再移除无人消费的旧生产入口/依赖；React 删除不计入 Rune Rust 减量。

## 领域、原有真实服务面及 Rune 状态

原 Web 默认装配参考 `packages/web/src/platform/web/assembly.ts`、`httpRoutes.ts`、`webUnsupportedMethods.ts`。其后者明确拒绝旧直接桌面 IPC（包括 get_connections/save_connection/test_connection/delete_connection）；因此不能假设 React 桌面表单在 Web 已完整接通。以下“已有”是实际 Web 服务/装配契约或已证真链路，不是对全部 React 默认界面进行过 mounted 实测。

| 功能 | 已有 Web 基线/Server 合同 | Rune 296 现状、结项差距 |
|---|---|---|
| 启动、登录、主体 | 同源 auth/login、getPlatformIdentity，cookie/CSRF 与 Runtime policy；当前 Server 单组织，不能凭空新增多组织切换 | Rune `rune-ui.ts` 真 identity，401 明确 Sign in 链接；WebGPU/HTTPS 启动 gate，真合成登录 HTTP 已验。外部 IdP 登录/登出、会话过期及实际浏览器挂载未验。 |
| 连接档案与能力目录 | domain `listConnections`、`listConnectionDrivers`、create/patch/disable 路由；组织、配置 CAS、票据、凭据 vault。旧直接 IPC 明确 unsupported | 真 PG profile 创建/查询、重命名/重开已验证（先前轮次）；296 同登录降权、旧票据 / 成员403、Admin201 唯一落库，打开新增窗口才取能力目录、晚到 epoch 丢弃已验。仅 linked 直接网络 SQL。**Test Connection、完整目标/凭据编辑、删除/禁用、导入导出、分组/实际SSH代理编辑还未接**。后续内部一次性真资源 probe 不等于已开放 UI/HTTP；需实际权限+预算+无副作用后才接。 |
| Navigator / 真实目录 | session + executeAtTarget + list_databases/list_catalog，明确数据库/关系目标 | 真 PG 多库、SQLite 单库、点号字面关系、惰性目录、依据真实 category/权限已验；旧 snapshot 不得覆盖更晚 refresh。待真实 mounted 展开/重绑、关系各类型/权限、非 SQL 工作台。KeyValuePort 未接，不能依据别称猜能力。 |
| SQL / Editor | get/attach/detach/closeSession、executeInSession/executeAtTarget、execution SSE/artifact；server runtime 事务/取消/owner | 真 PG/SQLite 同页签重复 read-only 运行、独立 tab/lease、SSE Stop 终态、零行 schema、预算及实际关闭已验；UI 复用 Native 同一编辑器。Web FFI 仅 read-only 单语句执行，编辑 SQL/多语句/真实事务、历史/收藏与写权限、取消后的异常恢复、共享精确 typed result 尚需接。不能从无 header 编造列，旧 untagged 不能还原 SQL NULL vs JSON null、decimal 等。旧 desktop-only IPC 不应暴露。 |
| Table Data / Grid | `getTableData`、`previewTableReadSql`、行数估算、FK、pending change preview/commit、result-cell preview/commit、named views | Rune exact target 与分页、sort/filter、raw JSON 原字节保大整数已接并有真 PG/SQLite 证据；296 route20/20（包含 ACL、预览/估算/named views），实际 PG 预览没有执行返回 SQL 的过滤值。然而原296 preview 文本缺限定 schema，而实际执行有且返回正确目标不是同名 decoy，已记独立修复，不能声称 byte-exact。Rune Grid Web 明示 read_only：公开 `commit_cells` 尚未接，不能借旧 Memory；字段、结构、跨页编辑、named views/ FK 完整 UI、SQL preview、表数据实际导出均有缺口。 |
| ER / QueryBuilder / 结构、DDL | driverGateway/target commands 及现有 Core schema/ER contract；目标/命名空间显式 | WebAdapter SchemaPort/SqlWorkspacePort 默认未实现，真实 ER/结构编辑/数据库级对象动作/QueryBuilder 外键推断整旅程尚未接；复用已存在 Native 的 Core + shared Rune，而非做浏览器第二套图。 |
| 查询资产 | 已有 queryAssets domain：favorite CRUD、query history page/delete/clear/purge；server 组织/主体隔离；Web 无桌面收藏根目录 | WebAdapter 没有对应调用/真实持久化接线。需共享现有 QueryPort/历史状态和服务，真实独立主体读写 / stale response / 结果授权。 |
| Settings / AI / MCP / Tunnel | settings GET/PUT、Web kernel 与 host-specific inert settings 区分；Web AI trio 由 `createWebAiBindings` 绑定 server 端工具、凭据 reference；tunnelAssembly 等已有浏览器适配 | WebAdapter PreferencesPort/AiPort/McpPort/TunnelPort 为默认；设置持久化、外部模型安全验证、上下文/工具调用、Web适用 AI profile 与已授权服务端 tunnel 尚未接。禁止显示“保存成功”或发假测试请求。桌面 stdout/文件扫描/OS keyring 等不适用接口不能硬迁移。 |
| Dashboard | dashboard domain：list/get/save/delete、widget SQL/Workflow create、明确 Run、run history、monitor grant，与 Core/Server 能力一致 | shared Rune Dashboard UI 已在 Native，但 WebAdapter DashboardPort/DashboardEditorPort/DashboardQueryPort 为默认；真 Web 读写、组件 source lease、运行显示、monitor 授权、错误/空状态均未接；无假数据/背景 SQL 伪验收。 |
| Workflow | workflow domain：定义/YAML、save/delete、execute、runs/details/clear；server 无用户本地 workflow dir | WebAdapter WorkflowPort 默认，真读写/YAML/执行/取消/历史与 report 导出未接。复用 Core Workflow；不能复制另一个 Web workflow 编辑器或以示例运行标绿。 |
| Schema Diff / DataSync / transfer / Backup / Export | SchemaDiff/DataSync domain 有 compare/plan/jobs/execute/cancel/recovery、历史；Web 旧装配 `createWebBackupTransfer` 基于产物上传/下载；`createBlobTablesExporter` 已绑定页读→Blob 保存 | Rune `ApplicationPort` 已能打开浏览器工具 tab，但 TransferPort/BackupPort/ExportPort 和 job path 未真实绑定。DataTransfer 旧直接桌面 IPC不适用，必须按实际 Server 对应服务区别支持/缺口，不误判已有服务器同步为所有迁移功能。真 preview/apply/resume/ACL、轻量导出下载/大文件分块、无假写入与两库实际回读待验证。 |
| Wapps / 扩展 / 平台浏览器能力 | Web assembly 特有 `WEB_WAPP_ASSET_RESOLVER` 同源 /wapps/...、windowRouter、BroadcastChannel、platformServices、浏览器下载与 clipboard；无系统 updater | WebAdapter ExtensionPort 等默认；wapp 管理/owner/安全资源 origin、适用 clipboard/download/locale 尚不足。当前工具开 tab 不等于 Wapp 或作业可用。桌面独有 OS 菜单、updater、日志目录、文件选择原生环节结构性不适用。 |

源码直接验证位置：`crates/datazen-ui/src/app/web_backend.rs` 只实现 Application/Connection/Table/Query，`DesktopAdapter::begin_job` 仅真实 open/read jobs；`crates/datazen-ui-api/src/ports/mod.rs::default_desktop_ports!` 对上述未实现领域给默认端口，不能把 UI 可见视为真实服务。 `packages/web/src/rune-backend.ts` dispatch 当前真实操作为 list/create/rename/open connections、database catalog、read table、close session、run/stop/retire query；不存在另一组 Dashboard/Workflow/Settings/Export/Transfer/AI dispatch。旧 Web service 已存在时，应连接该真实 Core/Server 域，而不是把旧 React 业务代码搬进 Web adapter 或加第二套类型和状态管理。

## 实施优先次序与减量机会

1. **当前连接任务完结**：已完成物理关闭/预算真实 owner（正常、未知、取消、真实 PG/SQLite）。先共享真实一次性 test connection、认证 Write + egress 严格预算 + 无 profile/vault 持久化 + 真实错误/确定关闭，接口/实际 UI 接通才算功能过。随后处理明确授权的编辑/自动重连/CAS 和存量连接引用；不借 fake id、凭据日志或绕过事务。
2. **查询与 Grid**：保证 Core 语义 DTO 和真正权限/lease/事务；复用已有 typed boundary 计划，旧 wire 兼容。将表编辑、真实查询资产、SQL preview、导出逐片接共享端口。当前目录 `waitForExecution` 200ms 轮询与 `waitForRuneQuery` SSE 等待重复，优先核真 target-execution stream 的 owner/stream/sequence 与恢复再合并；不得为了少轮询弱化权限或让无效 final receipt 成功。目录 metadata JS parse/stringify→Rust parse 的重复可随后移除；DB 名表与 relation 列表应由唯一共享 Catalog 管实际作用域（旧不绑定目标的 Hub/Search/Tab 入口先迁移真实 RelationRef，再删除 name-only fallback，不能丢合法用户流程）。
3. **设置、Dashboard、Workflow**：已有真实 Server domain，最窄只读→写入→实际运行闭环，继续使用 shared Rune UI 与 Core，Server 只映射认证/HTTP/SSE/浏览器能力。明确权限、组织、owner、复核、错误状态和用户真实运行意图。
4. **迁移/Job/备份/导出/AI/扩展**：对应已存在的 Server Service 与 shared UI port，逐片功能、真实数据库及浏览器替代路径；不将 Native 本地数据目录能力假装 Web 支持。不要拖到切默认后再补已明确适用的重要功能。
5. **结项门禁**：对适用现有功能全部 mounted 浏览器实测 + 同版本真实交互、预览无副作用、授权及真实测试库；Rune-only WASM/build 和资产依赖图均无 React，根 build、开发/实际生产静态资产配置与 release 路径一致；无默认 React/fallback。仅在上述成立后清理不再使用的旧 React Web 生产依赖和启动；历史 Tauri 0.3.0 截图仍单独保存。变更 Rune 生产 LOC 和外层 TS/Server/DTO 分开明记，测试搬移及删除历史 React 不冒记 Rune 减半。

每个阶段提交独立小切片，真实失败/阻塞保留，不能靠 mock/placeholder、静态结构或不适用的旧桌面 API 宣称完成。
