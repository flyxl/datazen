# 安全措施

> [返回架构总览](README.md)

## 本机数据

Rune Native Host 使用本机数据目录保存连接配置、查询历史、AI 配置和应用状态。连接密码与隧道凭据按字段使用 AES-256-GCM 加密。主密钥默认放在系统钥匙串；显式设置 `DATAZEN_NATIVE_KEYRING=file` 时使用数据目录下的 `.key` 文件。钥匙串不可用且没有可用旧密钥时会失败关闭，避免用新密钥覆盖后使已有密文无法读取。实现见 [`secrets.rs`](../../crates/datazen-rune-host/src/secrets.rs) 和 [`store`](../../crates/datazen-rune-host/src/store.rs)。

AI profile 凭据使用独立的钥匙串条目。AI 记忆和会话内容按本机功能模型保存，备份本机数据目录时应按敏感数据处理。

## 执行与授权

- 数据库连接和资源由 `crates/datazen/src/execution/` 的 Runtime 管理；应用层通过租约取得资源，并在完成后归还或关闭。
- Host 只负责平台装配。Driver 行为经 `datazen-driver-api` 的契约和 capability 描述提供，Host 不根据具体 Driver 写授权或安全绕行。
- 服务端请求由 OIDC 身份、组织范围和资源策略校验；CSRF 防护和登录会话由 `crates/datazen-server/src/` 实现。
- 用户凭据、API key、原始连接串和敏感 payload 不应写入公开错误、日志、AI/MCP 上下文或审计摘要。

## AI 与查询数据

AI Provider 调用前，Rust 业务内核会在 Provider 边界执行内容清理。数据库行数据、凭据和原始工具 payload 不应作为未经筛选的上下文发送；用户明确选择的 SQL、文本或文件仍按对应 AI 功能的输入规则处理。详情见 [`crates/datazen/src/ai/domain/safety.rs`](../../crates/datazen/src/ai/domain/safety.rs)。

SQL 执行通过 Driver API；参数化查询由调用方和 Driver 契约支持。只读模式、危险写入确认和工具授权由共享用例与执行边界检查，不能只依赖界面隐藏按钮。

## 输入检查

文件导入、导出和备份在调用处验证路径、大小和格式。Wapp 与扩展能力通过各自的 host contract 限定；不要把绝对路径、凭据或 Host 内部句柄暴露给不受信任内容。
