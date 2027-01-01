# DataZen 系统架构

本文描述当前工作树中的实现。DataZen 由 Rune 原生桌面端、React 浏览器端和团队 Web 服务组成，共享 Rust 业务内核与 Driver API。

## 架构文档索引

### 后端

- [Drivers](backend/drivers.md)
- [Services](backend/services.md)
- [Tunnel](backend/tunnel.md)
- [Commands](backend/commands.md)
- [Cache](backend/cache.md)
- [Store](backend/store.md)
- [AI](backend/ai.md)
- [MCP](backend/mcp.md)
- [Workflow](backend/workflow.md)
- [Dashboard](backend/dashboard.md)
- [Data Transfer](backend/data-transfer.md)
- [Data Sync](backend/data-sync.md)
- [Schema Diff](backend/schema-diff.md)
- [Result Write](backend/result-write.md)
- [Wapps](backend/wapps.md)

### 前端与横切

- [State](frontend/state.md)
- [Components](frontend/components.md)
- [Data Table](frontend/data-table.md)
- [AI](frontend/ai.md)
- [Extensibility](frontend/extensibility.md)
- [Naming](naming.md)
- [Security](security.md)
- [Windows](windows.md)
- [Testing](testing.md)

### 平台与服务

- [连接管理](platform/connection-management.md)
- [共享边界与端口](platform/shared-boundaries-and-ports.md)
- [共享 feature 服务](platform/modules.md)
- [持久化模型](platform/persistence-model.md)
- [迁移任务](platform/data-migration-jobs.md)
- [团队服务与认证](platform/web-server-host.md)
- [HTTP API 契约](platform/web-http-api.md)
- [多 worker 协调设计](platform/multi-worker-coordination.md)
- [团队服务运维](../development/team-service-operations.md)

## 1. 总体结构

```text
Rune 原生桌面端
  crates/datazen-ui/             Rune UI 与 rune-kit 组件
  crates/datazen-ui-api/         UI 与宿主之间的传输无关契约
  crates/datazen-rune-host/      Native 组装根、持久化、平台服务和 Driver 注册
           │
           ├─────────────────────────────────────────────┐
           ▼                                             ▼
packages/web/ + packages/frontend/              crates/datazen-server/
React 浏览器壳和共享 UI                          团队 HTTP/SSE 宿主
           │                                             │
           └────────────── packages/backend-client ─────┘
                              │
                              ▼
                    crates/datazen/ (`datazen`)
                  领域、用例、执行 Runtime 和 Jobs
                              │
            crates/datazen-driver-api / crates/drivers/*
```

Rune 桌面 UI 直接通过 `datazen-ui-api` 的端口与 Rune Host 通信。React 前端只由 Web 壳启动，通过 `@datazen/backend-client` 访问 Web HTTP API。桌面与 Web 宿主互不依赖；两者都依赖 `crates/datazen/`，不直接访问 Driver 实现。

依赖由内向外保持单向：共享契约与领域逻辑不依赖宿主，application 用例依赖 domain，宿主负责组装基础设施和调用用例。Driver 通过 `datazen-driver-api` 契约编译期注册；Host 不按具体数据库实现写分支。

## 2. 目录职责

| 路径 | 职责 |
| --- | --- |
| `crates/datazen/src/shared/` | ID、请求上下文、错误和时钟等跨平台契约 |
| `crates/datazen/src/application/` | 用例编排、DTO 与授权顺序 |
| `crates/datazen/src/execution/`、`jobs/` | 会话、资源租约、执行网关、队列和 Job Runtime |
| `crates/datazen/src/<domain>/` | AI、MCP、Workflow、连接、表数据、迁移等领域功能 |
| `crates/datazen-rune-host/` | 桌面端平台适配、存储、窗口/文件能力和 Native 启动入口 |
| `crates/datazen-ui/` | Rune 原生界面 |
| `crates/datazen-ui-api/` | UI 与宿主的稳定端口、数据模型和事件契约 |
| `crates/datazen-server/` | 团队 Web 服务、认证、授权、存储和 API 组装 |
| `packages/web/` | 浏览器壳、HTTP/SSE 传输和路由分发 |
| `packages/frontend/` | React Web 共享 UI、状态、hooks、i18n |
| `packages/backend-client/` | Web UI 使用的类型化 HTTP 客户端契约 |
| `crates/datazen-driver-api/`、`crates/drivers/*/` | Driver API 与各数据库驱动实现 |

## 3. Driver 边界

`crates/datazen-driver-api` 定义数据库连接、查询、事务、Schema、Command、迁移和资源契约。Driver 以 Rust crate 形式编译并通过 `inventory` 注册；不是运行时加载动态库。Driver 专属行为、类型规则和测试归 Driver 自身维护。Host 只依赖公共契约与能力描述。

Driver API 当前 `PROTOCOL_VERSION = 6`，最低兼容版本为 1。具体依赖边界见 [Drivers](backend/drivers.md)。
