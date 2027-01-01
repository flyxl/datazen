# 开发环境侧件栈运行手册（deploy/dev）

> 本手册说明如何启动本机的 server/web 联调环境。Rune 桌面端通过本机 Cargo 构建和运行；此处的 Docker 栈不启动桌面 Host。
> server/web 栈入口命令：`deploy/dev/up.sh`。

## 1. 前置

| 依赖 | 最低版本 | 用途 |
| --- | --- | --- |
| docker（含 compose v2） | 24.x / compose v2 | server、IdP 和开发数据库的容器编排 |
| curl | 任意 | 探针与登录面冒烟 |
| 可用磁盘 | ~6 GB | 镜像构建（Rust + pnpm 工具链） |

其余部署和登录步骤见本文件后续章节。Rune 桌面端开发依赖 Rust stable、pnpm、Node.js，以及 Rune 原生 UI 所需的系统窗口与图形库；本地原生 E2E 说明见 [`e2e-testing.md`](e2e-testing.md)。
