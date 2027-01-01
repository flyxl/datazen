# CI 与测试矩阵

> 与 [CI 工作流](../../.github/workflows/ci.yml)、[原生发布工作流](../../.github/workflows/release-native.yml) 和 [测试策略](../architecture/testing.md) 保持一致。

## PR CI

| Job | 检查内容 |
| --- | --- |
| Frontend | pnpm install、TypeScript、Web 构建与契约测试、架构/格式/ID/i18n 门禁、React 单测、驱动 UI 单测 |
| Rust | driver-api、basic path 驱动集成测试、Rune Host 单测、平台 crate 单测、依赖边界、DDD 分层与 panic 策略 |
| Aggregate | 汇总被选中的 frontend 和 Rust job 结果 |

Rust CI 安装 XKB、Vulkan 与 Mesa 依赖，用于编译 Rune 原生 Host；不需要 WebKitGTK 或 Tauri SDK。数据库 live contract 在 CI 没有数据库服务时使用显式的 `DATAZEN_CONTRACT_ALLOW_UNVERIFIED=1` 豁免，不能把该结果记录为真实数据库验证。

本地常用命令：

```bash
pnpm ci:local
pnpm typecheck
pnpm test:unit
pnpm test:unit:drivers
pnpm test:platform-arch
pnpm test:server-deps
cargo test -p datazen-rune-host --lib
cargo test -p datazen-server --lib
```

## 原生 E2E

原生 E2E 不在每个 PR 的标准矩阵里。手动运行：

```bash
pnpm e2e
```

`.github/workflows/rune-native-e2e.yml` 运行原生覆盖率检查并上传 UI 截图。Driver 专属真数据库旅程由 Driver 自身的测试配置运行，结果需注明数据库和隔离方式。
