# ADR 0013 · 自建账号与云同步服务器的接口

2026-12-10 · G2 账号接口预留，依据 [开发总纲 v0.2](../ScholarFlow_开发总纲_v0.2.md)

- 用户计划在自己的服务器上用 MySQL/MariaDB 提供登录和云同步，PDF 存服务器磁盘或对象存储，数据库只记哈希、大小和归属。本轮交付表结构 [`server/mysql/001_init.sql`](../../server/mysql/001_init.sql)、接口约定 [`docs/api/account-sync-v1.md`](../api/account-sync-v1.md) 和客户端接口，不写服务器程序，也不加界面。
- 服务器不理解书目内容，只保存客户端已有的不可覆盖同步包（`metadata-库-设备-起-止.json`）和按 SHA-256 寻址的 PDF。冲突处理、操作日志和本机接收控制（ADR 0007–0011）全部保持在客户端，同步引擎 `exchange_metadata` 不改，换上新的 `AccountTransport` 即可。
- 设备身份：登录时上报本机副本 ID（新增公开的 `Library::replica_id()`），会话绑定该设备。服务器拒绝设备发布不以自己 ID 开头的同步包，撤销设备会结束其全部会话并拒绝写入，补上 ADR 0011 中「跨端撤销需要可验证身份」的缺口。已发布的包撤销后仍保留，其他副本照常接收。
- 令牌：随机令牌只存 SHA-256；访问令牌短期，刷新令牌每次轮换并保留上一枚哈希，重放即撤销整个会话。密码用 Argon2id。客户端遇 `token_expired` 自动刷新一次并重试，`AccountTransport::session()` 返回轮换后的令牌供调用方保存（接入界面时应放入钥匙串）。
- 增量列表按服务器自增序号翻页，不按时间戳，避免同毫秒写入漏读。附件即使服务器已有相同文件也必须完整上传一次才归属该库，不泄露其他账号是否有此文件。
- 客户端在可选 feature `account-sync`（`src-tauri/src/metadata_transport/account.rs`）中实现，复用现有 reqwest/tokio/url，无新依赖。只接受 HTTPS 和本机环回 HTTP，地址不得含凭据、查询或片段，禁用重定向。上传 PDF 目前整块读入内存（≤100 MiB）以便刷新后重试，日后可改为流式加断点。
- 参考 syncstorage-rs（MPL-2.0）和 Atuin（MIT）的设计思路，未复制代码，详见[调研](../research/G2-account-server.md)。
- 未验证：SQL 未在真实 MySQL/MariaDB 上执行（本机没有数据库，按规则不做全局安装）；客户端只对环回模拟服务器测试。服务器实现后按接口文档末尾的检查清单验收。
