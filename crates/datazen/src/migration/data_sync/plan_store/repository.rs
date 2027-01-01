//! Sync 计划存储的**端口**与随包提供的进程内实现。
//!
//! ## 为什么不再是进程级全局
//!
//! 过去计划注册表是 `static STORE`：任何形态的宿主共享同一张表，既没法按组织
//! 隔离，也没法在测试里换一份干净实例。本模块把它改成**端口 + 宿主注入**：
//!
//! * [`SyncPlanRepository`] 是端口：签发、查看、绑定端点身份、认领；
//! * [`InMemorySyncPlanRepository`] 是随包提供的进程内实现（规则留在包里）；
//! * 宿主在**组装期**创建实例并注入，调用点按 [`OrganizationScope`] 访问。
//!
//! ## 跨组织访问
//!
//! 越组织访问按「**不存在**」处理（CM-05）：端口方法返回与「计划不存在」完全
//! 一样的错误，**不**返回「无权限」——后者会泄漏「存在但无权」。
//!
//! ## 组织维度进键
//!
//! 注册表的键是 **(组织, 计划 id)**，不是裸的计划 id。这样「按组织分区」是
//! **结构**而不是约定：两个组织用同一个 `plan_id` 各自签发时，谁也覆盖不了谁，
//! 也不需要靠「读出来再比一次 value 上的组织字段」来维持隔离。即便有人绕过
//! 那道比较，键本身也已经把两个组织的计划分到了不同格子里。
//!
//! ## 认领语义
//!
//! `claim` 在写入开始前把计划从注册表里摘走。被认领的计划**即使事务结果未知也
//! 视为已消费**，UI 因此永远拿不到「重试一次也许能成」的假象。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::shared::id::OrganizationId;
use crate::shared::migration::EndpointIdentity;
use crate::shared::scope::OrganizationScope;
use datazen_driver_api::DatabaseDriver;

use super::{StoredSyncPlan, SyncComparisonPreview, SyncOptions, SYNC_PLAN_TTL};
use crate::migration::data_sync::job::artifact::ChangeSetArtifact;

/// 计划注册表的键：**组织 + 计划 id**。
///
/// 组织维度进键，是为了让「按组织分区」成为结构而不是约定。
type PlanKey = (OrganizationId, String);

/// 取某个作用域下某个计划 id 的键。
fn plan_key(scope: &OrganizationScope, id: &str) -> PlanKey {
    (scope.organization_id().clone(), id.to_string())
}

/// ChangeSet 工件的受理回执 id（apply 的 StageOutcome.artifact_ids 同款，
/// 回执与存储两侧必须同源）。
pub fn change_set_artifact_id(plan_id: &str) -> String {
    format!("changeset-{plan_id}")
}

/// 已确认的选区（apply 受理后安装；读取即消费）。
///
/// 桌面宿主的历史名字是 `StoredSelection`（`commands/sync/host/state.rs`）；
/// 服务端把它随 plan 仓储一起组织键隔离（W8 刀3e-4a），词汇上移共享层。
#[derive(Clone)]
pub struct StoredSyncSelection {
    pub selection: super::SyncRunSelection,
    pub options: SyncOptions,
}

/// 一次「签发计划」的请求。
///
/// 计划 id 可由调用方指定（compare 命令在 Job 之前就铸好了 id，好让预览与
/// 冻结的 ChangeSet 指向同一个计划）；不指定时由存储铸造。
pub struct SyncPlanIssue {
    /// 调用方铸定的计划 id；`None` 表示由存储铸造。
    pub plan_id: Option<String>,
    /// 选区版本。签发时恒为 1。
    pub selection_revision: u64,
    pub source_db_session_id: String,
    pub target_db_session_id: String,
    pub source_database: String,
    pub target_database: String,
    pub source_schema: Option<String>,
    pub target_schema: Option<String>,
    pub source_schema_fingerprint: String,
    pub target_schema_fingerprint: String,
    /// 已冻结的比较存储。
    pub comparison: super::ComparisonStorage,
    pub options: SyncOptions,
    pub target_read_only_at_preview: bool,
}

/// Sync 计划存储端口。
///
/// 每个方法都带 [`OrganizationScope`]：作用域只表达**组织维度**，跨组织访问按
/// 「不存在」处理。端口不抛「无权限」错误。
pub trait SyncPlanRepository: Send + Sync {
    /// 签发一份不可变计划并返回摘要预览。
    ///
    /// §2.1：compare 命令在 `dataSyncPrepare` Job 存在**之前**就铸好了计划 id，
    /// 好让预览与冻结的 ChangeSet 指向同一份计划；调用方也可以不带 id，由存储
    /// 铸造一个。
    ///
    /// **同一个 (组织, 计划 id) 只能签发一次**：重复签发被拒绝，而不是覆盖既有
    /// 计划。计划 id 是「一份不可变计划」的身份，覆盖会让已在审阅中的计划凭空
    /// 消失。已过期的同名计划不占这个名额——过期项在签发前先被清掉。
    ///
    /// 另一个组织用**同一个**计划 id 签发是**允许**的：键带组织维度，两个组织
    /// 各占各的格子，谁也覆盖不了谁。
    fn issue(
        &self,
        scope: &OrganizationScope,
        source_driver: &dyn DatabaseDriver,
        target_driver: &dyn DatabaseDriver,
        issue: SyncPlanIssue,
    ) -> Result<SyncComparisonPreview, String>;

    /// 查看一份尚未被认领的计划。
    fn peek(&self, scope: &OrganizationScope, id: &str) -> Result<StoredSyncPlan, String>;

    /// 把稳定的端点身份绑定到已签发的计划上。
    fn attach_endpoint_identities(
        &self,
        scope: &OrganizationScope,
        id: &str,
        source: EndpointIdentity,
        target: EndpointIdentity,
    ) -> Result<(), String>;

    /// 认领计划：把它从注册表里摘走，供一次写入独占使用。
    fn claim(&self, scope: &OrganizationScope, id: &str) -> Result<StoredSyncPlan, String>;

    /// 冻结 prepare 产出的不可变 ChangeSet 工件（组织键隔离；W8 刀3e-4a）。
    ///
    /// 工件是进程内状态：SQL 正文与行值不落盘，重启后按「计划不可用」
    /// 如实回答（桌面静态表同语义，只是键多了组织维度）。
    fn store_artifact(&self, scope: &OrganizationScope, artifact: ChangeSetArtifact);

    /// 共享不可变 ChangeSet（读取不消费）；miss / 越组织 → `None`。
    fn load_artifact(
        &self,
        scope: &OrganizationScope,
        plan_id: &str,
    ) -> Option<Arc<ChangeSetArtifact>>;

    /// 安装已确认的选区（apply 受理后、派发前；重复安装覆盖旧值——
    /// 同一 plan 只有一次成功的 apply 受理，覆盖而不会发生）。
    fn install_selection(
        &self,
        scope: &OrganizationScope,
        plan_id: &str,
        selection: StoredSyncSelection,
    );

    /// 消费已确认的选区（**读取即消费**，§2.1 / CM-41：同一 planId 的
    /// 第二次认领一无所获）。
    fn take_selection(
        &self,
        scope: &OrganizationScope,
        plan_id: &str,
    ) -> Option<StoredSyncSelection>;
}

/// 进程内实现：Mutex + HashMap，带有效期。
///
/// 键是 **(组织, 计划 id)**，见模块头的「组织维度进键」。
pub struct InMemorySyncPlanRepository {
    plans: Mutex<HashMap<PlanKey, StoredSyncPlan>>,
    artifacts: Mutex<HashMap<PlanKey, Arc<ChangeSetArtifact>>>,
    selections: Mutex<HashMap<PlanKey, StoredSyncSelection>>,
}

impl InMemorySyncPlanRepository {
    pub fn new() -> Self {
        Self {
            plans: Mutex::new(HashMap::new()),
            artifacts: Mutex::new(HashMap::new()),
            selections: Mutex::new(HashMap::new()),
        }
    }

    /// 计划注册表（仅供包内测试断言过期回收）。
    #[cfg(test)]
    pub(crate) fn plans(&self) -> &Mutex<HashMap<PlanKey, StoredSyncPlan>> {
        &self.plans
    }
}

impl Default for InMemorySyncPlanRepository {
    fn default() -> Self {
        Self::new()
    }
}

impl SyncPlanRepository for InMemorySyncPlanRepository {
    fn issue(
        &self,
        scope: &OrganizationScope,
        source_driver: &dyn DatabaseDriver,
        target_driver: &dyn DatabaseDriver,
        issue: SyncPlanIssue,
    ) -> Result<SyncComparisonPreview, String> {
        let id = issue
            .plan_id
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let preview_tables = issue
            .comparison
            .summaries()?
            .iter()
            .map(|table| super::summary_for_table(&id, table))
            .collect();
        let conflict_policy_fingerprint =
            super::fingerprint_conflict_policy(issue.options.conflict_policy);
        let plan = StoredSyncPlan {
            organization_id: scope.organization_id().clone(),
            source_db_session_id: issue.source_db_session_id,
            target_db_session_id: issue.target_db_session_id,
            source_endpoint_identity: None,
            target_endpoint_identity: None,
            source_database: issue.source_database,
            target_database: issue.target_database,
            source_schema: issue.source_schema,
            target_schema: issue.target_schema,
            source_driver_type: source_driver.driver_type(),
            target_driver_type: target_driver.driver_type(),
            source_driver_protocol: datazen_driver_api::driver_protocol_version(source_driver),
            target_driver_protocol: datazen_driver_api::driver_protocol_version(target_driver),
            source_schema_fingerprint: issue.source_schema_fingerprint,
            target_schema_fingerprint: issue.target_schema_fingerprint,
            comparison: issue.comparison,
            options: issue.options,
            conflict_policy_fingerprint,
            selection_revision: issue.selection_revision,
            target_read_only_at_preview: issue.target_read_only_at_preview,
            expires_at: Instant::now() + SYNC_PLAN_TTL,
        };
        let mut plans = self
            .plans
            .lock()
            .map_err(|_| "sync plan registry is unavailable".to_string())?;
        let now = Instant::now();
        // 先清掉过期项：过期的同名计划不占「一个 id 一份计划」的名额。
        plans.retain(|_, existing| existing.expires_at > now);
        let key = plan_key(scope, &id);
        if plans.contains_key(&key) {
            // 同一个 (组织, 计划 id) 只能有一份计划。覆盖会让已在审阅中的计划
            // 凭空消失，因此这里明确拒绝。
            return Err("sync plan id is already issued; return to comparison".into());
        }
        plans.insert(key, plan);
        Ok(SyncComparisonPreview {
            contract_version: super::SYNC_COMPARISON_CONTRACT_VERSION,
            plan_id: id,
            selection_revision: issue.selection_revision,
            tables: preview_tables,
            page_size: super::SYNC_COMPARISON_PAGE_SIZE,
        })
    }

    fn peek(&self, scope: &OrganizationScope, id: &str) -> Result<StoredSyncPlan, String> {
        let mut plans = self
            .plans
            .lock()
            .map_err(|_| "sync plan registry is unavailable".to_string())?;
        let key = plan_key(scope, id);
        let Some(plan) = plans.get(&key) else {
            // 越组织访问落到的是另一个键，与「不存在」是同一条路径。
            return Err(unknown_plan_message());
        };
        if plan.organization_id != key.0 {
            // 键里已经带了组织，这里是第二道防线：值与键必须一致，
            // 否则按「不存在」处理，不泄漏「存在但无权」。
            return Err(unknown_plan_message());
        }
        if plan.expires_at <= Instant::now() {
            plans.remove(&key);
            return Err("sync plan has expired; return to comparison".into());
        }
        Ok(plan.clone())
    }

    fn attach_endpoint_identities(
        &self,
        scope: &OrganizationScope,
        id: &str,
        source: EndpointIdentity,
        target: EndpointIdentity,
    ) -> Result<(), String> {
        let mut plans = self
            .plans
            .lock()
            .map_err(|_| "sync plan registry is unavailable".to_string())?;
        let key = plan_key(scope, id);
        let plan = plans.get_mut(&key).ok_or_else(unknown_plan_message)?;
        if plan.organization_id != key.0 {
            return Err(unknown_plan_message());
        }
        plan.source_endpoint_identity = Some(source);
        plan.target_endpoint_identity = Some(target);
        Ok(())
    }

    fn claim(&self, scope: &OrganizationScope, id: &str) -> Result<StoredSyncPlan, String> {
        let mut plans = self
            .plans
            .lock()
            .map_err(|_| "sync plan registry is unavailable".to_string())?;
        let key = plan_key(scope, id);
        let Some(plan) = plans.get(&key) else {
            // 跨组织的计划对当前组织**不存在**，因此不能被摘走。
            return Err(unknown_plan_message());
        };
        if plan.organization_id != key.0 {
            return Err(unknown_plan_message());
        }
        let plan = plans.remove(&key).ok_or_else(unknown_plan_message)?;
        if plan.expires_at <= Instant::now() {
            return Err("sync plan has expired; return to comparison".into());
        }
        Ok(plan)
    }

    fn store_artifact(&self, scope: &OrganizationScope, artifact: ChangeSetArtifact) {
        let key = plan_key(scope, &artifact.plan_id);
        if let Ok(mut artifacts) = self.artifacts.lock() {
            artifacts.insert(key, Arc::new(artifact));
        }
    }

    fn load_artifact(
        &self,
        scope: &OrganizationScope,
        plan_id: &str,
    ) -> Option<Arc<ChangeSetArtifact>> {
        let key = plan_key(scope, plan_id);
        self.artifacts
            .lock()
            .ok()
            .and_then(|artifacts| artifacts.get(&key).cloned())
    }

    fn install_selection(
        &self,
        scope: &OrganizationScope,
        plan_id: &str,
        selection: StoredSyncSelection,
    ) {
        let key = plan_key(scope, plan_id);
        if let Ok(mut selections) = self.selections.lock() {
            selections.insert(key, selection);
        }
    }

    fn take_selection(
        &self,
        scope: &OrganizationScope,
        plan_id: &str,
    ) -> Option<StoredSyncSelection> {
        let key = plan_key(scope, plan_id);
        self.selections
            .lock()
            .ok()
            .and_then(|mut selections| selections.remove(&key))
    }
}

/// 「计划不存在」的唯一措辞。跨组织访问与真正不存在共用它，避免泄漏存在性。
fn unknown_plan_message() -> String {
    "sync plan is unknown or has expired; return to comparison".into()
}

#[cfg(test)]
mod tests;
