# ScholarFlow｜Codex 开发总纲 v0.2

更新：2026-12-10｜状态：开发启动规范，非已实现功能清单

> **决策优先级**：用户最新明确指示 > 本总纲 > 初次调研报告 v0.1 > 静态效果图。旧报告要求先验证 120Hz 才开展业务开发，该前置门槛已经取消。保留未来高刷新率性能目标，但当前先做可用产品，不为帧率专项测试停工。

## 1. 产品目标与边界

开发 AI Native、Local First 的新一代科研文献管理软件，具备替代 Zotero 的长期潜力。不是简单套壳、聊天框或功能拼贴；强调快速、轻量、美观、方便、实用，**界面和功能现代化均为强制要求**。

- Rust 承担领域模型、数据、文件、检索、AI、同步等核心逻辑；UI 允许 React/TypeScript，平台能力允许 Swift 等原生桥接。
- macOS（Apple Silicon，用户 Mac mini M4 16GB）优先开发和验证；Windows x64、iPhone、iPad 从架构开始兼容，不假装已经发布或真机通过。
- 无账号、无网络、无 AI Key 时，文献管理、阅读、笔记和检索等基础能力必须可用。
- 支持自定义 AI API、按任务分配模型、自由选择存储位置；账号服务不等同于强制托管论文。
- 优先 GitHub 成熟开源项目与组件，先评估复用/二次开发，再决定自研；不盲目重写成熟算法，也不盲目 Fork 整个产品。
- 当前不公开仓库、不部署外部服务、不产生费用、不访问真实文献库、不修改系统配置；需这些操作时另行获得授权。所有开发限定在用户指定的项目目录。可用虚构数据和有合法许可的测试文件。

## 2. 技术决策：起步方案（可经 ADR 修订）

| 层 | 初始选择 | 选择原因及限制 |
|---|---|---|
| 应用壳 | Tauri 2 | 桌面与移动共享工程路径，系统 WebView；需实际验证移动插件 |
| UI | React + TypeScript + Vite；Tailwind CSS / shadcn/ui（择需引入） | 现代设计系统、可复用组件；不重复造组件，不引入庞大依赖 |
| Rust | Cargo workspace、Serde、Tokio、thiserror 等按需 | 独立领域核心，可在无 UI 的测试中调用 |
| 本地数据 | SQLite + SQLx 或 rusqlite（二选一，ADR 记录） | 迁移、事务、外键、FTS5；依赖需验证 iOS/Windows |
| PDF | 先比较 PDF.js / EmbedPDF 等可实际运行方案 | 优先阅读、文本选取、批注与跨端兼容；渲染适配器隔离，未来可换 PDFium/Hayro/原生 GPU |
| 检索 | SQLite FTS5 起步，后续评估 Tantivy、向量检索 | 初期简化依赖；索引可重建 |
| AI | Rust Provider trait + 按需 HTTP/SSE 客户端 | OpenAI-compatible 优先，后续 Anthropic/Gemini 独立适配 |
| 存储 | StorageProvider trait；WebDAV/S3 评估 OpenDAL | 元数据增量同步与附件分开；iCloud/百度官方 API 单独验证 |
| 同步服务 | 可选 Axum + PostgreSQL + blob store（后期） | 本地功能不依赖远端；用测试服务验证同步 |
| 引用 | 评估 citeproc-js/citeproc-rs/hayagriva、CSL styles | 样式和处理器许可证各自核查；GB/T 7714、APA、IEEE 等 |

不要同时集成多个同类引擎。先用最小、可维护的实现；将未选方案写入 ADR。不要无理由安装全局依赖、升级工具链或调用 sudo。

## 3. GitHub 优先：开发前审查与复用清单

第一阶段报告是初步远程调研，不是可直接使用的源码审计。Codex 必须先读取现有工程、Cargo/package 清单及 docs，避免重复初始化。再针对当前要做的模块搜索 GitHub，优先官方仓库，记录访问日期、URL、分支/tag/commit SHA、最近提交/发布、关键目录与具体文件、许可证及第三方依赖、跨平台状态、构建和测试结果。无网络时注明并使用现有缓存，不虚构。

| 候选仓库 | 重点查看 | 默认处理 |
|---|---|---|
| https://github.com/thewrenapp/wren | 文献模型、导入、元数据、搜索、阅读与笔记 | 首选评估；主项目与 Connector 许可可能不同，逐路径复核 |
| https://github.com/LumeResearch/Lume | AI 文献阅读、翻译、PDF 后端 | 核实是否真实可访问、可构建与许可，再决定复用 |
| https://github.com/PoHsuanLai/rotero | Rust workspace、采集、引用、MCP | 参考功能/架构；AGPL 风险，先审查再复制任何代码 |
| https://github.com/readest/readest | Tauri iOS 构建、阅读交互、进度同步 | 优先研究移动端；审查 AGPL 义务，默认不复制代码 |
| https://github.com/zotero/zotero | 文献类型、迁移、标注模型、引用 | 数据兼容与独立实现，避免未审核的代码复制 |
| https://github.com/zotero/translators | 网页文献采集规则 | 单独核查许可；初版先 DOI/文件导入 |
| https://github.com/mozilla/pdf.js | PDF 渲染、选区、文本层 | 初版候选，验证许可证、worker、CSP、移动端 |
| https://github.com/embedpdf/embed-pdf-viewer | 组合式现代阅读器 | 核实包、具体功能、许可证及使用成本 |
| https://github.com/ajrcarey/pdfium-render | 原生 PDF 引擎接口 | 后续候选，核查动态库和打包 |
| https://github.com/LaurenzV/hayro | 纯 Rust PDF | 后续性能候选，不假设功能完整 |
| https://github.com/apache/opendal | 存储 Provider | WebDAV/S3 依赖及特性验证 |
| https://github.com/automerge/automerge | 并发笔记和离线合并 | 先评估实际需求，避免将 PDF blob 放入 CRDT |
| https://github.com/zotero/citeproc-rs | Rust CSL | 对照成熟处理器与测试集 |
| https://github.com/Juris-M/citeproc-js | CSL 引用 | 核查许可证、格式测试与打包 |
| https://github.com/citation-style-language/styles | 引用样式 | 核查样式许可与版本，保留署名 |

上述是候选入口，不是本轮已核实的最新数据。补充新发现的项目，给出选用、参考或拒绝的理由。禁止把 Stars 当成熟度的唯一指标。宽松许可也必须保留通知与来源；AGPL/GPL/未知许可不得在项目分发策略未明确时直接拷贝。创建 `docs/research/open-source-audit.md`、`THIRD_PARTY_NOTICES.md`（有实际依赖后填）、`docs/adr/`。保留来源和固定版本；不把临时克隆源码或凭据提交到项目。许可证最终判断需复核，不能假设调用进程或 FFI 自动规避义务。

## 4. 产品设计与主要工作流

现有四张 PNG/SVG 是原创静态概念稿，放在 `docs/mockups/`，不是实测截图，不要求逐像素照抄。参考 Linear 的清爽、Zed 的高效工作区、Notion 的块式笔记、NotebookLM 的可溯源问答、Raycast 的命令面板，不复制品牌资产。

**桌面端**：侧栏（全部文献、最近、待读、收藏、研究项目、标签）、中间虚拟化列表/表格、右侧可折叠详情/AI；可调整宽度；多标签阅读；命令面板 Cmd/Ctrl+K；全局搜索；原生文件导入、拖放；设置与任务中心；统一深浅色、系统主题、空状态、加载、错误、成功反馈。避免满屏卡片、无意义仪表盘、过度渐变或炫技动效。中文/英文文案、键盘操作、焦点态、可读字号和对比度，从首轮纳入。

**iPhone/iPad**：文献库/搜索/阅读/笔记/设置，移动端独立布局；分享导入、离线附件、触屏标注、阅读续接；iPad 多列和 Pencil 后续验证。不能把桌面三栏简单缩小。

**PDF 阅读**：文档标签、目录、搜索、缩放/适宽、文本选区、页码定位、阅读进度、高亮/文字批注。预留双语翻译、图表/公式识别、选区问 AI、原文证据跳转。不要把整份 PDF 当作 UI 数据来回传 IPC；使用受控资源协议或分块接口。

**AI**：统一 Model Hub（Base URL、API Key、模型 ID、连通性测试、能力标记、默认模型、按任务分配）；流式输出、取消、超时、退避、用量及缓存。结构化字段含研究问题、创新、方法、数据集、指标、结果、局限和证据。多论文矩阵支持字段自定义、过滤、导出。研究 Agent/MCP、学术发现、语义检索后续扩展，不先做空壳菜单。

## 5. 架构与目录

```mermaid
flowchart TB
 UI[React/TS Desktop + Mobile] --> IPC[Tauri IPC / platform bridge]
 IPC --> CORE[Rust domain/application services]
 CORE --> DB[SQLite repositories + FTS5]
 CORE --> FILE[Content-addressed attachment store]
 CORE --> READ[PDF reader adapter + annotations]
 CORE --> AI[AI Provider + task queue + evidence]
 CORE --> SYNC[Change journal + merge]
 SYNC --> STORE[StorageProvider]
 STORE --> CLOUD[WebDAV / S3 / optional cloud adapters]
 SYNC --> SERVER[Optional account/sync server]
```

建议先保持精简，只有真实需求才拆 crate；已有工程优先尊重现状：

```text
ScholarFlow/
  AGENTS.md                  # 开发规范
  README.md                  # 实际可用的启动、测试说明
  Cargo.toml                 # workspace，若需要
  apps/client/               # React + Tauri 2，src-tauri/ 内平台壳
  crates/core/               # domain / application use cases
  crates/db/                 # migrations, repositories, transactions
  crates/pdf-core/           # 文档、页、坐标、标注、backend contract
  crates/import/             # PDF/BibTeX/RIS/DOI/Zotero import
  crates/search/             # FTS，未来 semantic search
  crates/ai/                 # Provider，任务，证据与缓存
  crates/sync/               # journal，冲突，幂等合并
  crates/storage/            # local, WebDAV, S3 adapters
  services/sync-server/      # 后续实现，当前无需搭空壳
  docs/{adr,research,mockups,reference}/
  tests/fixtures/            # 合法许可测试文件
  docs/progress.md           # 每个阶段记录
```

Rust core 不依赖 Tauri UI 类型；IPC 使用显式 DTO 和统一错误类型。UI 不直接修改数据库文件。禁止硬编码用户机器路径。用应用数据目录存本地数据，提供配置/测试覆盖；校验路径、文件大小、MIME 与内容，防止目录穿越、恶意文件和导入重复。

## 6. 本地数据库与文件

先实现 libraries、items、creators、item_creators、collections、collection_items、tags、item_tags、attachments、annotations、reading_progress、notes；后续再增加 ai_artifacts、jobs、devices、change_log、tombstones、conflicts。所有跨端实体稳定 UUID；UTC 时间、事务、迁移版本、外键、唯一约束和软删除语义明确。元数据不强制有 DOI；题名/作者/年份允许缺失并可编辑，避免 AI 臆造。

附件使用 SHA-256 去重，按内容地址保存不可变 blob；原文件不删除、不修改。导入先临时文件校验，原子落盘与数据库记录需处理失败补偿；禁止只按文件名去重。FTS5 索引可重建，验证中英文搜索；Zotero 迁移只读源库、先预览、支持回滚，保存映射/错误报告。提供备份导出、恢复检查、删除确认与回收站策略。标注存 PDF 内容哈希、页号、规范化坐标/四边形、文本锚点与创建时间；缩放旋转时正确转换。

## 7. 账号、同步、隐私（后续阶段）

账号与存储服务分离；允许完全离线。SQLite 仅本地使用，不把活动数据库直接放在网盘同步目录。写入实体和变更日志应同事务；同步包包含 library/device/op ID、基准修订号、操作、完整性校验；下载合并幂等、可恢复。附件按哈希上传/按需下载；并发修改不可静默覆盖。笔记 CRDT 是否需要由测试与 ADR 决定；元数据冲突显式展示，删除 tombstone，支持设备撤销和安全恢复。WebDAV/S3 优先；iCloud/百度网盘必须官方 API 与授权能力核实（跨平台、配额、审核），不可使用私有 API、账号密码抓取或宣称首发支持。密钥存 OS Keychain/Credential Manager；不写入日志、源码、明文同步；AI 外传数据应提前告知内容和服务商，默认不自动上传整篇 PDF。不要对接真实付费 API 测试，使用 mock transport。

## 8. 开发顺序及每阶段验收

| 阶段 | 范围 | 结束条件 |
|---|---|---|
| G0 | 只读环境/现有项目审查、当前模块开源调查、ADR、最小工程初始化 | 环境与版本记录；选型有证据；能构建/测试最小壳；不做高刷闸门 |
| G1a（首轮交付） | 真实桌面文献库：Rust+SQLite、文件导入、元数据编辑、标签/收藏、搜索、附件、现代 UI | 实际运行；导入一份合法测试 PDF，重启后数据仍在，检索/编辑/去重可测；空态、错误、主题、键盘、持久化均有效 |
| G1b | PDF 阅读、批注/阅读位置、BibTeX/RIS、Zotero 只读迁移、引用 | UI 操作与持久化集成测试；文本选择/页跳转/标注坐标、源库不修改 |
| G2 | 本地备份恢复、账号/同步协议、WebDAV/S3/可选自建服务、iOS/Windows 构建验证 | 模拟两个客户端，断网、重试、并发编辑、附件重复、恢复均可验证；缺设备则标未验证 |
| G3 | 自定义 AI Model Hub、证据问答、翻译、结构化分析和多论文矩阵 | mock API 流式/错误/取消/预算/缓存；证据跳转正确；无 Key 仍可用 |
| G4 | 学术发现、语义检索、Agent/MCP、移动体验、更多云适配与发布准备 | 官方 API 审查、权限与安全测试、真实平台验证；未知平台不宣称支持 |
| G5 | 性能专项：PDF 后端替换、GPU 合成、缓存、120Hz+ 自适应 | 4K 144Hz、ProMotion 等真机记录；不得凭架构推测结果 |

阶段可根据依赖调整，说明原因。当前优先 G0 → G1a 的可运行闭环，G1b 后持续推进。不要通过一次性生成大量空 crate、未接线 UI、假数据库、硬编码 AI 输出来制造进度。真实样例数据必须明确标识。正常开发阶段可以先用默认 PDF 渲染器；不要因无法达到 120 FPS 或没有高刷设备而停止。

## 9. 测试与性能目标

实际运行命令应根据选定 package manager、Cargo 结构与现有环境决定；建议 Rust `cargo fmt --check`、`cargo clippy`、`cargo test`；前端 typecheck、lint、unit/integration test、build；涉及 Tauri 时运行本地开发命令/构建。已有失败先排查，不删测试、不全局禁用警告。记录每条命令、退出状态和简要日志。尽量使用截图检查窗口布局和交互；无 GUI 则写明，不能宣称目测通过。

| 测试 | 预期 |
|---|---|
| 断网运行 | 导入、浏览、编辑、搜索、阅读仍工作 |
| 重启持久化 | 元数据/收藏/标注/阅读进度保留 |
| 相同附件重复导入 | 哈希去重，不丢独立文献元数据 |
| 损坏、加密或超大 PDF | 清楚报错或安全降级，不冻结、不损坏数据 |
| 跨端构建 | macOS 本机优先；Windows/iOS 只能按实际 CI/真机结果记录 |
| 同步（G2） | 重放幂等，冲突可见，断网恢复，备份恢复 |
| AI（G3） | 无 Key 可用基础功能，mock 401/429/超时/取消，证据验证，密钥不落日志 |

长期挑战目标：普通 PDF 首屏 ≤1s、万条文献索引 P95 ≤100ms、桌面冷启动 ≤1.5s、空闲内存 ≤200MB（计 WebView），均以基准和真实硬件测量为准。高刷阶段支持 120 FPS 目标、144/165/240Hz 自适应，不设置人为 60 FPS 上限；120Hz 帧预算 8.33ms、144Hz 6.94ms、165Hz 6.06ms、240Hz 4.17ms。记录 P50/P95/P99、掉帧、内存、功耗、冷热缓存与测试文件 SHA-256。**现在不是验收门槛，不需要先验证 GPUI、wgpu 或原生高刷。** 不依赖私有系统 API；保持 PDF adapter、缓存与标注坐标独立，方便后续替换。

## 10. Codex 协作、留档、交付

- 每次先确认实际工作目录、已有文件和 git 状态；不覆盖用户未提交修改。不在错误目录初始化，不在 home/root 散落工程文件。
- 先调研再实现；每个关键决策记录 ADR：背景、候选、理由、风险、后续变更条件。新增依赖核验来源/版本/许可。
- 允许在授权目录内修改源文件和运行安全本地构建、测试；安装系统软件、申请开发者账号、远端 push、公开仓库、付费、修改用户设置前必须单独获得许可。
- 不把真实 API Key、token、私有论文、个人数据或真实云凭证写入仓库；`.env.example` 仅放占位；不硬编码测试机器路径。
- 每阶段更新 `docs/progress.md`：日期、任务、实际修改、验证命令及结果、未完成/阻塞、下一步；可选本地 git commit，禁止擅自 push。避免为了追求连续推进而跳过验证。
- 每轮答复：实际完成项、运行方式、测试结果、截图/日志（可用时）、遗留风险和下一步；明确区分计划、代码已实现、已编译、真机已测。用户未授权的外部操作先停止对应操作，不需要为可继续的本地工作反复询问。

**当前任务：** 启动 G0，并在环境允许时直接推进 G1a，交付一个真正可运行的现代化桌面文献库；不要只给架构图、调研文章或静态 Demo。
