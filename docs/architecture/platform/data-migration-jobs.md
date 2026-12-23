# 迁移三件套与 JobRuntime 平台化详细设计

> 状态：P5 桌面 JobRuntime 与数据迁移三件套已完成（2026-10-09）。Schema Diff、Data Sync、Data Transfer 的 prepare/apply 均接入共享持久化 Job host；三件套独立测试与冒烟测试通过。本文区分当前桌面实现与后续目标设计，不代表完整服务端 ArtifactRepository 或跨进程自动续跑已实现。服务端侧：P7 团队服务已随 W8 交付，jobs 仓储落在 `crates/datazen-server/src/storage/jobs.rs`（SQLite，迁移链 V12；首版按 WR-D2 裁决落 SQLite 而非 PostgreSQL），schema_diff 的 migration runs 在 `crates/datazen-server/src/storage/migration_runs.rs`。
> **当前桌面实现**：`crates/datazen/src/jobs/` 提供 `JobHost` 与 JobRuntime 仓储；`crates/datazen-desktop/src/store/app_db.rs` 在既有 `{appData}/datazen.sqlite` 上执行事务化 v2 迁移，保留 workflows 并建立 job、receipt、stage、boundary、checkpoint、result、artifact reference 表。`AppState` 经 bootstrap 注入该 host。三套领域 handler 经 durable accept 与幂等回执后由后台 dispatch 执行。应用重启后，旧 Running 转为待核验，未派发 Queued 标为 `notExecuted`；不会重放旧 worker 或 handler。
> 本文按用户要求补齐平台演进设计。连接、错误与 CM 用例以 [连接管理](connection-management.md) 为权威，阶段门槛以 [开发计划（已归档）](../../archive/development/platform-development-plan.md) 为权威；持久化字段以 [持久化模型](persistence-model.md) 为权威。

## 1. 范围与代码迁移边界

本文定义 Schema Diff、Data Sync、Data Transfer 的准备、审阅、应用和恢复协议。三者共享 JobRuntime、预算、授权与 Artifact，不合并各自领域语义。

| 引擎 | 当前领域包 | 桌面 host adapter | host 保留职责 |
| --- | --- | --- | --- |
| Schema Diff | `crates/datazen/src/migration/schema_diff/` | `crates/datazen-desktop/src/commands/schema_diff/` | IPC、窗口与用户确认 |
| Data Sync | `crates/datazen/src/migration/data_sync/` | `crates/datazen-desktop/src/commands/sync/` | IPC、任务记录与窗口 |
| Data Transfer | `crates/datazen/src/migration/data_transfer/` | `crates/datazen-desktop/src/commands/data_transfer/` | IPC、文件选择、原生工具环境 |

三个领域包和对应桌面 Job adapter 已由 P5 落地。`crates/datazen-desktop/src/lib.rs` 将领域包导出给 Host；Driver 方言、DDL renderer、类型适配和专属测试留在 driver 包。领域引擎不引用 Tauri、HTTP、窗口 Store 或 driver 实现库类型。

公共代码的实际归属：三套引擎共享 `datazen::jobs::engine` 的 JobHandler/JobRuntime 和内核 crate 内契约层（`application::dto` 等）的任务 DTO；SQL 标识符引用与旧 family-based 表名限定工具位于 `driver-api::sql_identifiers`。`crates/datazen/src/migration/common` 只提供记录集边界值规范化/比较和端点 category/family 配对规则，不依赖领域引擎、runtime 或平台传输。Data Sync 与 Data Transfer 直接依赖它，Data Transfer 不再依赖 Data Sync。Data Sync 的 `recordset_bounds`、`sync_pairing` 和 `sql` 工具旧路径保留为转导出，只有一份实现。

领域语义仍分别拥有：Schema Diff 的结构差异与操作依赖图、Data Sync 的同族门闸与 ChangeSet、Data Transfer 的异构 IR 转换与续传策略。共享配对规则只分类端点；各领域继续执行自己的能力限制（例如 Transfer 拒绝缺少适配器的 Redis 配对）。`qualify_relation_sql` 保留既有 family-based 兼容语义；驱动自有 SQL 重写继续使用 `DatabaseDriver::qualified_sql`，本次不改变驱动 trait、协议版本或执行行为。

Runtime 承担接受/认领、预算、资源申请、子 execution、事件、取消和 cleanup；领域 handler 承担计划校验、分阶段算法及恢复核验。Application 服务校验授权、输入与计划消费；前端只提交稳定目标、审阅选择及幂等令牌，不提交执行 SQL、原始检查点或 live handle 作为恢复资格。

## 2. 公共执行模型

### 2.1 准备与应用分开受理

准备操作以 `schemaDiffPrepare` / `dataSyncPrepare` / `dataTransferPrepare` Job 执行。准备完成后 Job 终结、资源释放，输出私有计划 Artifact 与审阅数据。审阅不占用物理连接、快照、worker claim 或预算。

只有 complete 且摘要一致的私有计划 Artifact 可应用；接受时检查其组织、owner/ACL、有效期与选择版本。Job 接受后为其引用建立保留，计划及输入 Artifact 在 Job 终结和恢复保留窗口结束前不受普通 TTL 清理；ArtifactRepository/仓储 adapter 以引用检查和删除 CAS 实现，不能只延长客户端缓存。

上述计划 Artifact 保留协议仍是目标设计。当前桌面三套引擎的完整计划正文与部分审阅态仍由进程内计划存储管理；AppDb 持久化 Job 允许的 plan projection 和 Artifact ID 引用，不保存完整 Artifact 字节，也未实现服务端引用保留锁。因此应用重启后旧计划不能再次 apply，必须重新 prepare/compare；不能把 Job Artifact reference TTL 理解为计划字节的可用期。该边界不影响当前进程内的 durable Job 接受、后台执行、窗口重附着和提交结果持久化。

应用操作以 `schemaDiffApply` / `dataSyncApply` / `dataTransferApply` 创建新 Job。输入只包含 planId、计划摘要、selectionRevision、已审阅选择与必要确认。Application 从 Artifact 读取权威计划，不信任客户端返回的计划正文。适配器可以保持现有 inspect/preview/execute IPC 外观，但不可同时调用旧管理器和新 JobRuntime。

同一 planId 仅能被一个 apply Job 消费。桌面仓储在单个 SQLite 事务中写入 Job、幂等 receipt、已消费 planId 和初始结果行；响应丢失后同一幂等键和请求摘要返回原 jobId，不重新执行。SQLite v2 使用 `(organization_id, consumed_plan_id)` 唯一约束。桌面 durable plan 是受限白名单投影，最大 1 MiB；它不等同于完整领域计划。重新审阅后生成新的 planId，不能靠更换幂等键绕过已消费的计划。服务端 PostgreSQL 目标 schema 见[持久化模型 §3.6](persistence-model.md#36-jobs-与-job_checkpoints)，桌面实现见[持久化模型 §4.1](persistence-model.md#41-桌面本地持久化现状已实现)。

```mermaid
sequenceDiagram
    participant U as UI
    participant A as Application
    participant J as JobRuntime
    participant D as Driver
    participant S as Artifact/Repository
    U->>A: prepare(稳定源/目标)
    A->>S: 原子接受准备 Job + 幂等回执
    J->>D: 短资源/声明范围快照，读取与比较
    J->>S: 发布计划和审阅 Artifact，终结准备 Job
    J->>D: 清理/关闭资源
    U->>S: 读取计划，用户审阅
    U->>A: apply(planId, selectionRevision, 确认)
    A->>S: 原子接受 apply Job 与 planId 消费
    J->>D: 重新授权/复验/执行，记录真实提交
    J->>S: checkpoint/结果/终态
```

### 2.2 冻结计划数据

以下是 P5 目标字段，不是现有 IPC DTO；Counter 使用十进制字符串。所有引用按组织限定，计划 Artifact 默认仅提交者可见，读取和应用各自重新授权。

| 字段 | 含义与约束 |
| --- | --- |
| planId / planVersion / handlerVersion / checkpointVersion | 不透明计划引用与精确格式版本；未知 major 拒绝 |
| kind / createdAt / expiresAt / selectionRevision | 引擎类型、有效期及审阅版本；过期或旧选择返回 PlanStale |
| source / target | 完整 CanonicalTarget；SQL 文件目标以输出规格代替数据库 target |
| endpointEvidence | 物理服务/命名空间/对象身份与观察时间；不能只按 connectionId 判自覆盖 |
| config/credential/capability 快照 | 源与目标各自保存版本，不保存秘密；执行前重新解析并比对 |
| schemaFingerprint / mappingFingerprint | 结构、PK、索引、参与对象、列映射和顺序的稳定摘要 |
| consistency | realTime / tableSnapshot / databaseSnapshot；driver 证明的能力与边界 |
| transactionScope | batch / table / task / nonAtomicDDL；超出 driver 证明范围拒绝 |
| recoveryPolicy | 禁止重放、目标幂等、同事务批次记录或只读核验；不能由用户任意宣称 |
| bodyArtifactIds / bodyDigests | 大型 ChangeSet、DDL/映射的私有不可变产物引用与摘要 |
| confirmedActions | 用户确认的破坏性操作范围；修改选择使确认失效 |

计划中的声明不提升能力；worker 根据已注册且当前可用的 driver 能力再校验。能力被降低、凭据/结构变化或输出摘要不符都停止派发，产生 PlanStale/SourceChanged/CapabilityUnsupported 等既有错误。计划只包含可持久化来源，runtimeBinding 保留内存。

### 2.3 JobHandler 与结果

Handler 以 kind + handlerVersion 注册，接口语义是 `validatePlan`、`runStage`、`verifyRecovery`。runStage 由 runtime 提供当前 claim、冻结输入、取消信号与受控资源访问；返回阶段结果、executionIds、已确认提交边界及 Artifact 引用。handler 不直接修改 Job 状态，不自行续租或在未知效果后自动重试。

取消信号由 runtime 单独送达，handler 只读它、不自建取消通道。`dispatch` 为一次派发创建一个 `CancelToken`：进入每个阶段前重读 `cancel_requested`，并在阶段执行期间由一个并发看守者持续重读同一事实，看守者把结果翻译成这一个令牌的翻转，阶段拿到的是同一个 `CancelToken`（`CancelToken::flag()` 可取出其底层原子位交给批次/分页循环）。看守者每轮只读两个 bool（内存仓储的 `cancel_poll`），不克隆整条 `JobRecord`。阶段返回错误或 panic 时，runtime 收敛为 `Failed/Unknown`，保留此前已确认边界与 checkpoint，并使用固定安全原因码，不从缺少边界推断 rollback。阶段任务由受监控的 task 执行；runtime 等待阶段完成后终止并等待看守者，因此派发返回时不会留下仍持有仓储或请求上下文的游离任务。handler panic 使用 `handlerPanickedUnknown`，不会让 Job 悬在 `Running`。验证 panic/拒绝、无效冻结计划、未注册 handler 和预算拒绝发生于派发前时收敛为 failed + notStarted。取消阻止启动下一阶段；阶段报告的失败或取消效果由 handler 的实际证据决定，无提交边界本身不证明 rolledBack。轮询读失败时的取舍写在 `crates/datazen/src/jobs/engine/runtime.rs`：记录一条告警并停止轮询，阶段不受影响；若这个 Job 还有下一个阶段，取消意图会在那个边界被重新读到，否则本次运行可能在不感知取消的情况下走完。data-transfer 侧真正的单阶段 Job 是 `prepare`、SQL 文件目标的 `apply`，以及 `data` 模式的 `apply`；仅结构模式展开为 structure → foreignKeys，`structureAndData` 模式展开为 structure → data → foreignKeys，因此**有**下一个边界，取消意图会在这些阶段边界被重新读到（阶段展开见 `crates/datazen/src/migration/data_transfer/job/handler.rs` 的 `validate_plan`，由 `crates/datazen/src/migration/data_transfer/job/tests/stage_shape.rs` 钉死）。读失败不得据此伪造失败，也不得静默：告警带 jobId 与错误原文。

取消不制造提交边界。看守者只翻转令牌，不写入任何东西；阶段是否回滚在途批次、是否给出 `Cancelled`，仍完全由 handler 决定（data-transfer 在 execute 之后、commit 之前检查并回滚在途批次，该批次因此不产生提交边界）。

JobState 与 effectOutcome 按 [连接 §10.1.1](connection-management.md#1011-p5-jobhandler-与阶段协议目标设计) 聚合。进度分别报告已读取、已转换、已尝试、已确认提交及未知范围；未确认 commit 的行不能计入 committed。一个对象失败后继续其他独立对象时，总 Job 为 failed，已生效部分保留 partiallyApplied；任何无法核验的副作用令总体 unknown，同时保留确认部分。

### 2.4 当前本机 host 边界

`JobHost` 是 transport-neutral facade，提供 `accept/get/list/details/cancel/recovery_candidates/mark_restart_candidates_for_verification/verify_recovery/dispatch`。`accept` 只返回已 durable 的 Job，不自行派发。调用方必须在 accept 成功后显式调用 `dispatch`；Data Transfer command 把这个 future 放入受控后台任务，因此 IPC 在 admission 后返回，不等待 terminal。handler、endpoint session 与 worker 只在当前进程内提供给 dispatch，不序列化或从仓储恢复。

运行中的 Job 可通过 `JobRuntimeRepository` 持久写入 progress、artifact 引用、domain result、checkpoint、commit boundary 与终态。`JobDetails` 是安全读模型，含 planId/digest/revision、精确 commit boundaries、recovery result、bounded domain results、artifact IDs，以及可选 recovery target/fingerprint/policy。domain result 仅允许稳定 code、计数、受限 item ID 和 reason code；不接收自由文本、SQL、driver error 或凭据。

启动扫描把旧 Running 终结为 Failed/Unknown，并写入 `pendingVerification`；旧 Queued 以 `notExecuted` / `notDispatchedAfterRestart` 终结为 Failed/NotStarted。后者只是 durable admission 未进入 dispatch 的事实，不是 handler 核验结果；显式 `verify_recovery` 仅接受 PendingVerification，NotExecuted 不能通过 verifier 变成可续跑状态。恢复 verifier 是异步、只读职责，由调用方用新授权的资源提供；host 不自动获取旧 session/lease，也不自动 dispatch。

### 2.4.1 三条链的后台 Job 用的是哪套身份

Schema Diff / Data Sync / Data Transfer 的 prepare/apply 是**后台任务**：它们不接受 IPC
请求上下文，而是在**受理时**自造一个 `RequestContext`。这三处自造上下文的取值必须逐项
说清，否则「任务互相看不见」会被当成偶发故障：

| 链 | 受理入口 | 组织 | 主体 | 客户端实例 |
| --- | --- | --- | --- | --- |
| Schema Diff | `commands/schema_diff/job.rs::job_ctx()` | 规范常量 `LOCAL_ORGANIZATION_ID` | 字面量 `"datazen-local-user"` | 字面量 `"datazen-local-client"` |
| Data Transfer | `commands/data_transfer/job_api/runtime.rs::request_context()` | 规范常量 `LOCAL_ORGANIZATION_ID` | 字面量 `"datazen-local-user"` | 字面量 `"datazen-local-client"` |
| Data Sync | `commands/sync/jobs.rs::durable_context()` | 规范常量 `LOCAL_ORGANIZATION_ID` | 字面量 `"datazen-local-user"` | 字面量 `"datazen-local-client"` |
| 启动期恢复扫描（第 2 段，不限 kind） | `bootstrap/app_state.rs::recover_desktop_jobs_at_startup()` | 规范常量 `LOCAL_ORGANIZATION_ID` | 字面量 `"datazen-local-user"` | 字面量 `"datazen-local-client"` |

- **组织轴已统一**（2026-10 的一轮修复）：四处此前把组织写死成另一个字面量
  `"datazen-local"`，与规范值 `"datazen-desktop-local"` 不是同一个字符串 ⇒ 同一列上落着
  两套组织。现在四处同取 `LOCAL_ORGANIZATION_ID`，已落库的旧行由 `AppDb` 的 **v5 迁移**
  并回规范值（见[持久化模型 §4.1](persistence-model.md#41-桌面本地持久化现状已实现)）。
  四处**必须同波一起改**：恢复扫描第 2 段不限 kind，它与三条链的落库组织不一致时，
  那条链的任务崩溃后就不再被标记待核验。
- **主体轴仍分裂**：IPC 上下文的主体是 OS 用户名（`platform/identity.rs::local_principal()`），
  三条链的主体是字面量。落库行按**受理方**的主体存，列举按 `ctx.organization_id` **且**
  `ctx.principal_id` 过滤（`store/app_db/jobs/access.rs`）⇒ 用 IPC ctx 建的通用任务中心
  **看不到**这三条链的任务。统一主体是**行为变更**（这批行会突然出现在通用列表里），
  **单独排期**，不夹带在统一组织这一波。
- **客户端实例轴不动**：它从不参与列举 / 读取过滤（过滤键只有组织 + 主体），只在认领
  栅栏上自比自（`store/app_db/jobs/owner.rs` 的 `j.claim_client_instance_id=?8`）；
  字面量版「跨启动恒定」对后台任务本来就是合理语义。

三根轴的完整口径与防回归闸门见[共享边界 §5.3](shared-boundaries-and-ports.md#53-桌面形态的身份三根轴组织--主体--客户端实例)。

### 2.5 Restore Apply Job（已接线，驱动执行失败关闭）

`databaseRestoreApply` 已加入 `runtime::job::APPLY_KINDS`：必须携带由 host 生成的 `consumedPlanId`，受理时由现有 durable receipt/plan-consumption 事务保证单次消费。冻结 `RestorePlan` 仅含完整逻辑 target、配置 revision、输入 Artifact ID/字节数/SHA-256 和恢复选项；不含本地路径、SQL 正文、凭据或运行时 session/lease。桌面 SQLite admission 对此 kind 使用独立 typed projection，重新编码并核对完整 payload，拒绝额外/未知嵌套字段，校验 ID、摘要和有界命名空间，并将 consumedPlanId/selectionRevision 分别绑定 planId/configRevision；继续受全局 durable plan 大小限制。

桌面 `restore_sql_file` 保留原 IPC 参数与 boolean 成功/取消返回；已受理失败返回结构化 `restoreOutcome` 错误（JobDetails、实际 state/effectOutcome、unsupported 与 `automaticRetryAllowed:false`）。独立 Restore 窗口通过 `pick_restore_sql_file` 调用同一个系统选择器。宿主在显示确认前将选定内容复制到私有 staging，返回文件名和绑定窗口、数据库会话及目标库的一次性令牌。确认后只上传该副本，取消确认或令牌五分钟未使用时释放副本。兼容入口在提交时复制 native picker（或既有 webdriver gated override）选中的文件。两种入口均以 owner/组织绑定写入 ArtifactRepository；上传失败 abort，完整上传才 finalize 与受理 Job。恢复阶段按 RequestContext 再读取 complete Artifact，逐块重查 ACL/TTL，核对 ArtifactMetadata 的不可变目标指纹（连接、命名空间、对象）与冻结 plan.target 一致，再核对长度和 SHA-256，然后要求 `RestoreGateway` 重验 target/revision/能力并提交。Job 通过既有 TargetWriter endpoint 预算派发；输入摘要验证不是数据库写入。

`RestoreApplyJob` 与只读 `FileArtifactJob` 分离。Gateway 必须返回实际执行 ID、提交边界及独立的终态/效果证据；取消不能推断 rolledBack，Unknown 保留 Unknown。恢复 verifier 一律要求人工/驱动核验，不自动重放。安全 domain result 保存稳定 `restoreUnsupported` / `restoreNotAuthorized` / `restoreInvalidInput` 及提交前失败的 `restoreRuntimeUnavailable` / `restoreAdmissionRejected` / `restoreTargetMismatch` / `restoreNotSubmitted` 代码；NotStarted 取消统一为 `restoreCancelledBeforeSubmission`，不伪装输入无效或已经执行；get/cancel file Job 接口可读取/取消恢复 Job，恢复输入不会被当成导出结果。

**生产 SQL 恢复**：PostgreSQL 与 MySQL ResourceProvider 在 capability snapshot 的 `retainedSqlRestoreV1` 键显式声明格式策略（transactionalDdl / implicitCommitDdl）。桌面 Gateway 通过现有 RuntimeConnectionUseCases 打开独立固定 Session，所有 probe、执行、commit/rollback 均进入统一 ExecutionGateway 与既有物理预算，不借用旧 ConnectionHandle。写入前回读数据库/schema、确认无活动事务及 MySQL autocommit，并重查配置版本、授权和 read-only/safe-mode。其他驱动继续 Unsupported，留待 P10。

完整输入先用驱动 scanner 分句，再以 PostgreSQL/MySQL 方言 AST 校验每个限定对象名属于冻结 target（PostgreSQL schema/database、MySQL database，带引号标识保留大小写）；无法解析或核验的 AST 形式整份拒绝。跨目标 CREATE/INSERT/DROP、多对象 DROP 中任一越界，以及跨命名空间 rename 均在任何写入前拒绝。PostgreSQL 连接的 `search_path` 包含所选 schema 与 public，`current_schema` 无法证明名称解析排他；因此恢复要求 CREATE/DROP/INSERT/UPDATE/DELETE 等对象引用显式带冻结 schema，未限定引用整份拒绝（新建 index 名本身由已限定的 table 决定 schema，不是名称查找）。overwrite 生成的 DROP 保留显式 schema。PostgreSQL DROP/TRUNCATE CASCADE 与 ALTER DROP COLUMN/CONSTRAINT 等级联选项同样整份拒绝，避免影响冻结 schema 之外的依赖对象。支持范围：CREATE/ALTER/DROP/INSERT/UPDATE/DELETE/TRUNCATE/COMMENT；拒绝 COPY、客户端命令、SET/USE、嵌入事务控制以及 database/schema/tablespace 操作。unsupported 输入在任何写入前终结 NotStarted。该格式支持 CREATE/INSERT SQL dump（PostgreSQL 对象引用须为显式 schema.object，不接受 database.schema.object 三段名），不支持 pg_dump COPY、mysqldump executable comments 等客户端格式。overwrite 仅对脚本中的 CREATE TABLE/VIEW 生成同名 DROP，不清空脚本以外的对象；overwrite 下的 CREATE MATERIALIZED VIEW 在整份预检阶段拒绝。PostgreSQL 支持 owned single-transaction；MySQL 在完整输入预检阶段拒绝此选项，避免把 DDL 隐式提交说成原子恢复。

每次成功的非事务语句记录真实执行 ID、目标/载荷摘要和提交边界；单事务只在确认 COMMIT 后记录一个边界。失败立即停止；已提交边界保留，传输/提交/回滚不确定为 Unknown。取消独立于效果，回滚使用独立清理令牌，只有成功的自有 ROLLBACK 才报告 RolledBack。旧 path helper 只在 Host 测试编译，不是生产回退。

PostgreSQL 的 `crates/drivers/postgres/tests/restore_apply_job.rs` 通过安全 live launcher 的 `--test restore_apply_job` 运行。该旅程使用真实 disposable migration fixture、私有 ArtifactRepository、JobRuntime 的 TargetWriter 预算与单次 plan 消费，复用桌面委托的 `datazen::restore_gateway::RuntimeRestoreGateway`，由 Runtime Session / ExecutionGateway 调用真正 PostgreSQL ResourceProvider；断言 COMMIT 执行 ID/摘要边界及独立连接读回两行，并验证 COPY、客户端指令、输入摘要/目标替换和配置 revision 失效在写入前失败；事务内建表后写不存在 relation 的 SQL 失败证明自有 ROLLBACK、无残表和 provider close 完成。测试宿主的 Profile/Policy/SessionBackend 是驱动测试接缝；不覆盖桌面 picker、Store、DesktopSessionBackend 的接线，MySQL 的独立旅程见下文。共享 orchestrator 的授权端口在桌面仍重查 Store 的 enabled/revision/readOnly/safeMode 与目标授权。

MySQL 的 `crates/drivers/mysql/tests/restore_apply_job.rs` 使用同一安全 launcher、disposable migration gate、私有 ArtifactRepository、JobRuntime 与生产 `RuntimeRestoreGateway`，通过 Runtime Session / ExecutionGateway 调用 factory 注册的真实 MysqlResourceProvider。`IMPLICIT_COMMIT` 配合 `single_transaction=false`：成功 CREATE/INSERT 逐句记录执行 ID、目标和语句摘要边界，独立连接读回两行；LOAD DATA、SOURCE、输入摘要不符、冻结目标替换及配置 revision 失效均在资源获取/写入前拒绝，NotStarted、attempted=0，且无表、无执行 ID；各拒绝路径均断言 Runtime resource open 计数不变。另一脚本先建表，再向不存在的表 INSERT，失败立即停止；独立连接证明 DDL 表仍存在、后续 CREATE 未运行，再清理残表。驱动 SQL 错误当前不提供本语句的确定效果证据，因此总体效果保守为 Unknown，同时保留已确认的 CREATE 提交边界及 committed=1，不能宣称跨 DDL/DML 原子性、RolledBack 或确定的 PartiallyApplied。测试宿主替代 Profile/Policy/SessionBackend 接线，不覆盖桌面 picker、Store 与 DesktopSessionBackend。

桌面边界另由 `commands::restore_job::tests` 的 Host 组合旅程核验：原生 picker 之后的生产 `upload_native_input` 将文件复制到私有 staging、分块上传并冻结 owner/组织、target fingerprint、字节数和摘要；源文件随后改写不会改变已上传输入，其他 owner/组织不能读取。旅程使用真实 Store、`PlatformAdapter::inject`、FileArtifactRepository、SQLite JobRepository、JobHost 与 DesktopRestoreGateway，通过实际 DesktopSessionBackend 派发 probe 和 SQL，并检查执行 ID/提交边界、完成状态及重开仓储后的单次 plan 消费；数据库 provider 是专用于宿主接线的 synthetic fixture，不替代驱动 live SQL 证据。空输入及 Store revision/read-only/safe-mode 拒绝也有针对性回归。原生 OS picker、Tauri 事件交付与实际数据库效果仍分别属于 UI/驱动验收范围；该组合旅程不宣称覆盖这些边界。

## 3. 多端预算、重叠与授权

1. 在取资源前规范化 source/target，逐端校验 read、execute/write 与产物权限；配置 enabled、readOnly 和 delegation 在派发前重新核验。
2. driver 提供物理服务及对象身份。不同 profile 可指向同一对象；同一 profile 也可指向不同库。写入与读取对象重叠的危险模式返回 EndpointOverlap；身份不可证明时不开放危险自覆盖。
3. 汇总整阶段所需的源、目标、控制 socket 与隧道额度。按服务 key 的稳定顺序提交一个资源申请集合；预算协调器要么预留全组，要么不持有任何部分并排队。不得拿着 A 等 B，失败释放已预留但未使用许可。
4. 同一服务上的两个不同资源仍占两个物理预算；角色分别为 source reader、target writer，禁止因为相同 connectionId 合并固定资源。
5. 资源申请失败发生在执行前时 effectOutcome 为 notStarted；一旦有外部写入，后续预算/权限失败不能覆盖已经确认的结果。

## 4. Schema Diff

### 4.1 准备

短 Lease 读取源和目标结构，记录观察时间与 snapshot 范围；跨服务器结构读取不宣称同一时刻。源结构是 desired state。领域包比较列、有效 PK、索引及支持的对象属性，产生 MigrationOperation DAG；driver renderer 输出语句与能力/事务边界，不由 host 拼方言。

计划包含每个 operation 的稳定 ID、依赖、参与对象、before/after fingerprint、风险、渲染摘要和 transaction group。未被 driver 支持的对象明确拒绝或在审阅中标 unsupported，不能静默省略后说整体同步成功。

审阅选择必须对依赖闭包合法。选中某 operation 却排除其先决项时拒绝；重新渲染后改变摘要则生成新计划并重新确认。破坏性确认绑定 operation IDs 与摘要，不是通用布尔开关。

### 4.2 应用

应用前重新读目标结构并比对 before fingerprint；不一致返回 PlanStale。按 DAG 拓扑次序执行，同一 transaction group 固定目标 Lease。driver 能证明整组事务 DDL 时允许 group 原子提交；隐式提交或 nonAtomicDDL 的 operation 单独记录确认边界。

每个 operation 执行后，driver 确认完成并必要时读取 after fingerprint。不能把 SQL 请求发送成功当作结构已生效；结果丢失进入 unknown，暂停依赖此 operation 的后续节点。

| 结果 | 后续行为 |
| --- | --- |
| 整组事务完整回滚 | 记录 rolledBack，可在重新授权/复验后显式重试 |
| 非事务 DDL 已执行，后续失败 | 保留已确认 operation IDs，partiallyApplied |
| DDL 响应丢失 | 只读比较 before/after 与实际依赖状态；能唯一证明时补边界，否则人工核验 |
| 用户取消 | 停止新 operation；在途语句按实际终态处理，不生成假 rollback |

反向 DDL 是补偿，需要新的计划/授权/审阅，不能视作撤销原 Job。重复出现同名对象不等于原 operation 完成，必须比对结构和上下文。

### 4.3 产物

准备产物为差异、风险、渲染计划及快照摘要；应用产物为每个 operation 的来源、executionId、确认边界和错误。它们使用 Artifact TTL，不在事件里发送无限 SQL 文本。renderer 输出不作为未经校验的客户端输入回传执行。

## 5. Data Sync

### 5.1 门闸与比较

normalized family、结构、列类型/nullability 与完整 PK 顺序必须一致。目标对象不重叠；缺 PK、跨族或结构不符返回拒绝并引导 Schema Diff/Data Transfer，不以部分列比较放宽门闸。

使用完整 PK 的稳定 keyset 读取，排序/比较由 driver 提供的语义保证；复合键按相同顺序且禁止 NULL key。一个源快照与一个目标快照不等于分布式一致快照。计划明确 realTime/tableSnapshot/databaseSnapshot，不能把多次短读取包装成全库快照。

ChangeSet 大数据以不可变块落 Artifact，块记录 relation identity、typed PK、before row/version evidence、after values 与 operation。数值/时间/二进制保留 driver-api 的类型精度，不经 JS Number 或字符串字面值往返。DELETE 默认不选，提交选择是原 ChangeSet 的子集，不允许客户端增加行或改写值。

### 5.2 审阅与冲突

准备结束释放源/目标快照。审阅期间数据库可变化，应用必须重验结构/PK、选中行的 before evidence 与权限。预览 SQL 仅用于展示；真正写入走 driver 参数化命令。

默认冲突政策是拒绝受影响批次：UPDATE/DELETE 使用 PK + 旧版本/旧值条件，影响行数不符返回 TargetConflictRows；INSERT 重新验证键不存在并依赖目标唯一约束。目标已变成期望值不能自动认定为本 Job 已提交，它只能成为显式恢复政策的核验证据。

首版不提供忽略冲突的静默覆盖。需要覆盖时重新读取、生成并审阅新的 ChangeSet，原 Job 的提交事实不改写。

### 5.3 批次事务

冻结 batchId、typed key 范围、operation 顺序、payload digest、行数与受影响对象。边界不得在恢复时依据新的 batchSize 重新切分。每批固定目标 Lease：检查取消/claim → begin → 验证 before → 参数化写入 → commit → 写确认边界/checkpoint。

提交前取消仅回滚当前批；此前确认提交批保留。session mode 的开启、写入、关闭使用同一 Lease，失败复原不得归池。无法证明批次事务支持则拒绝该应用计划；table/task 原子性只在 driver 校验整个范围后开放。

## 6. Data Transfer

### 6.1 领域模型与转换

数据库输出使用 source endpoint、target endpoint、TransferMode、WriteMode、对象/列映射和源 recordset。SQL 文件输出使用 source endpoint + 输出方言/编码/压缩/限定名规格，不建立目标数据库连接。

源类型经 driver source adapter 转换到 driver-api IR，再由 target adapter 渲染类型、DDL 与绑定值。列名映射、默认值、nullable、precision/scale、字符语义、时区、identity/generated 列及 PK/FK/index 分开验证。无法保真映射必须在准备期拒绝或要求具体损失确认，不能泛化为“兼容成功”。

| 内容 | 冻结决策 |
| --- | --- |
| 类型/列映射 | 每列源类型、IR、目标类型、转换策略、可空与溢出处理 |
| 记录集 | structured filter、完整稳定 key、start/end/limit；不是重启 offset |
| 写入模式 | append 或经过审阅的清空/重建范围；重复执行不默认幂等 |
| 结构阶段 | IR DAG、driver DDL 与不可原子操作边界；FK/index 构建时机 |
| 数据阶段 | 一致性范围、读取排序、batchId 切分与目标参数上限 |
| 恢复政策 | 可证明源未变化 + 可证明目标已提交范围；二者缺一禁止自动续写 |

原生任意 DDL override 作为单独受限步骤冻结并审阅；无法证明提交边界时标 nonAtomicDDL，不让它穿透原子任务承诺。结构阶段已生效后数据阶段失败，仍记录部分效果。

### 6.2 有界管道

```text
固定源 reader/snapshot
  → 有界 typed row batch
  → IR/value 转换
  → 有界参数批次
  → 固定目标 writer/transaction
  → commit 确认 → checkpoint
```

首版一个 reader/writer。每 pipeline 缓冲初值按连接设计 8 MiB，计入解码行、转换副本与待发送参数；不能只计 channel 条数。申请下一页前预留字节预算，目标慢则源暂停。单值超过上限时，只有 driver 支持分块值写入才允许；否则明确失败并清理，不扩张缓冲绕过限制。

批大小同时受行上限、字节上限与 driver 参数上限约束；参数过多时拆分，不把多个事务批次误标成一个原子批。错误和取消唤醒两端，停止新读取、终结游标/快照、等待在途写入实际结果后 cleanup。

### 6.3 源一致性与续写

有稳定完整 key 且 driver 能证明快照时，在固定 source Lease 上读取声明范围。跨重启不能恢复旧快照或游标：重新建立快照并验证源证据。仅结构摘要不证明源行未变化；首版恢复要求冻结记录集的完整 typed row 摘要/外部不可变版本或等价 driver 证明，成本在计划中展示。

没有稳定 key 时可运行一次性流式传输，但 recoveryPolicy 为禁止自动续写；恢复只能核验并重新制定计划。并行分片不在首版，未来必须证明分片覆盖、快照协调、约束顺序和预算；不能按 OFFSET 拆片。

### 6.4 SQL 文件

输出 writer 经 ArtifactRepository 接受，方言 renderer 不建目标连接；文件选择返回的本地 token 只留 adapter 内存。准备冻结输出编码、压缩与限定名。产物使用冻结的输出规格，实际字节摘要由 writer 终结时计算；预览 SQL 不充当完整数据文件摘要，成功 finalize 才可按 complete 导出；取消/磁盘不足记 truncated，保留标记并由用户明确选择是否下载，不伪称可完整恢复。

Web 只能上传/下载授权 Artifact，不接收服务器路径；桌面导出走 PlatformServices 受控保存。Artifact 写入不绕过配额，文件句柄和密码不落检查点。

## 7. 提交边界与恢复核验

当前 Core 已把 `CommitBoundary` 与 `Checkpoint` 作为独立 DTO 持久化到 `job_commit_boundaries`、`job_checkpoints`，并将每阶段的安全 domain result、progress、error code、recovery result 和 Artifact 引用保存在同一 AppDb 中。`get_transfer_job_details` 从仓储读取这些字段，因此窗口/进程重开后仍能看到 exact boundaries 与已保存的安全结果。此处只保证宿主保存 handler 提交的受限 DTO；它不替领域 handler 判断外部数据库的提交事实。

目标批次记录仅在用户授权且 driver 支持时使用：记录 jobId、stageId、batchId、payload digest 和行数，与业务写入**同事务**提交，并对 batchId 唯一。目标业务写入与管理库 checkpoint 无分布式事务，commit 后故障通过读取目标标识补 checkpoint。

不能擅自在用户库创建辅助表。无目标记录时，仅允许经过计划证明的幂等写入或只读后置条件核验；普通 append 不能靠“行数大概相同”证明提交。恢复核验不得把 unknown 直接转成 notStarted。

| 故障窗口 | 可自动进行的动作 | 写入限制 |
| --- | --- | --- |
| 接受前失败 | 原键重试/查回执 | 没有受理则不执行 |
| 接受后、派发前进程退出 | 持久状态转为 `Failed` / `NotStarted`，恢复 verdict 为 `notExecuted`，reason 为 `notDispatchedAfterRestart` | 不自动派发；需用户显式重新准备/受理。此 verdict 不代表执行过只读核验 |
| 旧 Running Job | 终结为 `Failed` / `Unknown` 并设置 `pendingVerification` | 不恢复旧 worker、session 或 lease；必须由新授权的只读 verifier 明确核验 |
| commit 应答丢失 | 查目标批次/对象证据 | 核验前暂停该范围 |
| commit 确认但 checkpoint 缺失 | 补确认边界 | 不重发已提交批 |
| checkpoint 已写，Job 终态缺失 | 核验后补终态或运行未执行阶段 | 固定版本与授权不变才继续 |
| 源/映射/能力变化 | 生成核验结果 | SourceChanged/PlanStale，不自动续写 |
| cleanup/旧 worker 隔离不明 | 保留待核验与预算占用 | 不接管副作用范围 |

恢复状态是 Job 的附加投影，不扩展 JobState 枚举。当前公共 host 的 `verify_recovery` 接收异步 `JobRecoveryVerifier`、`JobRecoveryRequest { details, checkpoint }`，只允许对 Failed + PendingVerification 的任务执行；新核验结果、可确认的 boundaries/domain results 以 state-version CAS 原子回写。三件套 adapter 已提供各自的显式恢复核验路径；应用重启后不自动重放旧 handler，核验结果按领域策略要求重新准备、人工复核或恢复到可证明边界。旧 claim 的 worker 被 fencing 后不能再写仓储，P9 的代次校验也不能阻止外部数据库中的旧 SQL。

## 8. 客户端与接口适配

桌面 `AppState.desktop_job_host` 为三套引擎提供共享 `JobHost`。Schema Diff、Data Sync 和 Data Transfer 各自提供 Job 接受、取消、列表/详情及结果映射；Transfer 另有 `get_transfer_job_details` 读路径。`JobDetails` 含 `job`、`stateVersion`、可选 `planId/planDigest/selectionRevision`、`commitBoundaries`、`recovery`、`domainResults`、`recoveryTargets`、`targetBeforeFingerprint` 与 `recoveryPolicy`。其中 recovery target 仅是 bounded stable IDs，不包含 SQL、credential、session 或 lease。TypeScript 镜像位于 `packages/backend-client/src/types/jobs.ts`。

三套引擎的 apply 都先持久化接受记录和幂等 receipt，再由后台 Job 执行；任务窗口关闭不会取消 Job 或释放 Job 正在使用的资源，重新打开后可重新附着并读取持久化状态。Transfer apply 响应丢失可用幂等 receipt 找回原 Job。计划过期、目标漂移或权限变化要求重新准备，不自动重放旧 SQL。应用重启不自动恢复运行中的 handler；运行中任务需只读核验，Queued 且未派发的任务明确标记为未执行。

桌面/浏览器只开放同 backend 两端迁移。后台服务无法访问客户端本地 profile；输入中出现其他 backend 的 ID 明确拒绝。个人/团队账号的真实执行身份分别派生，不能因使用同一业务数据库共享池或产物可见性。

## 9. 包抽取与旧路径删除

P5 已按类型/纯算法、driver 能力访问、Job handler、桌面 IPC adapter 和 UI 的边界抽取三套领域包。生产执行路径经对应 JobRuntime adapter，不并行调用旧 job 管理器；窗口生命周期只影响 UI 订阅和窗口自身持有的引用。保留必要的 IPC 载荷转换。当前进程内 plan/resume token 不升级为持久化保证；应用重启后旧计划失效，需重新准备。

## 10. 验收与阶段门槛

P5 桌面迁移三件套已依据独立测试与冒烟测试通过并关闭。下表记录该设计定义的验证类别；服务端、多 worker 等不属于本阶段的验收范围。

| 用例 | 验证类别 |
| --- | --- |
| CM-31 / CM-65 / CM-67 | AB/BA 原子多端预留、真实 source/target/control 数量、计划 capability/版本复验 |
| CM-40 / CM-54 | 关闭窗口继续、接受回执丢失不重复创建 apply Job |
| CM-41 | planId 一次消费、过期、不同 profile 同对象自覆盖拒绝 |
| CM-42 | 非事务 DDL 部分成功与未知 operation 的只读核验 |
| CM-43 / CM-44 / CM-45 | review 后行冲突、批次取消保留已提交范围、session mode 同 Lease 清理 |
| CM-46 | 慢 writer、超大单值、背压字节账与两端释放 |
| CM-47 / CM-48 | commit/checkpoint 各窗口、源变化、重启后不恢复旧快照 |
| CM-49 | SQL 文件无目标连接、产物完整性/受控导出/输出规格一致 |

H 层验证编排与会计，D 层验证真实数据库副作用和方言，F 层验证连续审阅/取消/重附着；P7 再加 W1。测试专属方言留在对应 driver 包。目标批次记录未授权、driver 不支持自动恢复或无真实环境时，报告适用范围与未验证项，不称恢复功能已验证。

Core 持久化测试覆盖 AppDb v1→v2 时旧 workflow 保留与 DDL 失败回滚、accept/receipt/plan consumption 原子性与幂等、两个 SQLite repository 竞争同一 plan、Queued 重启转 NotExecuted 且不 dispatch、AppState 重建时 Running 转 PendingVerification、SQLite reopen 后 boundary/checkpoint/progress/artifact/domain result/recovery 读取、显式 async verifier 与不重放 handler、cancel/CAS/stale claim，以及落盘 JSON 不含合成 session token / idempotency key。

三件套宿主准入统一使用 `crates/datazen-desktop/src/services/migration_endpoint.rs` 的物理位置摘要：实际会话配置中的方言、database、schema、端口、隧道和路由选项参与身份，host/port/schema 缺省由实际驱动声明补齐。Sync 先按执行路径解析所选 database/schema。持久化 connectionId 仅用于预算归属；同一 profile 跨库合法，不同 profile 指向同一物理对象仍拒绝重叠。缺失会话配置或 owner 明确拒绝；SQL 文件输出只建立源数据库身份。摘要不包含配置明文，DNS 别名与本地文件路径别名仍需真实连接层证明。

恢复失败的效果与任务状态独立传递，Failed/Cancelled 不代表无写入；Unknown/PartiallyApplied 原样保留。仅 domain result 为 `restoreUnsupported` 且效果为 NotStarted 时标识 unsupported。所有失败都禁止自动重试，需先查看持久化 Job、核验当前数据库状态并重新规划；不存在自动重放。前端将结构化错误的 message 显示给用户。历史 `restore_database` / `restore_database_with_dialog` 未注册，现有宿主前端统一使用 `restore_sql_file`，旧外部调用者需迁移到该入口，不新增未经授权的 path IPC 兼容别名。
