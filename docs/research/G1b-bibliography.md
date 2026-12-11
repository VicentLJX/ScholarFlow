# G1b 书目交换与引用的上游核验

核验日期为 2026-12-10。范围包括 BibTeX/BibLaTeX 解析、RIS 交换和本地引用格式化。以 GitHub 固定提交查阅源码、包清单及 CI 配置。实际本地测试使用本项目原创的虚构书目。

| 仓库与固定版本 | 源码与许可证 | 核验与决定 |
| --- | --- | --- |
| [typst/biblatex v0.11.0](https://github.com/typst/biblatex/tree/4ed6a780d878e76512e41ccfaa899e34f5589f04)，2025-09-25，`4ed6a780d878e76512e41ccfaa899e34f5589f04` | `Cargo.toml`、`src/raw.rs`、`src/lib.rs`、`src/resolve.rs`、`src/chunk.rs`、`src/types/person.rs`、`.github/workflows/ci.yml`。MIT OR Apache-2.0，仓库保留两份许可文件。 | 复用原始语法解析、字符串宏、LaTeX 重音转换和作者解析。CI 配置在 Ubuntu 上执行 Rust 1.89 构建、测试、Clippy、格式和文档检查。Cargo 包的 `.cargo_vcs_info.json` 与 GitHub 提交一致，包 SHA-256 与 crates.io 索引一致。此版本用本地 macOS arm64 编译并通过下述本项目测试。 |
| [chmodas/biblio v0.1.0](https://github.com/chmodas/biblio/tree/e86aef3c8d6358fde49b8035cb1b6285f116c777)，2026-03-24 发布，`e86aef3c8d6358fde49b8035cb1b6285f116c777` | `Cargo.toml`、`src/ris.rs`、`src/bibtex.rs`、`.github/workflows/ci.yml`，MIT OR Apache-2.0。 | 多格式解析和序列化可复用，同时会引入 `quick-xml`、`winnow` 以及库自有的统一记录模型。CI 配置在 Ubuntu 稳定版 Rust 上运行 Clippy、格式检查和覆盖率任务。本轮只需 RIS 和既有六个元数据字段，使用项目内行式映射并单独验证。 |
| [typst/hayagriva v0.10.1](https://github.com/typst/hayagriva/tree/e51299ecd1a9f62b2f069af2f554ae4e84d50527)，2026-06-14，`e51299ecd1a9f62b2f069af2f554ae4e84d50527` | `Cargo.toml`、`src/csl/`、`tests/citeproc.rs`、`README.md`、`NOTICE`、`.github/workflows/ci.yml`。引擎 MIT OR Apache-2.0，默认 `archive` 中样式为 CC BY-SA 3.0。 | 候选适合后续标准引用。GitHub 工作流配置在 Ubuntu 上执行 Rust 1.91 构建和 `cargo test --features csl-json`。关闭 `archive` 后仍需 `citationberg`、ICU、YAML、语言标签等依赖，且需要独立选择和归档 CSL 样式及语言文件。本轮采用自定义纯文本作者—年份条目。该候选进行了源码和配置核验。 |
| [zotero/zotero-docs](https://github.com/zotero/zotero-docs/blob/edde657b6595d477949599cf5cf743186a47629d/content/dev/data_formats.md)，2026-12-04，`edde657b6595d477949599cf5cf743186a47629d` | `content/dev/data_formats.md`。GitHub SPDX 为 `NOASSERTION`，[仓库 LICENSE](https://github.com/zotero/zotero-docs/blob/edde657b6595d477949599cf5cf743186a47629d/LICENSE) 的抬头为 GNU AGPL v3。 | 仅作为 RIS 交换差异的资料来源，配合 [RIS 格式说明](https://gris.readthedocs.io/en/stable/specification.html) 自行实现支持字段的映射。 |

## 选用依赖与验证

- `Cargo.toml` 固定 `biblatex = "=0.11.0"`。`cargo tree --offline --locked --manifest-path src-tauri/Cargo.toml -p biblatex` 显示直接使用 `paste 1.0.15`（MIT OR Apache-2.0）、`roman-numerals-rs 3.1.0`（0BSD OR CC0-1.0）、`strum` 和 `strum_macros 0.27.2`（MIT）、`unicode-normalization 0.1.25`（MIT OR Apache-2.0）及 `unscanny 0.1.0`（MIT OR Apache-2.0）。`unicode-normalization` 使用 `tinyvec 1.13.3`（Zlib OR Apache-2.0 OR MIT）。精确的完整依赖清单及哈希见 `Cargo.lock`。
- Cargo 公网请求遇到 TLS 超时。通过官方 crates.io 稀疏索引与公开下载端点补齐项目本地缓存，核对包内 VCS 提交和索引 SHA-256，之后用锁文件离线编译与运行。
- 记录的是已读取的上游工作流配置。GitHub 检查查询返回过混合成功和失败结果，按各仓库补查报告时返回 HTTP 403，因此固定提交的上游检查状态留作未确认。
- `cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --no-default-features --lib bibliography::tests` 在 macOS arm64 通过 8 项，覆盖字符串宏、LaTeX 重音和分组、循环宏、DOI 连字符、RIS 续行、整批拒绝、重启与重复导入、不同 DOI 的相同元数据、编辑后引用、两种格式回读及同名文件保护。
- 样本与代码见 `src-tauri/src/bibliography.rs`。本次子模块证据为 macOS arm64 Rust 测试，Windows、iOS 上游与集成运行仍待验证。
