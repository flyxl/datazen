# 宿主边界与调用端口

桌面和 Web 宿主都只做入口接线、平台能力提供与错误映射。数据库业务用例位于 `crates/datazen/`，宿主不直接访问 Driver internals。

## Rune Native

`crates/datazen-ui-api/` 定义 Rune UI 与 Native Host 之间的端口、请求/响应模型和事件。`crates/datazen-rune-host/` 负责实现这些端口并组装 `datazen` 用例、存储、窗口、文件选择和 Driver 注册。

调用方向：

```text
Rune UI → datazen-ui-api port → datazen-rune-host adapter → datazen application use case
```

## Web

`packages/backend-client/` 是 Web UI 的类型化 client 契约。`packages/web/src/platform/web/` 将 client transport 接到 HTTP、SSE 和浏览器能力；`crates/datazen-server/` 验证请求上下文并调用共享用例。

调用方向：

```text
React UI → backend-client → Web transport → datazen-server handler → datazen application use case
```

## 依赖约束

- Domain 与 application 不依赖任何宿主或 UI crate。
- Host 只依赖共享内核、Driver API 和自己的平台适配器。
- `datazen-server` 不依赖 Rune Host、桌面 UI 或桌面平台实现。
- Driver 差异经 `datazen-driver-api` 和 capability contract 表达；宿主不硬编码具体 Driver 类型。
- 命令/HTTP handler 不直接操作连接存储、运行时资源或 Driver 对象。

相关门禁：`pnpm test:platform-arch`、`pnpm test:server-deps`、`pnpm test:ddd-layers`。
