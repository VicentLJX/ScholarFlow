# 第三方软件声明

ScholarFlow 使用以下直接第三方软件。精确构建版本由根 `package-lock.json` 和 `src-tauri/Cargo.lock` 固定。

| 软件 | 阶段 | 上游许可 |
| --- | --- | --- |
| [Tauri / Tauri API / CLI](https://github.com/tauri-apps/tauri) | 桌面壳、IPC、开发及打包 | MIT 或 Apache-2.0 |
| [Tauri Dialog / Opener](https://github.com/tauri-apps/plugins-workspace) | 本机选择、保存及打开文件 | MIT 或 Apache-2.0 |
| [React / React DOM](https://github.com/facebook/react) | UI | MIT |
| [Lucide React](https://github.com/lucide-icons/lucide) | UI 图标 | ISC，包内亦保留 Feather 的 MIT 声明 |
| [PDF.js](https://github.com/mozilla/pdf.js/releases/tag/v5.7.284) | 预览引擎和 Worker | Apache-2.0 |
| [rusqlite](https://github.com/rusqlite/rusqlite) / SQLite | 本地持久化，包含 bundled SQLite | MIT / SQLite Public Domain |
| [RustCrypto sha2](https://github.com/RustCrypto/hashes) | 附件 SHA-256 | MIT 或 Apache-2.0 |
| [serde](https://github.com/serde-rs/serde) / [serde_json](https://github.com/serde-rs/json) | IPC 与本地 JSON 备份清单 | MIT 或 Apache-2.0 |
| [Typst biblatex 0.11.0](https://github.com/typst/biblatex/tree/4ed6a780d878e76512e41ccfaa899e34f5589f04) | 离线 BibTeX/BibLaTeX 解析 | MIT 或 Apache-2.0 |
| [rustix](https://github.com/bytecodealliance/rustix) | Unix 上安全打开 Zotero 库内受控路径 | Apache-2.0 WITH LLVM-exception、Apache-2.0 或 MIT |
| [tempfile](https://github.com/Stebalien/tempfile) | 附件临时文件和测试隔离 | MIT 或 Apache-2.0 |
| [Apache OpenDAL 0.60.0](https://github.com/apache/opendal/tree/5680570a88347660c075d9d190c880e78adab4b4) | 可选远端存储客户端与 Reqwest 传输桥 | Apache-2.0，含 ASF NOTICE |
| [Reqsign AWS v4](https://github.com/apache/opendal-reqsign) | 可选 S3 请求签名及显式凭据提供器 | Apache-2.0 |
| [Reqwest](https://github.com/seanmonstar/reqwest) / [rust-url](https://github.com/servo/rust-url) | 模型及远端存储的 HTTP/TLS 与端点解析 | MIT 或 Apache-2.0 |
| [Tokio](https://github.com/tokio-rs/tokio) | 模型流取消与集成测试运行时 | MIT |
| [uuid](https://github.com/uuid-rs/uuid) | 模型配置 ID 验证与 WebDAV 临时对象标识 | Apache-2.0 或 MIT |
| [Vite / React 插件](https://github.com/vitejs/vite)、[@types/react、@types/react-dom](https://github.com/DefinitelyTyped/DefinitelyTyped) | 构建及类型检查 | MIT |
| [TypeScript](https://github.com/microsoft/TypeScript) | 类型检查 | Apache-2.0 |

构建将 `pdfjs-dist` 原版许可、CMap、标准字体、ICC、WASM 和目录内的许可文档放入 `pdfjs/`。其附属材料适用各自声明，包括 Foxit 字体、SIL OFL 1.1 的 Liberation 字体和 WASM 编解码实现。React、Lucide 和 Tauri API 的 npm 许可文本放入 `notices/`。Rust 直接和传递许可清单在对外分发前需针对目标构建单独核完；本轮产物用于本机开发验证。

[上游核验表](docs/research/G0-upstream-audit.md)列出的 Wren、Rotero、Readest、Zotero、EmbedPDF 及 Lume 没有 vendoring 或分发源码。样本 PDF、书目和 Zotero 测试库均由本项目生成，不含第三方论文或真实业务数据。

阅笺的应用图标使用本项目的 [CoreGraphics 绘图脚本](scripts/make-macos-icon.swift) 生成。
