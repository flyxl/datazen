# 测试策略

> [返回架构总览](README.md)

## 测试分层

| 层级 | 命令 | 范围 |
| --- | --- | --- |
| React 前端 | `pnpm test:unit` | `packages/frontend/` 与共享 Web UI 单测 |
| 驱动 UI | `pnpm test:unit:drivers` | `crates/drivers/<id>/ui/__tests__/` |
| Web 宿主 | `pnpm --filter datazen-web test` | Web transport、路由和能力绑定 |
| Rust Host | `cargo test -p datazen-rune-host --lib` | Rune 宿主适配、存储和启动流程 |
| 共享内核 | `cargo test -p datazen`、`pnpm test:platform-crates` | 领域、用例、执行 Runtime 与迁移 |
| Driver Rust | `cargo test -p datazen-driver-<id>` | 指定 Driver 的实现与契约测试 |
| Rune 原生 E2E | `pnpm e2e` | `e2e/rune/` 用户旅程和持久化断言 |
| 架构门禁 | `pnpm test:platform-arch`, `pnpm test:ddd-layers` | Host、Driver、domain 与 application 的依赖方向 |

Driver 专属 SQL、KV 语义、Driver Command 和 UI 测试必须放在对应 `crates/drivers/<id>/` 中。通用 Host 旅程放在 `e2e/rune/` 或 `e2e/contract/`，不要通过 Host 测试硬编码某个 Driver 的方言行为。

## 常用验证

```bash
pnpm typecheck
pnpm test:unit
pnpm test:unit:drivers
pnpm --filter datazen-web test
cargo fmt --all -- --check
cargo test -p datazen-rune-host --lib
cargo test -p datazen-server --lib
pnpm test:platform-arch
pnpm test:ddd-layers
```

运行真实数据库契约测试前，按相应 Driver 的 README 和测试环境配置准备隔离数据库。测试输出不得包含连接串或凭据。

## 原生 E2E

Rune E2E 驱动生产 `datazen-native` 二进制并回放真实输入事件：

```bash
git submodule update --init vendor/rune
pnpm e2e
```

`pnpm e2e` 构建 `datazen-rune-host`，然后运行 `python3 e2e/rune/run.py`。默认旅程使用临时 SQLite 数据库；Linux 需要 XKB 与 Vulkan/Mesa 依赖。可用 `-k` 过滤 unittest 名称：

```bash
cargo build --locked -p datazen-rune-host --bin datazen-native
python3 e2e/rune/run.py target/debug/datazen-native -k test_query
```

`.github/workflows/rune-native-e2e.yml` 手动运行原生覆盖率检查并上传截图及覆盖率结果。
