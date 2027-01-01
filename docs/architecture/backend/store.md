# 持久化存储

> [返回架构总览](../README.md)

DataZen 有两套存储边界：Rune Native 的用户本机数据，以及团队服务的 server 管理数据。Driver 连接资源、session、transaction、cursor 和 lease 不会持久化。

## Rune Native 本机存储

`crates/datazen-rune-host/src/store/` 实现连接仓储。连接配置保存在用户数据目录的 `connections.json`，写入使用原子替换；无效或损坏的现有文件会报错，不会被当成空配置覆盖。连接密码、隧道密码和 passphrase 按字段加密。

主密钥在 `crates/datazen-rune-host/src/secrets.rs` 管理。默认使用系统钥匙串；显式 `DATAZEN_NATIVE_KEYRING=file` 使用同目录 `.key` 文件。恢复或读取已有密文时不能悄悄生成不同密钥。

其他本机文件由各自的 Host adapter 管理，包括 favorites SQL 文件、查询历史、备份归档、AI profile 和本地应用设置。各功能的格式和迁移逻辑以对应模块为准。

## 团队服务

`crates/datazen-server/src/storage/` 存储组织、成员、授权、作业和 artifact 元数据。首版管理库为 SQLite，schema 由版本迁移管理。身份与组织范围来自认证后的 `RequestContext`，不会从请求体中的用户字段授予权限。

## 持久化约束

- 数据库运行时句柄与可重建资源仅驻留在内存中。
- 持久化执行记录保存来源与结果投影，不保存恢复执行所需的授权资格。
- 保存用户输入前验证格式、长度和路径范围。
- 日志、公开错误和审计摘要不写入密码、完整连接串或 AI API key。
- 迁移失败必须保留旧数据或明确报告失败，不得把损坏存储重置为空。
