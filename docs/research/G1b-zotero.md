# G1b Zotero 数据兼容性核验

2026-12-10 核对 [Zotero 的 GitHub 固定提交](https://github.com/zotero/zotero/tree/8d0b6eaea9346da6b3cd0b55e81f18b9ce62f1bc)（`8d0b6eaea9346da6b3cd0b55e81f18b9ce62f1bc`，提交日期 2026-12-09）。本轮使用 GitHub 原始文件及 G0 留存的固定提交文件做源码检查。上游使用 Gecko 和 npm 工具链。G0 查看了桌面 macOS、Windows、Linux 的构建和测试入口。此次未构建 Zotero，也未访问真实资料库。

| 固定提交中的文件 | 核对内容 |
| --- | --- |
| [`COPYING`](https://github.com/zotero/zotero/blob/8d0b6eaea9346da6b3cd0b55e81f18b9ce62f1bc/COPYING) | 主程序 AGPL 第 3 版，源码文件注明可选更新版 |
| [`resource/schema/userdata.sql`](https://github.com/zotero/zotero/blob/8d0b6eaea9346da6b3cd0b55e81f18b9ce62f1bc/resource/schema/userdata.sql) | 数据模式版本 131。核对 `items`、`libraries`、`settings`、`itemTypesCombined`、`fieldsCombined`、`itemData`、`itemDataValues`、作者顺序、标签、收藏、附件与回收站表 |
| [`resource/schema/system.sql`](https://github.com/zotero/zotero/blob/8d0b6eaea9346da6b3cd0b55e81f18b9ce62f1bc/resource/schema/system.sql) | 系统模式版本 32，包含字符集、文件类型和同步对象类型。迁移不依赖这些数字字典 |
| [`chrome/content/zotero/xpcom/attachments.js`](https://github.com/zotero/zotero/blob/8d0b6eaea9346da6b3cd0b55e81f18b9ce62f1bc/chrome/content/zotero/xpcom/attachments.js) | 导入文件和导入网页的模式值为 0、1。内部存储目录由附件实体的 8 字符键定位 |
| [`chrome/content/zotero/xpcom/data/item.js`](https://github.com/zotero/zotero/blob/8d0b6eaea9346da6b3cd0b55e81f18b9ce62f1bc/chrome/content/zotero/xpcom/data/item.js) | 存储型附件使用 `storage:文件名`。外部链接路径具有独立语义 |
| [`chrome/content/zotero/xpcom/users.js`](https://github.com/zotero/zotero/blob/8d0b6eaea9346da6b3cd0b55e81f18b9ce62f1bc/chrome/content/zotero/xpcom/users.js) | 本机库标识保存于 `settings` 的 `account.localUserKey`。迁移仅将这一标识与规范化目录路径一起哈希 |

实现仅使用兼容性事实。迁移查询、映射、路径校验、事务和界面由 ScholarFlow 独立实现。运行时沿用已有 rusqlite、SHA-256、tempfile 和 Tauri 原生文件选择器。Unix 将已在锁文件中的 [rustix 1.1.6](https://github.com/bytecodealliance/rustix/tree/v1.1.6) 提为直接依赖，复用安全的 `openat` 和 `statat` 包装。rustix 使用 Apache-2.0 WITH LLVM-exception、Apache-2.0 或 MIT 许可，Cargo 锁文件记录发布包校验和。

## 本轮范围与验证

个人库的常见书目字段、创建者顺序、标签、收藏成员关系与内部存储 PDF 进入迁移。多级收藏以 `上级 › 下级` 展平。作者保存为当前文献数据模型的显示文本。共享库、回收站、笔记、批注、外部链接、非 PDF 附件和空收藏跳过。单库最多 20,000 条 Zotero 记录，SQLite 文件最多 256 MiB，单个 PDF 最多 100 MiB。每条文献的作者、标签和收藏成员读取各至多 256 条，收藏路径最多向上解析 16 层。相同 PDF 已关联其他文献时，按当前附件全库唯一约束记录为跳过。

`fixtures/zotero-source.sql` 是独立编写的合成数据描述。`python3 scripts/make-zotero-fixture.py .build-tools/<新目录>` 生成 Zotero 格式数据库与原创两页 PDF。夹具包含一个可迁移文献、一个 PDF、一个缺失附件和三条跳过记录。macOS 本机定向 Rust 测试通过，覆盖预览、只读源库、重试、编辑保护、撤销、WAL 及符号链接和路径穿越。Windows 下附件读取暂未实现，Win/iOS/iPad 实机行为未验证。历史上游版本与真实用户资料库兼容性尚未验证。
