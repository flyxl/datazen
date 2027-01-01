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

## 2. 独立 Rune Web 验收构建

`packages/web` 的默认 `build` 仍是现有 React Web 构建；Rune 对照构建不共享输出目录，也不随默认服务部署。准备已初始化的 `vendor/rune`、Rust `wasm32-unknown-unknown` target 和与根 `Cargo.lock` 相同版本的 `wasm-bindgen-cli`，再运行：

```bash
pnpm --filter datazen-web build:rune-only
```

输出 `packages/web/dist-rune/`，启动时不需要 `?ui=rune`，不会回退到 React。构建缺少 WASM 产物或引用 React 前端模块时会失败。Rune 入口不会载入 React 相关构建插件。使用独立服务配置，将 `DATAZEN_SERVER_WEB_ROOT` 指向该目录，以同源 HTTPS 或开发用 localhost 启动实际 `datazen-server`。浏览器须支持 WebGPU。不要把默认 React 部署切到该目录作为测试办法。

Rune Web 普通表浏览复用现有目录命令、连接作用域和 `/api/v1/table-data/reads`；已加载表支持分页、排序和结构化过滤。本阶段不启用表编辑。SQL 仍限单活动会话、单语句、只读。查询产物以原始字节交给 WASM，表请求和响应不经 JavaScript 数值来回转换。旧 JSON 协议无法证明 SQL NULL 与 JSON null、JSON 数组与字节数组的差别；浏览器不会把这些值猜成可写或可作二进制预览的类型。现有服务器鉴权、终态回执和产物授权不变。

正式替换前分别验证：同源 OIDC 登录及过期恢复、可执行的连接创建／更新／测试、查询标签和多语句结果、订阅恢复与取消、表编辑预览后提交及读回、导出、历史和收藏、各工具与 Wapp 旅程。单组织 Server v1 没有组织切换入口。切换后，React 参考实现可按独立清理提交退役，验收时不要以删除现有前端来掩盖功能缺口。
