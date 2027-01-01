# Data Sync 架构

> P5 桌面 JobRuntime 接入已完成；迁移三件套独立测试与冒烟测试通过。Source of truth: `crates/datazen/src/migration/data_sync/`、`crates/datazen-desktop/src/commands/sync/` 和 `src/windows/data-sync/`。

共享 recordset DTO、边界值规范化、比较与端点配对算法位于 `crates/datazen/src/migration/common/`；SQL 名称处理工具位于 `crates/datazen-driver-api/src/sql_identifiers.rs`。Data Sync 与 Data Transfer 直接依赖这些公共实现，Data Transfer 不依赖 Data Sync 领域包。两域原有 Recordset 公共类型名均指向 `common::recordset` 同一组类型，保留 camelCase profile/IPC、精确 JSON 数值、可选字段及默认 inclusive 行为；各领域独立验证与 SQL 生成。Job 生命周期继续复用 `crates/datazen/src/jobs/`。

Data Sync 用于**同族数据库的行级差异同步**。它与 Schema Diff、Data Transfer 是三个独立执行模型。

| 能力 | 用途 |
|---|---|
| Schema Diff | 修改目标结构 |
| Data Sync | 同族数据库按行比较并同步 |
| Data Transfer | 异构/映射/结构+数据搬运 |

## 1. 安全门闸

当前 Data Sync 要求：

1. Source/Target 属于相同 normalized family。
2. V1 同步 family 为 MySQL/MariaDB、PostgreSQL 和 SQL Server（`mssql` 归一化为 `sqlserver`）；SQL Server 额外要求 identity 属性一致，且 identity 列必须属于主键。
3. 列名、类型、nullable 等结构满足 `types_eq`。
4. Primary key 集合及顺序一致。
5. 禁止同连接、同 database、同 schema 自同步。
6. Source/Target database 是请求的一部分；不是按 connection 下的所有 database 自动同步。

跨方言不进入 Data Sync，而进入 Data Transfer 的 IR 路径。

## 2. Compare

生产 compare 使用 keyset pagination：

```text
get tables/schema
   ↓
classify mappings
   ↓
keyset page source
   ↓
compare_table_pages()
   ↓
INSERT / UPDATE / DELETE / UNCHANGED
```

比较由 `dataSyncPrepare` Job 执行：Job adapter 以用户当前授权的 source/target session 校验端点，为任务创建专用会话，写入稳定端点引用并 dispatch 比较 handler。兼容的 `compare_data_sync` IPC 返回比较预览；Job 状态、详情和预览可按 `jobId` 查询。

相关代码：

- `crates/datazen/src/migration/data_sync/keyset.rs`
- `crates/datazen-desktop/src/commands/sync/keyset_source.rs`
- `crates/datazen/src/migration/data_sync/compare.rs`

`jobId` 对应 AppDb 中的 Job 记录与取消意图，可取消长时间 compare。窗口关闭不会取消已接受的 Job；完整比较计划保存在**宿主注入的进程内实例**里，行级审阅投影在比较存储中——未超过 8 MiB 的比较留在内存内联存储，超过的落盘到**注入根下的私有目录**。

## 3. Review / ChangeSet / Preview

用户在 Compare 阶段选择需要应用的行和 Insert/Update/Delete 选项。

`changeset.rs` 只保留：

- 用户勾选的变更；
- 当前 SyncOptions 允许的变更。

DELETE 默认不选。

Preview 生成 SQL 展示文本；真正 Execute 使用参数化 SQL，不把 Preview literal SQL 当作执行 SQL。

### 3.1 存储端口边界

Data Sync 的两处存储都是**端口**：规则与实现留在共享包内，宿主在组装期注入实例。

| 端口 | 包内实现 | 宿主注入什么 |
|---|---|---|
| `plan_store::SyncPlanRepository` | `plan_store::InMemorySyncPlanRepository` | 计划注册表实例 |
| `comparison_store::ComparisonStorageRoot` | `comparison_store::LocalComparisonStorageRoot` | 比较存储的根目录 |

比较结果的落盘实现（私有目录、帧式行文件、索引校验、崩溃回收）留在 `crates/datazen/src/migration/data_sync/comparison_store/`：本地文件系统是形态中立的，搬进宿主只会让第二个形态再抄一遍；宿主注入的只有**存储根从哪来**。桌面形态的默认根是 `{temp}/datazen-sync-comparisons/`（`comparison_store::default_comparison_storage_root()`），每个比较独占其下的一个私有目录（0700），目录里有一份 owner 标记与一份 SQLite 独占租约；进程退出后租约由 SQLite 释放，下一个进程据此证明 owner 已死并回收这些陈旧目录。

计划注册表过去是包内的 `static STORE`（进程级全局可变状态），现由 `AppState.sync_stores` 持有的实例承担。端口方法都带 `datazen::shared::scope::OrganizationScope（`crates/datazen/src/shared/scope.rs`）`：越组织访问按「**不存在**」处理（CM-05），端口返回与「计划不存在」完全一样的措辞，不返回「无权限」。注册表的键是 **(组织, 计划 id)**——组织维度进键，「按组织分区」是结构而不是约定。桌面是单租户——组织维度是进程常量 `LOCAL_ORGANIZATION_ID`。

## 4. Execute

```text
reviewed ChangeSet + selectionRevision
  ↓
accept dataSyncApply + idempotent receipt + consume planId
  ↓
JobHost dispatches handler on job-owned sessions
  ↓
batch transaction / checkpoints / commit boundary
```

apply handler 重新核验计划版本、审阅选择、选项与端点身份。失败或取消回滚当前批次；先前已提交批次保留并记录在 Job 的 `effectOutcome`、进度、检查点和恢复证据中。Data Sync 使用专用执行通道，不经过普通 `execute_query` 的 Safe Mode 路径，避免正常的 UPDATE/DELETE 安全检查误伤已验证的 ChangeSet。

Execute 前支持 `revalidate_data_sync`，发现结构/PK 漂移时阻止执行。

## 5. IPC

`crates/datazen-desktop/src/commands/sync/` 当前主要提供：

- `inspect_data_sync`
- `compare_data_sync`
- `generate_data_sync_sql`
- `revalidate_data_sync`
- `apply_data_sync`
- `execute_data_sync`
- `cancel_data_sync`
- `start_data_sync_prepare_job` / `start_data_sync_apply_job`
- `get_data_sync_job` / `get_data_sync_job_details` / `list_data_sync_jobs`
- `verify_data_sync_recovery`

## 6. 连接、会话与取消

P5 Job 请求以调用方当前授权的 source/target `dbSessionId` 校验所选端点；接受后运行时 session ID 不写入 Job。adapter 为每个 Job 建立专用 source/target 会话，并通过物理 endpoint identity 复核其与用户授权端点一致。任务完成、失败或派发失败后释放 Job-owned sessions；应用重启后不会复用旧 session 或重放 handler。

桌面 Job 持久化 connectionId、数据库/Schema 范围及受限的恢复目标标识；不持久化 `dbSessionId`、ChangeSet 行值或完整审阅计划。重启后用户可读取 Job 状态并对应用 Job 做显式只读恢复核验；Data Sync 的副作用需要重新比较，核验不会续跑或重放任务。取消通过 `cancel_data_sync` 写入共享 host 的持久 cancel intent，接受前到达的取消意图也会传递到 Job record。

Data Sync 与另两个成员的边界：**Data Synchronization 只做同族、且结构与主键完全一致的复制**；结构差异与 DDL 生成属于 Schema Diff，异构数据搬迁属于 Data Transfer。写任务时不要把三者混成一种「迁移」。

## 7. Frontend

`DataSyncWindow.tsx` 使用 6 步流程：

```text
Endpoints → Setup → Objects → Compare → Preview → Result
```

窗口继续承载端点选择、Compare / Preview / Execute 与行级审阅交互。Job 状态可通过 `jobId` 查询并在重新打开窗口后重附着；计划正文与审阅选择是**宿主注入的进程内实例**中的状态，行值在比较未超过 8 MiB 时留在内存内联存储、超过时落盘到**注入根下的私有目录**。两者都随进程结束而失效，重启后需要重新比较。

## 8. Tests

- Rust：`crates/datazen/src/migration/data_sync/**`、`crates/datazen-desktop/src/commands/sync/tests.rs`
- Frontend：`src/windows/data-sync/__tests__/`
- E2E：`e2e/specs/data-sync-*.ts`

Driver 方言/类型规则属于对应 Driver，不在 Host 重复实现。

## 服务端形态（W8）

W8 刀3e 把本域全域点亮：`crates/datazen-server/src/sync/` 七件（assets / execution / host / sobs / sessions / runtime_state / jobs）+ `http/domains/` 的域路由，契约 §6.16 **二十二路由 = 资产与读面十三 + 执行面九**（inspect / revalidate / compare / prepare / apply / execute / SQL 预览 / 冲突检查 / 恢复核验；[HTTP API 契约](../platform/web-http-api.md)）。

- **任务/档案资产 + 配对分类 + 迁移历史**：任务与档案是组织级资产（服务端管理库 V15 双表）；迁移历史复用 V12 `migration_run_history`（Data Sync / Schema Diff / Data Transfer 三类运行共用，`operation` 区分）——schemaDiff 留账的 `getMigrationRun` / `listMigrationRuns` 两读面按契约登记**归入本域**收口（顶层资源 `/api/v1/migration-runs`，跨域历史的共享读面）。
- **compare 的 durable 语义**：`compareDataSync` 由 durable prepare Job 冻结 ChangeSet 后**等终态读复核投影**（桌面 `run_comparison` 同链）；长比较占住请求，只要受理回执的调用方应改用 `startDataSyncPrepareJob`（202 + 轮询读回）。
- **受理幂等键**：prepare / apply 的幂等由自己的受理键承担——`data-sync-prepare:{jobId}` / `data-sync-apply:{planId}`，重放同键返回既有 Job，不派发第二个 worker（不叠 `SubmitRequest`）。
- **partially-applied / unknown 是带证据的成功应答**：`executeDataSync` 的响应体携带分类证据而非 4xx（已提交的行无法由调用方回卷 / 提交结果未知是栅栏），桌面 IPC 契约形状逐字对齐。
- **恢复核验只读**：证据记录 RequireManualReview 族，永不续写（schemaDiff 同款裁决）。
- **两个桌面专属命令留表**：`apply_data_sync` / `get_data_sync_comparison_page` 不上 HTTP（不在契约 §6.16 二十二方法内的桌面专属同步面）；apply 的受理幂等语义由 `startDataSyncApplyJob` 承担。
