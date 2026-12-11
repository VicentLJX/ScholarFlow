# G2 账号与云同步服务器调研

2026-12-10 · 用户计划自建 MySQL/MariaDB 服务器提供登录与云同步，PDF 存服务器磁盘或对象存储。本轮只交付表结构、接口约定和客户端接口，不写服务器。

## 读过的上游

| 项目 | 许可 | 固定版本 | 读过的文件 | 结论 |
| --- | --- | --- | --- | --- |
| [mozilla-services/syncstorage-rs](https://github.com/mozilla-services/syncstorage-rs) | MPL-2.0 | `fae99bda92c9cff3bc6cf3b00ac32054078dc37c`（2026-12-09） | `syncstorage-mysql/migrations/` 下全部 6 个 `up.sql`（2018-08-28 init 至 2020-08-24 add_quota） | 参考思路，不复制代码 |
| [atuinsh/atuin](https://github.com/atuinsh/atuin) | MIT | `b70da94afc964258bd20ae7d7d8ba9de7a9ab489`（2026-12-10） | `crates/atuin-server/src/handlers/user.rs`、`crates/atuin-server/src/db/models.rs` | 参考思路，不复制代码 |

- syncstorage-rs（Firefox 同步服务器的 MySQL 后端）：全部 InnoDB；时间戳用 BIGINT 毫秒；记录表以 `(userid, collection, id)` 为自然主键，`(userid, collection, modified)` 复合索引支持「某时间之后修改」的增量读取；多请求批量上传先进 `batch_uploads`/`batch_upload_items` 暂存表；`user_collections` 记录每集合用量和条数（配额）。字符集为 latin1，不适合本项目的中文书目，本项目改用 utf8mb4。批量提交的事务逻辑在 Rust 代码中，未读。
- Atuin（shell 历史同步服务器）：注册时生成 24 字节随机会话令牌，用户与会话在同一事务创建；密码用 Argon2id（`argon2` crate、PHC 字符串、随机盐），哈希放到阻塞线程池。登录直接返回库中保存的令牌，推断令牌明文存库（列定义未读到，未确认）。记录按 `(host, tag)` 分序列、序列内 `idx` 递增，客户端据此增量同步。迁移目录经 API（403）和网页（404）均未取到，表结构未核实。

## 采用与不采用

- 采用：InnoDB + 毫秒 BIGINT 时间戳；增量读取用单调递增的服务器序号（自增主键）而不是时间戳，避免同毫秒并发写漏读；用户级存储配额；Argon2id 密码哈希。
- 不同于 Atuin：令牌只存 SHA-256 哈希，数据库泄露不等于会话泄露；访问令牌短期、刷新令牌轮换，并保留上一枚刷新令牌的哈希以发现重放。
- 不采用暂存批量表：现有客户端协议每个同步包是一个不可覆盖的对象（≤32 MiB），单请求写入即原子，无需批次。
- 附件按 SHA-256 内容寻址，与现有 `attachment-{库}-{哈希}.pdf` 一致。物理文件可在全服务器去重，但「某库拥有某哈希」单独记录，且每个库都必须实际上传一次字节，服务器不向客户端透露其他用户是否有相同文件。

## 验证情况

- 本机没有 MySQL、MariaDB 或 Docker，`server/mysql/001_init.sql` 未在真实数据库执行，只经人工审阅。用户装好服务器后应先在空库执行并跑 `docs/api/account-sync-v1.md` 中的检查清单。
- 客户端接口用环回模拟服务器测试，见 [ADR 0013](../adr/0013-account-sync-interface.md)。

## 2026-12-11 · 状态检查与 macOS 试用打包

- Atuin 固定提交 `b70da94afc964258bd20ae7d7d8ba9de7a9ab489`（MIT）的 [`crates/atuin-server/src/router.rs`](https://github.com/atuinsh/atuin/blob/b70da94afc964258bd20ae7d7d8ba9de7a9ab489/crates/atuin-server/src/router.rs) 将能力查询作为独立 `GET /api/v0/capabilities`。ScholarFlow 参考其查询与认证分离的做法，独立实现一个只返回服务标识与协议主版本的状态接口。本机未构建 Atuin，未复制代码。
- Tauri CLI `2.13.0` 对应提交 `9379ff12ec0d87b969bb3e845acc5e34f19f5b31`（2026-11-28，MIT 或 Apache-2.0）。核对 [`crates/tauri-bundler/src/bundle/macos/dmg/mod.rs`](https://github.com/tauri-apps/tauri/blob/9379ff12ec0d87b969bb3e845acc5e34f19f5b31/crates/tauri-bundler/src/bundle/macos/dmg/mod.rs) 与相邻的 `bundle_dmg`，确认 `CI=true` 可跳过 Finder 布局脚本。复用锁定的 Tauri CLI 构建 macOS arm64 试用镜像，无新增工具依赖。[官方打包文档](https://v2.tauri.app/distribute/dmg/)
