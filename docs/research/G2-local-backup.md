# G2 本地备份核验

2026-12-10。读取现有 rusqlite 0.38.0 安装包的版本标识、`src/backup.rs` 和其 `test_backup`、`test_backup_temp`、`test_backup_attached` 测试，并核对 SQLite 关于 WAL、快照和校验的公开文档。上游构建未单独运行。

| 来源 | 证据与结论 |
| --- | --- |
| [rusqlite 固定发布源码](https://github.com/rusqlite/rusqlite/tree/35b3be2436a63d21701d1d110661e6392831fea0) | 已锁定版本 0.38.0 的 crate VCS 元数据为 `35b3be2436a63d21701d1d110661e6392831fea0`。MIT，现有 bundled SQLite。启用 `backup` feature，采用 `Backup::new` 和 `step`，无额外原生服务。 |
| [SQLite Online Backup](https://www.sqlite.org/backup.html) · [PRAGMA 校验](https://www.sqlite.org/pragma.html) | Public Domain，已有直接依赖。在线备份完成后目标为一致快照；读每批可短暂让出锁，频繁外部写入需要重试边界。恢复同时使用 `integrity_check` 和 `foreign_key_check`。 |
| [Zotero 数据目录与备份流程](https://github.com/zotero/zotero-docs/blob/main/content/preferences/advanced.md) · [Zotero G0 固定源码核验](G0-upstream-audit.md) | 参考将数据库与附件一起备份、活跃数据库远离云盘的行为。未复用上游代码或其以关闭应用为前提的整目录复制。 |
