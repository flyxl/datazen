//! W8 刀2：活连接**出向端口**的 server 适配器——把一个仍登记在 runtime
//! 台账里的会话，映射到它**已经开着**的那份物理资源。
//!
//! 镜像桌面 `platform/live_source.rs` 的四步与失败方向；server 侧的事实源
//! 替换如下（对应关系逐条登记，桌面参照面见设计档 `w8-knife2-live-handle-design.md`
//! §1.3）：
//!
//! | 步骤 | 桌面事实源 | server 事实源 |
//! | --- | --- | --- |
//! | ① 反查物理资源 | `DesktopSessionBackend::live_resource_for_session` | [`ServerDriverExecBackend::live_resource_for_session`]（`by_session` 反向索引在 `open_resource` 与资源登记**同帧**写入——server 无桌面的「绑定晚于 open」窗口，`backend.rs` 的 `db_session_id` 是唯一来源） |
//! | ② 权威 driver type | `store.platform_profile`（本地库） | `ConnectionRepository::get(&scope, id)`——profile 是唯一权威，取不到必须拒绝，不许「随便挑一个驱动」。server 与桌面的差异：适配器无请求主体可用（`LiveConnectionRequest` 不携带主体事实），组织/主体闸已由借出路径完成（`borrow_live_connection_by_id` 的 authorize + session_entry 过滤），故 scope 走构造注入的 v1 单组织裁决（与 [`ServerDriverExecBackend`] 同款） |
//! | ③ 取同一驱动 Arc | `DriverRegistry::get` | `DriverRegistry::get_sql_driver_by_name`（按名薄壳）——**同实例性质**是驱动工厂的义务（`factory.create()` 与 `factory.resource_provider()` 必须共享进程内单例），进测试钉住（t11） |
//! | ④ 借出句柄 | `Resource::driver_handle` | [`super::driver_exec::Resource::driver_handle`]（`ResourceProvider::connection_handle` 契约） |
//!
//! 端口契约（`orchestration/live.rs`）在本适配器的落地：**绝不新建物理
//! 连接**——第①步只读 `by_session` 反查 + `resources` 表，不存在 acquire
//! 调用路径；epoch 比对（INV-07）在第①步内完成；驱动加载（第③步）取的是
//! **驱动注册表项**的共享引用，不是物理连接（驱动内部的池子才是 socket 的
//! 家，而那个池子此刻已经开着上面那份资源）。

use std::sync::Arc;

use async_trait::async_trait;

use datazen::connection::domain::catalog::{ConnectionRepository, ConnectionScope};
use datazen::execution::application::{
    LiveConnection, LiveConnectionError, LiveConnectionRequest, LiveConnectionSource,
};
use datazen::execution::runtime::driver_registry::DriverRegistry;

use super::driver_exec::ServerDriverExecBackend;

/// server 侧出向端口实现。三件协作者由 bootstrap 显式递交，`scope` 沿
/// [`ServerDriverExecBackend`] 的 v1 单组织裁决构造注入。
pub struct ServerLiveConnectionSource {
    /// 反查物理资源（`by_session` 反向索引 + epoch 比对）。必须与租约源
    /// 持有的 backend 是**同一** `Arc`——索引随资源登记写入，跨实例不可见。
    backend: Arc<ServerDriverExecBackend>,
    /// 权威 database_type 事实源（`ConnectionConfig`；与执行后端同一连接
    /// 目录实例）。
    connections: Arc<dyn ConnectionRepository>,
    /// 同实例驱动 `Arc`（registry 项的共享引用，非物理连接）。
    registry: Arc<DriverRegistry>,
    /// 连接目录 scope（v1 单组织；owner 不携带组织事实的端口缺口同款）。
    scope: ConnectionScope,
}

impl ServerLiveConnectionSource {
    /// 构造（bootstrap 装配入口）。
    pub fn new(
        backend: Arc<ServerDriverExecBackend>,
        connections: Arc<dyn ConnectionRepository>,
        registry: Arc<DriverRegistry>,
        scope: ConnectionScope,
    ) -> Self {
        Self {
            backend,
            connections,
            registry,
            scope,
        }
    }

    /// 解析这个会话**此刻**对应的权威 driver type。
    ///
    /// 走 `ConnectionRepository::get` 而不是 registry 的反查：会话的
    /// `connectionId` 是持久化配置的 id，driver type 只有配置里那一份是权威
    /// 的。取不到（miss 或目录故障）⇒ 会话已被删除/禁用，这时**必须**拒绝，
    /// 不允许回落到「随便挑一个驱动」。
    async fn driver_type_of(&self, connection_id: &str) -> Option<String> {
        self.connections
            .get(&self.scope, connection_id)
            .await
            .ok()
            .flatten()
            .map(|config| config.database_type.as_str().to_owned())
    }
}

#[async_trait]
impl LiveConnectionSource for ServerLiveConnectionSource {
    async fn open_live(
        &self,
        request: LiveConnectionRequest,
    ) -> Result<LiveConnection, LiveConnectionError> {
        let epoch = request.handle.runtime_epoch.get();
        let db_session_id = request.handle.db_session_id.as_str();

        // 1. 反查物理资源。句柄不认识 ⇒ 会话已关/已驱逐（或资源已真关）；
        //    epoch 不匹配 ⇒ 上一个纪元的残留行（INV-07）。两种都不新建、
        //    不透明替换。
        let resource = self
            .backend
            .live_resource_for_session(db_session_id, epoch)
            .await
            .ok_or_else(|| {
                LiveConnectionError::SessionLost(format!(
                    "no live physical resource is bound to session {db_session_id} at epoch {epoch}"
                ))
            })?;

        // 2. 解析权威 driver type。
        let driver_type = self
            .driver_type_of(request.connection_id.as_str())
            .await
            .ok_or_else(|| {
                LiveConnectionError::Refused(format!(
                    "connection profile {} is unavailable; refusing to guess a driver",
                    request.connection_id.as_str()
                ))
            })?;

        // 3. 取驱动引用。这一步可能真的加载驱动（首次），但加载的是**驱动
        //    注册表项**，不是物理连接：驱动内部的池子才是 socket 的家，而
        //    那个池子此刻已经开着上面那份资源。因此这一步不违反「不得新建
        //    物理连接」。
        let driver = self
            .registry
            .get_sql_driver_by_name(&driver_type)
            .await
            .ok_or_else(|| {
                LiveConnectionError::Refused(format!(
                    "driver {driver_type} is not loaded; refusing to substitute another driver"
                ))
            })?;

        // 4. Provider validates the live resource and lends its actual driver handle.
        let handle = resource.driver_handle().map_err(|_| {
            LiveConnectionError::Refused(
                "the runtime resource provider cannot lend its live driver handle".into(),
            )
        })?;
        Ok(LiveConnection::new(driver, handle))
    }
}

// ── t11 单元腿（桌面 `live_source_tests.rs` 同构）──────────────────────────
//
// 五条判据：反查 miss / epoch 漂移 → `SessionLost`；profile 缺席 / 驱动缺席
// → `Refused`；同实例钉（registry 两次取出的 `Arc` 指针相等）。装配沿
// `table_data_routes.rs` 的 `WireMockFactory` 词汇：真 SQLite 管理库 +
// MockDriver + `LegacyResourceAdapter` 资源提供者 + `ServerDriverExecBackend`。
// 会话→资源绑定由 backend.open 直接写入（`db_session_id` 同帧登记），无需
// 走 runtime 的授权链——被测面是适配器四步，不是借出路径。

#[cfg(test)]
mod tests;
