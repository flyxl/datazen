# Rune 原生桌面端与 Web 系统概要

> [返回架构总览](../README.md)

## 1. 当前运行形态

DataZen 有三种运行形态：

| 形态 | UI | 宿主 | 数据库资源位置 |
| --- | --- | --- | --- |
| 本机桌面 | Rune 原生 UI | `crates/datazen-rune-host/` | 用户设备 |
| 浏览器 | React Web UI | `packages/web/` + `crates/datazen-server/` | 团队服务 |
| 团队服务 | React Web UI | `packages/web/` + `crates/datazen-server/` | 团队服务 |

三种形态共享 `crates/datazen/` 领域、用例与执行 Runtime。桌面与服务端分别实现各自的 repository 和 platform ports；浏览器通过类型化 HTTP/SSE client 访问服务端。

## 2. 模块结构

```text
Rune UI ── datazen-ui-api ── datazen-rune-host ─┐
                                                ├── crates/datazen (application + domain)
React Web ── backend-client ── packages/web ────┤
                                                └── datazen-driver-api ── crates/drivers/*
                              datazen-server ──┘
```

`datazen-ui-api` 是 Rune UI 与 Native Host 之间的本地契约。`backend-client` 是 React Web 使用的 HTTP contract。两套 UI 入口各自只依赖对应契约，不传递具体 Driver 类型。

## 3. 依赖原则

1. 领域和 application 不依赖桌面、浏览器、HTTP 框架或 UI 运行时。
2. 宿主负责装配基础设施、读取本机或服务端配置，并调用用例。
3. `datazen-server` 不依赖 `datazen-rune-host`；Rune Host 不依赖 server。
4. Driver 实现只通过 `datazen-driver-api` 注册，由内核 Runtime 选择。
5. 同一产品用例可由多个 Host 调用，但授权、事务、owner、取消和幂等语义只有一份共享实现。

## 4. 执行边界

持久化连接使用 `connectionId`，运行时会话使用 `dbSessionId`，一次查询或任务有独立 execution/job 标识。执行资源不落盘；恢复过程重新读取连接配置、检查权限并创建资源。

团队服务的跨 worker 协调与生产部署细节见 [多 worker 协调](multi-worker-coordination.md) 和 [团队服务运维](../../development/team-service-operations.md)。
