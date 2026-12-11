# 开源核验索引

- [G0 技术底座和上游候选](G0-upstream-audit.md)
- [G1b 分块 PDF 阅读](G1b-reader.md)
- [G1b BibTeX、RIS 与引用](G1b-bibliography.md)
- [G1b Zotero 只读迁移](G1b-zotero.md)

## G1a 与 G1b 检索衔接

现有 `libsqlite3-sys` 0.36.0 bundled 构建在 `build.rs` 定义 `SQLITE_ENABLE_FTS5`，其 amalgamation 的 SQLite source revision 是 [281fc0e9afc38674b9b0991943b9e9d1e64c6cbdb133d35f6f5c87ff6af38a88](https://sqlite.org/src/info/281fc0e9afc38674b9b0991943b9e9d1e64c6cbdb133d35f6f5c87ff6af38a88)。[FTS5 官方文档](https://www.sqlite.org/fts5.html)明确 trigram 的三字符条件、external-content 触发器和重建方式。[GitHub 源码路径](https://github.com/sqlite/sqlite/blob/master/ext/fts5/fts5_tokenize.c)用于核对分词器入口。未引入新的检索依赖。ScholarFlow 的本机集成测试覆盖旧库多行回填、中英文查询、特殊字符和条目编辑后的索引更新。
