# ScholarFlow 开发进度

## 2026-12-10 · G0 与 G1a

- 审查起点为 ``，目录完全为空。Git 返回 `not a git repository`。项目内找不到 `AGENTS.md`、`docs/ScholarFlow_开发总纲_v0.2.md`、`docs/reference/` 或 `docs/mockups/`。本轮以用户当前消息为规格，恢复原资料后需要补做对照。
- 本机 macOS arm64，可用 Node 24.20.0、npm 11.19.0、Xcode Command Line Tools 和登录桌面。起初没有 Rust/Cargo。默认沙箱无法解析 GitHub、Rust 和 npm 域名，公开依赖使用核准的网络调用，缓存限定在项目 `.build-tools/`。
- 实施顺序为 G0 工具链和上游核验，G1a 存储、导入与去重、编辑与组织、搜索与附件、界面和本机验证。120 FPS、144 Hz、高刷基准、AI、账号与同步属于后续范围。

### G0 · 工程与调研

- 建立了 Tauri 2、React/TypeScript 与单一 Rust 应用 crate。npm 和 Cargo 锁文件均已生成。Rust 1.96.0 放在 `.build-tools/toolchain/`，缓存保留在项目内。Rust 组件经 SHA-256 核对。macOS 构建使用 Command Line Tools，不需要完整 Xcode 来运行本轮桌面包。
- 固定提交下查验 Wren、Rotero、Readest、Zotero、PDF.js、EmbedPDF 及 Lume 同名候选。决定和证据见 [G0 上游核验](research/G0-upstream-audit.md)、[本地文献库 ADR](adr/0001-local-library.md)和[第三方软件声明](../THIRD_PARTY_NOTICES.md)。旧报告所指 Lume 的具体仓库尚待确认。

### G1a · 文献库

- Rust 负责 SQLite schema、书目修改、星标、分类关系和搜索。附件按 SHA-256 管理，重复 PDF 返回现有条目。多文件导入逐项报告，原始文件保留，导出用独立副本并拒绝覆盖已有文件。
- 实现原生文件选择器、三栏文献库、搜索、附件详情与主题切换。PDF.js 由可替换接口接入，Worker、字体及其他渲染资源一并打包。
- 用独立合成的 North Star 和 Tidal Notes 样本验证。第一次原生选择器操作误导入了一份非样本 PDF 的副本，未查看内容，源文件未改变。该次创建的测试库及副本已移除。复测使用 `.build-tools/qa-fixtures-library/`，选择器在调试模式直接定位到项目 `fixtures/`。

### 构建及自动化测试

| 命令 | 结果 |
| --- | --- |
| `npm ci --offline --cache "$PWD/.build-tools/npm" --no-audit --no-fund` | 成功。npm 提示 esbuild、fsevents 的安装脚本未列入允许清单。后续构建成功。 |
| `npm test` | 2 项通过，覆盖真实样本离线解析与 PDF 画布分辨率计算。 |
| `npm run build` | TypeScript 检查与 Vite 生产构建成功。 |
| `cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --no-default-features` | 6 项 Rust/SQLite 集成测试通过。 |
| `cargo test --offline --locked --manifest-path src-tauri/Cargo.toml` | 桌面 feature 编译成功，6 项集成测试通过。 |
| `rustfmt --edition 2021 --check src-tauri/src/lib.rs src-tauri/src/main.rs src-tauri/build.rs src-tauri/tests/library.rs` | 通过。 |
| `CARGO_NET_OFFLINE=true APPLE_SIGNING_IDENTITY=- npm run tauri -- build --debug --bundles app` | 原生调试包约 33.27 MiB，ad-hoc 签名和 `codesign --verify --strict` 均通过。 |

### macOS 原生 GUI

- 使用本地调试包和 `tauri://localhost/` 加载随包资源。默认沙箱的 LaunchServices 返回 `kLSNoExecutableErr`，登录桌面启动成功。完整启动命令见 [README](../README.md)。
- 实际通过原生选择器导入 North Star，重新导入收到「已在库中」且库中只有一篇。编辑标题和作者、加星标、创建并关联收藏夹和标签，验证搜索有结果以及零结果场景。
- 通过原生选择器添加 Tidal Notes，详情显示两个附件。解除该附件关联后只剩 North Star。PDF.js 在真实窗口绘制两页，修正预览滚动区域与编辑弹窗初始焦点后复测通过。
- 浅色、深色均在实际窗口切换。退出并重新启动同一测试库，文献、编辑后的元数据、星标、收藏夹、标签、剩余附件和深色外观仍在。SQLite `integrity_check` 返回 `ok`，两份库内内容对象与合成样本的 SHA-256 一致。

### 待验证和下一阶段

- 本轮未覆盖 Windows、iPhone/iPad、安装签名公证、复杂或加密 PDF 语料。导出字节与拒绝覆盖行为有 Rust 测试，原生保存对话框和外部阅读器未做交互验收。120 FPS 与 144 Hz 专项不属于首版门槛。
- 当时工作区缺少交接资料。后续已从下载目录恢复并核对，见下方 G1b 记录。

## 2026-12-10 · 恢复完整交接包并推进 G1b

- 恢复原 ZIP 中全部 13 个文件，核对总纲、AGENTS、历史报告和四张概念图。源 ZIP 的 SHA-256 为 `802d088bcd14c9e04dfb72d1045c53e1ee6fee5fbf1e1a342e9a2273056b368c`。补查确切的 `LumeResearch/Lume`，核验见[开源审计](research/open-source-audit.md)。
- 实现可替换的分块 PDF 阅读后端、真实阅读标签页、文本选择、目录和全文查找、批注及阅读续接。SQLite 从 v1 顺序迁移至 v3，补齐 FTS5 和 UUID；文献库按概念图对齐配色和工作区结构。
- 实现 BibTeX/RIS 双向交换、作者–年份文字引用及 Zotero 只读预览、迁移、报告和撤销保护。新依赖 biblatex 与 rustix 已记录许可。
- 通过 `npm test` 的 8 项测试。使用 `cargo test --offline --locked --manifest-path src-tauri/Cargo.toml`，默认和 `--no-default-features` 各通过 21 项。TypeScript、Vite 生产构建、RustFmt、全目标 Clippy `-D warnings` 和 `codesign --verify --strict` 均通过。最新 ad-hoc 签名调试包约 36.03 MiB。此轮打包未执行外部分发公证。
- macOS 原生验证了 v1 样本库升级、190,569 字节样本 PDF 渲染及目录跳转、文本选择/高亮/笔记、文内查找和重新打开标签续接。退出应用后，SQLite 完整性检查为 `ok`，页码 2、缩放 1.47 及批注笔记可读。
- 原生测试分别导入 BibTeX/RIS 样本，复制引用，导出两种格式和 PDF 副本。合成 Zotero 库迁移报告为一篇文献及一份 PDF 新增、三项跳过、一项失败。源 SQLite 和源 PDF 前后 SHA-256 一致。macOS「预览」由合成 PDF 的系统打开操作启动。
- 依用户要求交接给下一位 agent。[开发接力交接](HANDOFF.md)包含完整复现命令、代码入口和实施顺序。接手应首先用最终包在原生界面确认整进程重启后的阅读续接，再开始 G2 的本地备份恢复。正式 CSL 样式、复杂 PDF 与跨端构建仍待验证。

## 2026-12-10 · 完成 G1b 重启复核与 G2 本地备份

- 从原生退出后重新启动最终 G1b 调试包。保留的合成文献库可读，打开有目录的合成 PDF 后恢复第 2 页、文本高亮和笔记。
- 在侧栏实现 SQLite 在线备份、SHA-256 清单、原生选择目录、独立恢复和下次启动库切换。保留有阅读/批注引用的已解除关联 PDF。完整性和 schema 校验失败不发布副本。
- 原生备份包 `.build-tools/g2-exports/ScholarFlow-Backup-s8tzXL/` 含 5 篇文献与 3 份 PDF，数据库和 PDF 的 SHA-256 均与清单一致。恢复到 `.build-tools/g1b-upgrade-library/recovered-libraries/recovered-ERjESn/`，重启后确认打开恢复副本，并找回原页码和批注。随后只在副本加星标，数据库检查显示原库为 0、副本为 1。下次启动已设回合成原库。
- G2 备份版本通过前端 8 项测试、Rust 默认及无默认 feature 各 26 项测试（含备份 5 项）、RustFmt、全目标 Clippy 和本机离线构建。调试包签名校验通过，约 36.79 MiB。
- 上一轮交接说明作为当时的快照保留。用户澄清应继续开发，已接续 G2 的本地同步验证。

## 2026-12-10 · G2 离线书目同步核心

- schema v4 增加文献库 UUID、副本标识、原子书目发件箱、接收游标及冲突记录。副本标识保存在 SQLite 快照之外。v3 备份可独立恢复并在打开时升级，源备份原样保留。
- 实现基于 SHA-256 的分批书目包、重放去重、断序保护和并发冲突保留，使用本机目录传输验证不可覆盖发布。两个由同一合成快照建立的副本已验证离线重试；模拟了存储写入成功而回执丢失，重试后目录保留一份包，接收端只应用一次。
- 前端 8 项测试通过，Rust 默认及无默认 feature 各 34 项通过。RustFmt、全目标 Clippy、Vite/TypeScript 和本机离线 Tauri 打包通过。最终 macOS 调试包约 36.81 MiB，ad-hoc 签名通过严格验证。
- 最终调试包在 macOS 打开原合成库并保存一条书目编辑。SQLite 升级至 v4，完整性检查为 `ok`，书目标题和同一事务记录的发件箱 JSON 一致。恢复副本的对应条目未变化，v3 备份库哈希保持一致。
- 本轮推进到 G2 本地备份恢复和书目同步核心。后续推进附件、分类和批注的同步范围、冲突解决界面、账号和远端 WebDAV/S3 适配；随后核验 Windows 和 iOS/iPadOS 构建。远端服务及外传留待授权环境和测试端点。

## 2026-12-10 · G2 原生目录同步

- 侧栏新增手动目录同步。通过文件原生选择器收发书目包，自动识别同库副本，对照本机发件箱核验已发布游标，防止发布缺口和同名篡改。并发修改可展开查看两版书目。
- 使用合成样本通过同一份 v4 备份建立 A、B 独立库。在 macOS 原生窗口让 A 发布、B 接收并刷新列表，随后两库各自编辑，A 接收时报告一条冲突，窗口并排显示两版标题。SQLite 完整性检查两库均为 `ok`，中转目录有三份书目包。
- `npm test` 8 项通过，`npm run build` 成功；`cargo test --offline --locked --manifest-path src-tauri/Cargo.toml` 默认和 `--no-default-features` 各 37 项通过。RustFmt、全目标 Clippy `-D warnings`、原生离线打包与严格签名检查通过。macOS 调试包约 37.33 MiB。

## 2026-12-10 · G2 可选 WebDAV / S3 传输

- `remote-sync` feature 接入 Apache OpenDAL 的 S3 和 WebDAV。S3 使用 SigV4 签名和 `If-None-Match: *`，WebDAV 对临时对象使用 `MOVE Overwrite: F`，并用合成探针拒绝冒充支持不可覆盖移动的端点。两者共用原来的书目同步协议。桌面版需要用户手动发起，凭据仅用于当次操作。[取舍与边界](adr/0008-remote-metadata-transport.md) · [固定上游版本](research/G2-metadata-sync.md)。
- `cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --no-default-features --features remote-sync --test remote_sync` 的三项测试分别验证 S3 两副本往返与防覆盖、拒绝不安全端点、WebDAV 暂存移动和拒绝忽略前提的端点。默认沙箱拒绝本机端口绑定，测试在批准的 `127.0.0.1` 环境运行。全功能套件中的首次复跑暴露 macOS 已接受连接继承非阻塞状态，模拟服务改为显式阻塞后通过。
- `npm run build` 和 `npm test` 的 8 项通过。`cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --all-features` 的 40 项通过。全 feature、全目标 Clippy `-D warnings` 与严格签名检查通过。用 `CARGO_NET_OFFLINE=true APPLE_SIGNING_IDENTITY=- npm run tauri -- build --debug --bundles app --features remote-sync` 打包，含远端功能的原生调试包约 56.38 MiB。
- 原生窗口使用 `.build-tools/remote-gui.7C7KzpHF/` 中的合成副本和环回服务。A 编辑并从 WebDAV 表单发布，B 从同一地址接收一项，列表立即显示标题。B 再用 S3 表单发布一项，模拟服务确认签名请求和条件写入。两份 SQLite 完整性检查均为 `ok`，模拟服务验收后关闭。真实服务、恢复账号和设备撤销待验证或实现。
- 当前 Mac 仅有 Command Line Tools，`xcodebuild -showsdks` 报缺完整 Xcode，项目 Rust 工具链也未装 `aarch64-apple-ios-sim` 或 `x86_64-pc-windows-msvc` 目标。Windows WebView2、iOS/iPadOS 模拟器和设备未验收。[Tauri 平台前置条件](https://v2.tauri.app/start/prerequisites/)。

## 2026-12-10 · G2 新文献与附件引用同步

- 同步协议新增 `createItem` 与 `linkAttachment`，文献用稳定 UUID，附件内容用 SHA-256 标识。只含编辑的包仍为 v1，旧包可读。schema v5 加发件/冲突类型和附件 `present` 标记。PDF、BibTeX/RIS 和 Zotero 导入都会记录操作。[ADR 0009](adr/0009-item-and-attachment-sync.md)
- 内容对象按哈希单独上传，先于引用发布；已存在的对象读回校验，不重复上传。下载边写边校验哈希与长度，通过后才落盘。目录与 S3/WebDAV 传输都实现了对象读写。同步界面显示上传、下载和待下载数，详情页标注「待同步下载」，附件冲突单独列出。
- 新增 `src-tauri/tests/attachment_sync.rs` 的 7 项测试：双副本新文献和 PDF 往返且编辑按 UUID 回传；两端导入同一 PDF 只存一份对象并记录关联冲突；上传回执丢失与下载中途断开后重试，不留半截文件；篡改、超长或缺失对象不会落盘，可按需单项下载；待下载引用经备份恢复后可在副本下载；本地再导入同一 PDF 可补齐待下载引用；v1/v2 版本兼容。
- 结果：`npm test` 8 项通过，`npm run build` 成功。`cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --no-default-features` 44 项通过，`--all-features` 47 项通过（含 3 项本机环回远端测试，本轮可绑定 `127.0.0.1`）。RustFmt 检查通过。本轮 Clippy 未运行，因为当前 shell 的 rustup 未找到 `cargo-clippy`。也未重新打包原生应用，未做 GUI 验收。远端 mock 测试尚未覆盖附件对象，附件路径仅由目录传输测试验证。

## 2026-12-10 · G2 删除同步与原生双库验收

- 新增 `deleteItem`、`unlinkAttachment` 和 `sync_tombstones`。详情页加「删除文献」及确认框，Zotero 撤销同步发出删除。对端已修改时保留条目并显示冲突。[ADR 0009](adr/0009-item-and-attachment-sync.md)
- 自动化：附件同步测试增至 10 项，远端模拟新增 S3 与 WebDAV 新 PDF 往返两项。全 feature Rust 套件 52 项通过，前端 8 项通过，RustFmt 与全目标全 feature Clippy `-D warnings` 通过（需直接调用 `.build-tools/toolchain/bin/cargo-clippy clippy ...`，`CARGO_HOME/bin` 里是 rustup 代理）。
- 原生验收（含 remote-sync 的调试包，56.86 MiB，ad-hoc 签名严格校验通过）：在 `.build-tools/g2-attach-gui/` 用同一空库复制出 A、B（删除 B 的副本标识）。A 经原生选择器导入 North Star 并同步，界面报「上传 1 份」，中转目录对象名即该 PDF 的 SHA-256。B 同步报「接收 2 项、下载 1 份 PDF」，列表出现文献，阅读器渲染出 PDF 内容。B 用「删除文献」删除并同步；A 再同步报「接收 2 项」，列表变为 0 篇，无冲突。退出后两库 `integrity_check` 为 `ok`，各有 1 条文献和 1 条附件 tombstone，PDF 内容对象保留。
- 同步对话框说明文字改为当前范围。仍未覆盖：分类/批注同步、真实 S3/WebDAV 端点、Windows 与 iOS。

## G2 分类与批注同步（2026-12-10）

- 新操作：`setGroup`（建立或改名，带改名前名称做前置条件）、`deleteGroup`（tombstone，条目保留）、`setMembership`；`createAnnotation`、`editNote`（带原备注做前置条件）、`deleteAnnotation`（tombstone）。分组以 UUID 寻址；两端离线建立同类同名分组时，收到的 UUID 记入 `sync_group_aliases` 指向本机分组。操作类型的 CHECK 约束移到 Rust 校验，后续新增类型无需重建表（schema v5 尚未发布，原地修改）。
- 本地记录：收藏夹/标签的建立、改名、删除、成员变更，以及批注的建立、改备注、删除，均与发件记录同一事务。Zotero 导入记录所建分组与成员关系，撤销时对清空的分组发 `deleteGroup`。
- 冲突：并发改名、改备注、同 ID 批注内容不同、成员关系所指文献/分组不存在时保留本机状态并写入冲突，同步对话框显示对应文字。阅读位置不同步。
- 自动化：新增 `tests/group_sync.rs` 5 项（分类与成员往返、离线同名合并与别名改名冲突、并发改名冲突、高亮与备注往返/删除、并发备注冲突）。全 feature Rust 57 项通过，前端 8 项通过，RustFmt、全目标全 feature Clippy `-D warnings` 通过，`npm run build` 通过。
- 原生验收（调试包 57.30 MiB，ad-hoc 签名严格校验通过）：`.build-tools/g2-groups-gui/` 新建 A，复制为 B。A 导入 North Star，新建标签「综述」并在详情页勾选，同步报上传 1 份 PDF；B 同步报接收 4 项、下载 1 份，侧栏出现「综述 1」，详情页显示该标签。两库 `integrity_check` 为 `ok`，分组 UUID 一致。批注同步只有自动化测试，未在界面上做高亮拖选验收。

## G2 冲突决策（2026-12-10）

- `Library::resolve_conflict(operation_id, use_incoming)` 与 Tauri 命令 `resolve_metadata_conflict`。书目、分组改名和批注备注冲突可采用收到的版本或保留本机版本：所选版本以「另一版本为前置条件」的普通操作发布，持有另一版本的对端随后干净应用，两端收敛；对端删除的冲突可「同意删除」（同一事务记录删除）；其余冲突只能忽略。本机记录已不存在时只允许忽略。
- `delete_item` 内部改为 `delete_item_recorded`，供冲突决策复用。
- 自动化：`tests/group_sync.rs` 新增收敛测试（B 采用 A 的分组名、保留自己的备注，A 忽略，同步后两端一致且无冲突）。全 feature Rust 58 项通过，前端 8 项，RustFmt、全目标全 feature Clippy `-D warnings`、`npm run build` 通过。
- 原生验收（调试包 57.38 MiB，签名严格校验通过）：沿用 `.build-tools/g2-groups-gui/`。A 将标签改名并同步；B 离线改为另一名称后同步，冲突区显示「标签改名：收到…，本机为…」，展开后点「采用收到的版本」，侧栏与标题变为收到的名称、冲突数归零，再同步发布 1 个包。两库 `integrity_check` 为 `ok`，分组名一致。
- 后续修正：同一设备对同一对象的后续操作干净应用时，自动清除该设备先前在此对象上造成的冲突（书目、分组改名、批注备注三类）。测试改为断言 A 无需操作即无冲突，全套 58 项通过、Clippy 通过。重建调试包（57.40 MiB）后 A 原生同步：一次收到 B 的中间改名和决策，冲突列表为 0，两库分组名一致、`integrity_check` 为 `ok`。报告文字的「新冲突」计数仍包括被随即清除的那一条。批注冲突的界面操作未做原生验收。

## G2 远端下载流式化与冲突计数（2026-12-10）

- 远端 PDF 下载改为 OpenDAL 阻塞读取器 `into_std_read` 流式写入校验哈希的落盘端，多读 1 字节判定超长，不再整份读入内存。HTTP 客户端由「整次请求 30 秒」改为「60 秒无数据即失败、整次上限 30 分钟」。
- 上传保持单次条件 PUT：查阅 `opendal-service-s3-0.60.0/src/core.rs`，`If-None-Match: *` 只加在单次 PUT 和追加写上，分片上传完成请求没有；WebDAV 写入器为 `OneShotWriter`。改分片会失去不覆盖保证，故不改。
- 同步报告的「新冲突」改为按发送副本净计：同一副本后续操作已清除的冲突不再计入。
- 自动化：新增远端流式下载大小检查测试（300 KiB 对象，按记录大小读取成功，记录少 1 字节即拒绝）和跨包冲突计数测试。全 feature Rust 60 项、无默认 feature 54 项通过，前端 8 项，RustFmt、全目标全 feature Clippy `-D warnings`、`npm run build` 通过；调试包重建（ad-hoc 签名严格校验通过）。本轮为后端改动，未做新的原生界面验收；远端仍只在本机环回模拟上验证。

## G2 远端凭据保存（2026-12-10）

- 新模块 `remote_profile`：`RemoteProfile`（无机密字段）、`SecretStore` trait、`KeychainStore`（macOS 登录钥匙串）、`MemoryStore`；`remember` / `load_profile` / `forget`。Tauri 命令 `saved_remote_profile`、`forget_remote_profile`，`sync_remote_metadata` 增加 `remember`，密码/密钥留空时读取钥匙串。决策见 [ADR 0010](adr/0010-remote-credentials.md)。
- 锁文件仅新增 `scholarflow → security-framework` 一条边（离线更新后 diff 确认）。
- 界面：远端表单预填已保存设置、有已存密钥时密码框可留空并提示、「在钥匙串中记住」复选框、「忘记已保存的设置」。原生检查发现复选框被通用输入样式拉伸、文字被挤到行尾，已修正并复查对齐。
- 自动化：新增 `tests/remote_profile.rs` 2 项（设置与密钥分离保存、文件中不含密钥、忘记幂等；拒绝含未知字段的设置文件）。全 feature Rust 62 项通过，两种 feature 组合的全目标 Clippy `-D warnings` 通过，前端 8 项、构建通过；调试包 57.90 MiB 重建。
- 原生钥匙串验收（用户已授权，2026-12-10，`.build-tools/g2-keychain-gui/`，合成库与环回 WebDAV 模拟服务）：
  - 验收前登录钥匙串中无 `org.scholarflow.desktop.remote-sync` 项。
  - 应用内填写合成账号密码并勾选「记住」，同步成功（发布 1 个同步包）。`security` 确认登录钥匙串出现该服务项，账号为文献库 UUID，密码与输入一致；`remote-profile.json` 只含地址和用户名，文献库目录中搜不到密码。
  - 退出并重启应用：表单从已保存设置预填，密码框为空。把模拟服务改为只接受这一组 Basic 凭据（错误或缺失返回 401，已用 curl 确认），同一端口重启后在应用内留空密码同步成功，服务端记录的所有 PUT/PROPFIND/MOVE/GET/DELETE 都带有正确凭据。
  - 点「忘记已保存的设置」：界面提示已删除，表单清空；`security` 确认钥匙串项已不存在，`remote-profile.json` 已删除。SQLite `integrity_check` 为 `ok`。模拟服务已停止。
  - 未覆盖：首次访问时的钥匙串授权弹窗（本次未出现，调试包为 ad-hoc 签名，正式签名后的行为待验证）、Windows/iOS 凭据库。

## 2026-12-10 · G2 本机同步副本管理

- 增加 schema v6 和「同步副本」面板，显示本机标识及已知副本。按接收副本隔离暂停设置；接收时先于包读取检查，在应用事务内再检查。恢复可接续历史包。备份恢复产生新的本机副本和独立接收设置。协议格式和依赖无需变更。[ADR 0011](adr/0011-sync-device-receiving.md)
- 新增双副本测试，覆盖暂停期间不推进游标、禁止暂停本机、重启持久化、备份恢复隔离和恢复后幂等补收。`npm test` 8 项、Rust 默认及无默认 feature 各 55 项、全 feature 63 项通过。前端生产构建、RustFmt、全目标全 feature Clippy `-D warnings` 和 macOS 调试包严格签名验证通过。
- 原生验收用 `.build-tools/device-gui.M4Pl3W1t/` 中的 v4 合成库副本，应用正常迁移至 v6。暂停后同步报告跳过 1 个副本、0 条新冲突，重启后仍暂停。恢复后继续接收，游标从 1 到 2，并显示 1 条预期的并发冲突，重复同步无新冲突。SQLite 完整性检查为 `ok`。该版本含远端功能的调试包 58.07 MiB。

## 2026-12-10 · G2 远端凭据隔离

- 接力核验发现旧实现以共同文献库 UUID 查找钥匙串项，且未核对提交的端点和账号。新版按本机副本保存凭据，并同时匹配设置文件和钥匙串记录中的完整远端配置。改地址、账号或 S3 存储参数需重新填写凭据。没有系统凭据库的桌面平台仅提供单次输入。[ADR 0010](adr/0010-remote-credentials.md)
- 内存合成凭据验证配置被更改时不复用、两个副本使用独立凭据、一处忘记不影响另一处，以及旧配置保留且旧共享凭据不会被读取。旧版真实钥匙串项保留。此次未重新写入真实钥匙串验证升级。
- `npm run build`、前端 8 项、Rust 默认及无默认 feature 各 55 项、全 feature 65 项通过，RustFmt 和全 feature 全目标 Clippy `-D warnings` 通过。全功能远端测试使用环回模拟服务。
- `CARGO_NET_OFFLINE=true APPLE_SIGNING_IDENTITY=- npm run tauri -- build --debug --bundles app --features remote-sync` 成功，调试包 58.14 MiB，通过 `codesign --verify --strict`。

## 2026-12-10 · G3 Model Hub、选区证据问答和双语翻译

- 用户暂缓账号和后续同步设计。进入 G3，新增 OpenAI-compatible、Anthropic 和 Gemini 的模型配置、默认模型、输出预算、连通性、流式输出、取消和 Token 用量。模型配置本机持久化，密钥可由用户显式保存到 macOS 钥匙串。[ADR 0012](adr/0012-model-hub.md) · [上游审计](research/G3-model-hub.md)
- 阅读器支持选择原文后运行证据问答或双语翻译。问答用本机选区核对连续引用，点击返回真实 PDF 页和选区；伪造引文拒绝采纳。翻译保留原文和目标语言选择。试用不自动读取或发送文献。[复现命令](../README.md#ai-模型)
- Rust 用真实环回服务测试三个协议、请求上限、服务报告超限、401、429、超时与取消。前端新增引用和选区范围测试。最终前端 10 项、Rust 全 feature 69 项通过；无默认 feature 55 项和默认 59 项在 Model Hub 切片通过。全 feature Clippy、Vite 生产构建、原生调试包与严格签名校验通过。当前包约 58.79 MiB。
- macOS 原生使用合成库和 `scripts/mock-ai.py` 验证保存配置、连通性、文本流、用量和中途取消。以 North Star 合成 PDF 验证选区问答显示实际引用、返回第 1 页、原文与译文显示、伪造引用拒绝。两次原生验收均用临时密钥，验证设置文件无密钥；环回服务已关闭。真实付费端点、Windows/iOS 平台和 AI 钥匙串实际写入未验收。

## 2026-12-10 · G3 获取模型与科研矩阵

- 在 Base URL 和 API 密钥下增加「获取模型」。无需先填模型 ID，请求服务商 `GET /models` 后从列表回填，也可手填。原生模拟验证返回两个候选，选择 `fixture-chat` 后回填并可保存。OpenAI-compatible、Anthropic、Gemini 各有环回模型列表测试。未向真实服务发送请求。
- PDF 选区新增结构化提取，支持自定义字段。已核对的引用与字段显式保存到 SQLite v7。科研矩阵支持筛选、切换列、回到来源页、导出当前 CSV。Rust 验证了持久化、备份恢复、选区引用核对、分列导出、拒绝覆盖与表格公式转义。
- macOS 用合成 PDF 验证结构化提取、矩阵保存、重启后仍可查看、原生 CSV 导出、从矩阵返回第 1 页。首次保存面板导航定位到错误目录，系统拒绝写入。复测展开面板核对到项目测试目录后成功，读取导出的 CSV 确认含自定义字段与页码。SQLite 完整性检查为 `ok`。环回模拟服务已关闭。
- `npm run build` 和前端 11 项测试通过，Rust 全 feature 71 项通过。全 feature Clippy、RustFmt、原生调试包与严格签名校验通过，调试包约 59.26 MiB。运行和复现见 [README](../README.md#ai-模型)。

## 2026-12-10 · G3 任务模型、累计预算与本机缓存

- 新模块 `ai/ledger.rs`（`AiLedger`）：按 UTC 月累计用量（`ai-usage.json`），发送前进程内预留「输入估算 + 最大输出」并检查预算；完整回答按请求内容 SHA-256 缓存到 `ai/cache/`。`ModelHub` 增加 `taskModels`、`monthlyTokenBudget`（旧配置文件可直接读取）。新命令 `save_ai_preferences`、`ai_usage`、`clear_ai_cache`，`run_model` 增加 `fresh` 并返回缓存、估算与本月用量。[ADR 0012](adr/0012-model-hub.md)
- 界面：「任务模型与预算」区（三项任务模型、每月预算、本机缓存条数与清除）；结果显示本月累计、缓存来源与「重新生成」；阅读器内切换选区任务时改用该任务的模型。任务到模型的选择抽成 `src/aiTasks.ts`。
- 自动化：新增 `tests/ai_ledger.rs` 5 项，均用真实环回 SSE 模拟：相同请求第二次不联网也不读密钥、改输出上限即为新请求、清除缓存；预算不足时不读密钥不连接、慢请求的预留使并发请求被拒、次月重置；未返回用量按估算计入、取消前已收到的文字计入且不缓存；任务模型持久化、校验及移除配置时清除指派。前端新增任务模型选择测试。Rust 全 feature 76 项、无默认 feature 56 项通过，前端 12 项通过，RustFmt、两种 feature 组合全目标 Clippy `-D warnings`、`npm run build` 通过；调试包 59.95 MiB，`codesign --verify --strict` 通过。
- 原生验收（`.build-tools/g3-budget-gui/`，合成库，`scripts/mock-ai.py` 外加记录请求的包装）：建立两个模拟模型配置，指定翻译任务模型、预算 100，`ai-models.json` 内容正确。试用「你好」完成（输入 8、输出 4），再次发送显示「已使用本机缓存的回答」「未计入本月用量」，本月 12/100、请求 1 次、缓存命中 1 次，模拟服务只收到 1 个请求；「重新生成」再请求一次（24）；预算改为 50 后发送新问题被拒并提示，服务请求数仍为 2，`ai-usage.json` 为输入 16、输出 8、请求 2、缓存命中 2。SQLite 完整性检查 `ok`，模拟服务已停止。
- 原生限制：ScholarFlow 的密码框获得焦点时启用 macOS 安全输入，后台自动化无法输入密钥，因此加入仅调试构建的 `SCHOLARFLOW_DEV_AI_KEY`。macOS 文本替换会吞掉 URL 末尾的「1」，自动化输入需关闭替换。后台点击「对选区使用 AI」会先清掉选区，阅读器内按任务切换模型未做原生验收，只有前端单元测试。

## 2026-12-10 · G3 整篇证据问答

- 新增 `src/pdf/retrieval.ts`：逐页文本按句切成约 700 字重叠段落（保留页码），BM25 排序（拉丁词去停用词、中日韩字二元组），在 14,000 字节预算内选至多 8 段；`documentPrompt` 生成只含问题与段落的提示；`verifyDocumentAnswer` 要求 1–3 条引文且每条都在所指段落中逐字出现，否则整条不采纳。阅读器新增「整篇文献问答」按钮（不需选区，最多 500 页，每篇文本缓存一次），对话框显示回答、已核对引文与「转到第 N 页」，并说明本次选出的段落来自哪些页。沿用问答任务模型、预算与缓存，无新依赖、无 Rust 改动。`scripts/mock-ai.py` 增加整篇模式应答。
- 自动化：新增 `tests/retrieval.test.mjs` 4 项（分词、分段与页码、检索排序与预算、引文核对含伪造/错段/额外字段/空引文）。前端 16 项通过，`npm run build`、调试包 59.95 MiB 与严格签名校验通过。Rust 未改动，沿用上轮 76 项结果。
- 原生验收（`.build-tools/g3-budget-gui/`，North Star 两页合成 PDF，环回模拟服务）：问「What does the attachment preview」时本机只选出第 2 页 1 段；上轮的 50 Token 预算使发送被拒并提示，服务未收到请求。移除预算后回答显示第 2 页的已核对引文，点「转到第 2 页」关闭对话框并翻到第 2 页。以 `/unverified` 提问时模型返回伪造引文，界面提示「引文未能在所引段落中逐字核对，回答未采纳」。服务共收到 2 个请求。模拟服务已停止。
- 原生中发现并修正：整篇模式误显示试用提示；预算拒绝时「已发送 N 个段落」措辞不准，改为「本机检索选出 N 个相关段落」。修正后只做了源码、类型检查与构建，未重新原生查看。窗口较矮时对话框底部在后台自动化下无法滚动，需用「窗口 > 填充」放大后操作。

## 2026-12-10 · G3 整篇结构化提取

- Rust：schema v8（`schema_v8.sql`）为 `ai_matrix_entries` 加可空 `evidence_json`。`MatrixDraft.evidence` 逐字段携带页码、段落原文和引文，保存时逐条核对（引文须在该段落中、字段须属于提取结果、不可重复、页码须大于 0）。`MatrixEntry.evidence` 读出，CSV 在有证据时追加「字段证据」列（只含导出的字段）。
- 前端：`rankForExtraction`（保留开头段落，按字段名加英文提示词检索）、`documentExtractionPrompt`、`verifyDocumentExtraction`。阅读器按钮改名「整篇文献 AI」，对话框可在证据问答与结构化提取间切换，提取结果按字段显示引文和「转到第 N 页」，可保存到矩阵。矩阵单元格显示字段来源页按钮（悬停显示引文）。`scripts/mock-ai.py` 增加整篇提取应答。
- 自动化：新增 Rust 测试 `whole_document_extractions_keep_verified_evidence_per_field`（伪造引文、未知字段、重复字段、页码 0 均被拒，重启后证据保留，CSV 只含所选字段证据）和前端检索/核对测试 1 项。前端 17 项、Rust 全 feature 77 项、无默认 feature 57 项通过；Clippy `-D warnings`、rustfmt 检查、`npm run build`、调试包 60.06 MiB 与严格签名校验通过。
- 环境：本轮 Xcode 27.2 许可未同意，`cc` 报错导致无默认 feature 测试和打包失败。改为在命令中设置 `DEVELOPER_DIR=/Library/Developer/CommandLineTools` 后通过，未修改系统配置。
- 原生验收（`.build-tools/g3-budget-gui/`，库从 v7 迁移到 v8）：整篇任务切到结构化提取，默认字段下本机选出第 1、2 页 2 段，模拟服务返回「研究问题」「创新」两个字段，分别附第 2、1 页的已核对引文。保存到科研矩阵后数据库中 `evidence_json` 正确；矩阵行显示两个字段的来源页按钮，在阅读器停在第 2 页时点「创新」的「第 1 页」翻到第 1 页。服务收到 1 个请求，库完整性检查 ok，模拟服务已停止。
- 原生后修正：提取模式下段落提示误写「这些段落和问题」，改为「这些段落和提取字段」，仅经类型检查、测试与构建，未重新原生查看。整篇提取的伪造引文拒绝只在自动化测试中验证。

## 2026-12-10 · G3 多篇批量提取

- 前端：`src/pdf/retrieval.ts` 新增 `extractOne`（检索→一次请求→逐字段核对→保存，返回 saved/unverified/empty/failed）、`extractAll`（串行、可停止）和 `outcomeText`。新增 `src/pdf/pageText.ts`，阅读器与批量共用全文读取（500 页上限，后台打开 PDF 后关闭，加密 PDF 提示跳过）。新增 `src/BatchExtractPanel.tsx`：列出带 PDF 的文献、全选、字段输入、显示所用模型、逐篇状态、停止，完成后刷新矩阵；运行中矩阵对话框不可关闭。`scripts/mock-ai.py` 对含「Tidal」的段落返回伪造引文。无 Rust 改动。
- 自动化：新增 `tests/batch-extract.test.mjs` 2 项（保存/拒绝/无文字/失败消息；串行执行且停止后不再继续）。前端 19 项通过，类型检查、`npm run build`、调试包 60.06 MiB 与严格签名校验通过。Rust 未改动，沿用 77/57 项结果。
- 原生验收（`.build-tools/g3-budget-gui/`）：通过「导入 PDF」原生文件面板导入 Reading Outline 与 Tidal Notes，库中共 3 篇。矩阵「批量提取」全选 3 篇运行：Tidal Notes 显示「引文未通过核对，未保存」，Reading Outline 和 North Star 各「已保存 2 个字段」，汇总「已完成 3/3 篇，保存 2 篇」，矩阵自动刷新出新行及各字段来源页。模拟服务只收到 2 个请求：North Star 的提示与上一轮相同，命中本机缓存未联网。数据库新增 2 行且各含 2 条字段证据，完整性检查 ok，模拟服务已停止。
- 原生中发现并修正：全局表单样式把复选框拉宽、标题居中，改为批量面板内的复选框保持原尺寸、标题左对齐，重建后原生确认。
- 未覆盖：「停止」按钮只在自动化测试中验证（模拟服务过快，原生无法在中途点到）；同一篇重复批量会新增一行，不去重。

## 2026-12-10 · G3 整篇提取去重与缓存重试

- Rust：`save_matrix_entry` 返回 `SaveOutcome`（created/updated）。带逐字段证据的整篇提取在同一事务中合并进该 PDF 的已有整篇行：重新提取的字段替换值与证据，其余字段保留，更早的重复整篇行并入后删除；合并后超过 64 个字段则拒绝。选区提取照旧新增。无 schema 变更。
- 前端：批量与阅读器显示「已更新 N 个字段」或「已更新科研矩阵中此文献的整篇提取记录」。`extractOne` 在缓存回答未通过核对时以 `fresh` 不走缓存重试一次，未缓存的被拒回答不重试。批量汇总改为「写入矩阵 N 篇」。
- 自动化：新增 Rust 测试 `repeated_whole_document_extractions_update_one_row_per_pdf`（字段合并、旧重复行折叠、选区行保留、证据顺序），前端新增缓存重试 1 项并更新已有用例。前端 20 项、Rust 全 feature 78 项、无默认 feature 58 项通过；Clippy `-D warnings`、rustfmt、`npm run build`、调试包 60.21 MiB 与严格签名校验通过。
- 原生验收（`.build-tools/g3-budget-gui/`）：库中原有 North Star 两行重复与 Reading Outline 一行。批量全选三篇：Tidal Notes 被拒，另外两篇显示「已更新 2 个字段」，矩阵变为每个 PDF 一行（数据库 2 行，各 2 条证据）。三篇均命中缓存，服务未收到请求，也说明 Tidal 的被拒回答被缓存。加入重试后重建，单独批量 Tidal Notes：服务收到 1 个请求（不走缓存的重试），模拟服务仍伪造引文，结果照旧拒绝且未写入。完整性检查 ok，模拟服务已停止。
- 未覆盖：「写入矩阵 N 篇」文案在原生中已见；阅读器单篇保存时的「已更新」提示只经类型检查，未原生查看。

## 2026-12-10 · G3 界面补验收

- 方式：调试包 + `.build-tools/g3-budget-gui/` 合成库 + 环回模拟服务。另用临时包装脚本记录每个请求的模型 ID（仅在本机草稿目录，未入库）。整篇对话框部分用后台自动化；需要真实文字选区和对话框滚动的步骤经用户批准的前台全屏控制完成，完成后已交还屏幕。
- 整篇问答：对话框不再出现「测试会向上方服务发送…」试用提示；问答结果显示「本机检索选出 1 个相关段落，来自第 2 页；请求只包含这些段落和问题。」，模拟服务记录该请求使用默认模型 `fixture-long`。
- 整篇提取：显示「本机检索选出 2 个相关段落，来自第 1、2 页；请求只包含这些段落和提取字段。」。North Star 已有整篇记录，点「保存到科研矩阵」后显示「已更新科研矩阵中此文献的整篇提取记录：重新提取的字段已替换，其余字段保留。」，矩阵仍为每个 PDF 一行。
- 选区 AI 按任务切换模型：拖选第 1 页文字后打开「对选区使用 AI」，「证据问答」显示「此任务使用「Mock 翻译」」；切到「双语翻译」显示「此任务使用指定模型「Mock 通用」」，翻译请求在模拟服务中记录为 `fixture-chat`；切回「证据问答」恢复「Mock 翻译」。
- 验收中发现并修正：整篇对话框从问答切到提取时，上一次问答的回答与段落提示仍留在界面，并误显示为「提取字段」。新增 `clearResults` 统一清空各模式结果，切换任务与发起请求共用。重建后原生确认：问答得到回答后切到提取，旧回答消失，只剩提取字段与按钮。前端 20 项、类型检查、构建、调试包 60.21 MiB 与签名校验通过。
- 自动化经验：后台自动化无法滚动过高的对话框，可先点输入框再用 Tab 让焦点把下方按钮滚入视野；窗口过小时「窗口 > 填充」可能把窗口还原成小尺寸，需重新截图确认。

## 2026-12-10 · G2 账号与云同步接口预留

- 用户计划自建 MySQL/MariaDB 服务器做登录和云同步，PDF 存服务器磁盘或对象存储。新增建表脚本 `server/mysql/001_init.sql`（11 张表）、接口约定 `docs/api/account-sync-v1.md`、[ADR 0013](adr/0013-account-sync-interface.md) 和[调研记录](research/G2-account-server.md)（syncstorage-rs MPL-2.0 读了全部 6 个 MySQL 迁移；Atuin MIT 读了用户处理与模型代码，迁移目录取不到）。
- 客户端：可选 feature `account-sync`，`AccountClient` 与实现 `MetadataTransport` 的 `AccountTransport`；新增 `Library::replica_id()`。无新依赖，无界面。
- 结果（编译与自动测试）：rustfmt 通过；Clippy `-D warnings` 在全 feature 与 `--no-default-features --features account-sync` 下均无警告；Rust 全 feature 82 项、无默认 feature 58 项通过；`account_sync` 4 项环回模拟测试通过。
- 限制：本机无 MySQL/MariaDB/Docker，SQL 只经人工审阅，未执行；未对真实服务器测试；此改动无界面，未做原生 GUI 验收。Xcode 27.2 与 iOS SDK 27.2 已可用，`cc` 正常。

## 2026-12-10 · iOS 模拟器首个构建

- 环境：Xcode 27.2、iOS SDK 27.2。项目工具链补装官方 `rust-std` 1.96.0 的 `aarch64-apple-ios` 与 `aarch64-apple-ios-sim`（按固定清单 SHA-256 核对）。XcodeGen 2.49.0（MIT，按 GitHub 资产摘要核对）放在 `.build-tools/ios-tools/`。Tauri CLI 2.13 的 `ios init` 会在缺少 xcodegen、CocoaPods、libimobiledevice 时自动 `brew install`；为避免全局安装，`.build-tools/ios-tools/bin` 放了拒绝执行的 `brew` 和 `pod`、`idevicesyslog` 占位脚本（本项目不声明 Pod，不读真机日志）。
- 命令：`PATH="$PWD/.build-tools/ios-tools/bin:$PWD/.build-tools/toolchain/bin:$PATH" CARGO_HOME="$PWD/.build-tools/cargo" npx tauri ios init --ci --skip-targets-install`，再 `CARGO_NET_OFFLINE=true npx tauri ios build --debug --target aarch64-sim --ci`。iOS 专用 crate 需先 `cargo fetch --locked --target aarch64-apple-ios-sim`（锁文件未变）。
- 结果（原生模拟器）：iPhone 17 / iOS 27.2 上应用启动为离线空库，无需账号；「导入 PDF」打开系统文件选择器，导入合成样例后书目与按哈希命名的 PDF 副本存入应用沙盒 `Library/Application Support/org.scholarflow.desktop`，详情页在窄屏正常排版。
- 未完成：附件行的「打开」箭头点击无反应，未进入阅读器；iPad 布局、真机签名构建均未验收。此后因磁盘满，按用户要求删除了 `src-tauri/target`（23 GB）、iOS 构建目录、全部模拟器设备与 iOS 27.2 模拟器镜像（7.7 GB）和 Xcode DerivedData；用户自行卸载 Xcode.app。恢复 iOS 工作需重装 Xcode 与模拟器镜像，macOS 构建改回使用 Command Line Tools。

## 2026-12-10 · 可选登录界面（G2 客户端）

- 新增：侧栏底部账号入口（未登录显示「登录是可选的」）和「账号与云同步」对话框，可登录或注册（确认密码）、填写本设备名称、可选「在钥匙串中记住登录」；登录后可立即同步、退出登录、查看已登录设备，撤销其他设备需二次确认。被撤销或令牌失效时回到登录表单并说明原因。Rust 命令 `account_status/sign_in/sign_out/devices/revoke_device/sync` 在 `src-tauri/src/desktop/account.rs`，`account.json` 与钥匙串令牌逻辑在 `src-tauri/src/account_session.rs`（2 项单测）。`account-sync` 改为默认 feature；未新增依赖。决定见 ADR 0014。
- 检查：rustfmt、Clippy（全 feature，`-D warnings`）通过；Rust 全 feature 84 项、无默认 feature 58 项、前端 20 项通过；`tsc` 与 Vite 构建通过；debug 应用打包成功（Command Line Tools，`DEVELOPER_DIR=/Library/Developer/CommandLineTools`）。
- 原生验收（macOS debug 包 + `scripts/mock-account.py`，仅 127.0.0.1，合成账号与 debug-only `SCHOLARFLOW_DEV_ACCOUNT_PASSWORD`，隔离文献库在 scratchpad）：注册并登录、侧栏状态切换；立即同步（空库登记文献库；新建收藏夹后发送 1 个同步包）；访问令牌 30 秒过期后自动刷新；设备列表、撤销其他设备（含确认/取消）；勾选「记住」后退出并重启应用仍为登录状态（日志可见刷新），`account.json` 不含密码或令牌；本机被其他设备撤销后同步，回到登录表单并显示原因，钥匙串条目被删除、`remembered` 变为 false。
- 发现并修复：撤销设备原来单击即执行且不可撤销，改为二次确认；被动退出时表单原来不说明原因，现显示提示。
- 未验收：手动「退出登录」按钮（只有单测覆盖 `sign_out`）、注册时密码不一致提示、真实服务器、Windows/iOS。后台自动化在地址栏打字偶有丢字符，属测试工具问题，重新输入即可。模拟服务器撤销设备时直接删除其会话，所以被撤销时提示为「登录已失效」，而不是「设备已被撤销」。

## 2026-12-11 · macOS 本地试用与自建同步设置

本轮验收顺序：

1. 以合成样本复核本机导入、搜索、PDF 阅读与批注、重启、备份恢复。
2. 复用现有账号入口、地址验证与模拟服务器，增加独立的服务地址保存和只读版本探测。验证离线保存、重启读取、清除地址、错误协议和认证信息隔离。
3. 构建 Apple Silicon 本机试用 `.dmg`，校验镜像与应用签名，从镜像安装至隔离目录验证首次启动和核心工作流。

- 设置已接通。服务地址保存到本机 `sync-server.json`，可离线写入或清除。旧账号可回填地址。改址不会将现有会话的令牌发到新服务。测试连接发送无凭据的 `GET /api/v1/status`，5 秒超时、4 KiB 响应上限、校验服务类型及 v1 协议。MySQL 与附件存储配置归服务端，无新增依赖。
- 自动化通过 `npm test` 20 项、Rust `--all-features` 86 项、基线 `--no-default-features` 58 项、TypeScript/Vite 构建、rustfmt 和全目标全 feature Clippy `-D warnings`。全 feature 测试经本机环回授权运行，数据与凭据为合成值。
- 使用 `CI=true CARGO_NET_OFFLINE=true APPLE_SIGNING_IDENTITY=- npm run tauri -- build --debug --ci --bundles app,dmg` 成功构建 `src-tauri/target/debug/bundle/dmg/ScholarFlow_0.1.0_aarch64.dmg`（14.26 MiB）。`hdiutil verify` 验证通过。只读挂载，确认镜像包含应用和指向 `/Applications` 的安装链接，复制到 `.build-tools/macos-dmg-qa.M0wRgpUT/installed/`，严格签名校验通过。
- 对复制出的应用进行了原生首启、PDF 导入与标题搜索、第 2 页高亮和笔记、备份 1 篇和 1 份 PDF、恢复成独立副本及重启验收。重启后确认当前打开恢复副本，并保留第 2 页与笔记。设置验收包含模拟服务连通、只收到一次 `GET /api/v1/status`、独立保存地址、重启回填、停止服务后的连接失败提示和离线清除。测试实例与模拟服务已关闭。
- 安装镜像用于本机试用，采用 ad-hoc 签名，未做 Developer ID 签名与公证。真实服务器、账号方案和其他平台继续暂缓。

## 2026-12-11 · 阅笺 0.1.1 阅读与外观

- 用隔离库复现 0.1.0：双击书目仍停留在列表，点击附件文件名可在内置阅读器渲染同一份普通 PDF。未读取用户报告中的论文。
- 新版让书目双击及回车打开第一份本机 PDF，详情显示「阅读 PDF」，单份导入或去重提示可打开对应附件。尚未下载的附件禁用打开与导出。有密码时可在本机解锁，坏文件显示出错原因并提供重试和系统阅读器入口。
- 应用暂定名为「阅笺」，更新窗口标题、侧栏、Dock 图标和青绿色交互色。图标通过 [CoreGraphics 源文件](../scripts/make-macos-icon.swift) 绘制，应用标识 `org.scholarflow.desktop` 保留，SQLite 和服务器协议无变更。
- `npm test` 21 项、Rust `--all-features` 86 项、TypeScript/Vite 和本机打包通过。按 [README](../README.md) 构建 `src-tauri/target/debug/bundle/dmg/阅笺_0.1.1_aarch64.dmg`（14.69 MiB）。`hdiutil verify` 和 `codesign --verify --strict` 通过。校验已安装应用的包标识与 0.1.0 相同，版本和图标与 0.1.1 源文件一致。
- 从镜像复制应用到 `.build-tools/yuejian-dmg-qa.FaIoOli4/installed/`。用旧版测试库副本启动，验证旧书目可见，双击、回车及详情入口均打开普通 PDF。用 CoreGraphics 加密合成 PDF 验收导入提示、密码错误反馈与正确密码渲染。用截断合成文件验收失败原因和重试。已关闭测试应用。系统阅读器入口可触发交接，未确认外部窗口。试用包尚未公证。

## 2026-12-11 · 阅笺 0.1.2 图标更新

- 使用 [CoreGraphics 绘图脚本](../scripts/make-macos-icon.swift) 绘制双页标记。用淡紫底、靛蓝与紫蓝页片，并留出中缝用于小尺寸识别。目视检查 16 和 32 像素预览。`tauri icon` 生成 macOS 资源，侧栏 PNG 从同一源图导出。
- `npm test` 通过 21 项。TypeScript/Vite 构建、Apple Silicon 本机打包、`hdiutil verify` 和 `codesign --verify --strict` 通过。只读挂载 `阅笺_0.1.2_aarch64.dmg`，核对安装副本引用的新 `.icns`、版本号和原应用标识。启动独立空库并目视确认侧栏使用新图标。试用包采用 ad-hoc 签名。


## 2026-12-11 · 阅笺 macOS 界面重设计

- 视觉体系与主题：围绕「阅笺」靛蓝紫双页图标重新设计「Scholarly Ink & Vellum」浅/深色系统（浅色采用暖白底 `#FBFBFD` 与靛蓝强调色 `#4349D0`，深色采用午夜石板 `#11131A` 与柔和靛紫 `#7C83FF`），统一 macOS 原生字体层级、等宽数字、细描边与弹窗毛玻璃遮罩。
- 文献库与导入即读体验（`src/App.tsx`、`src/Sidebar.tsx`、`src/LibraryList.tsx`、`src/ItemDetails.tsx`、`src/styles.css`）：
  - 侧栏支持桌面端收起/展开（`⌘\` 或顶栏按钮），底部固定「设置」入口与外观快捷切换。
  - 顶栏搜索支持一键清除与 `Esc` 清空；列表区在搜索时显示筛选胶囊，压缩标题留白以提升文献展示密度。
  - 列表行支持长标题双行截断与完整悬停提示，悬停/选中时提供一键「阅读」按钮，同时保留双击与回车直接打开内置 PDF 阅读器。
  - 右侧详情面板在标题下方置顶主操作「阅读 PDF」（无附件时为「添加 PDF 附件」，待下载时禁用提示），不再需要滚动到底部寻找入口；导入单份或去重 PDF 后底部提示改为带主按钮「立即阅读」及双击/回车提示。
- PDF 阅读器（`src/ReadingTabs.tsx`、`src/pdf/PdfReader.tsx`、`src/pdf/reader.css`）：
  - 重构为分段式 macOS 工具栏，标注「目录」「查找」「批注（含数量角标）」「整篇 AI」「选区 AI」等清晰入口；新增 `←`/`→` 翻页及 `⌘+`/`⌘-`/`⌘0` 缩放快捷键。
  - 重做受密码保护 PDF 的解锁卡片与损坏文件错误恢复卡片，优化阅读桌面底色与纸页投影。
- 设置页与二级对话框（`src/AccountDialog.tsx`、`src/Dialog.tsx`、`src/ZoteroMigration.tsx` 及全部现有弹窗）：
  - 将「设置」升级为左侧分栏的 macOS 偏好设置弹窗，涵盖「自建同步服务」（保留地址保存、连接测试、登录/注册、手动同步与设备撤销）、「外观与快捷键」与「关于阅笺」。
  - 升级通用 `<dialog>` 为弹性滚动布局，使 AI 模型、科研矩阵、备份恢复、元数据同步与 Zotero 迁移在窄窗口（最小 `680×540`）下不裁切底部操作。
- 自动化测试与打包验证：
  - `npm test`：21 项前端测试全部通过。
  - `npm run build`：`tsc --noEmit` 与 Vite 生产构建通过。
  - `cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --no-default-features`：58 项 Rust 基线测试全部通过。
  - Apple Silicon 试用包：`CI=true CARGO_NET_OFFLINE=true APPLE_SIGNING_IDENTITY=- npm run tauri -- build --debug --ci --bundles app,dmg` 成功生成 `阅笺.app`（47.62 MiB）与 `阅笺_0.1.2_aarch64.dmg`（14.55 MiB）；`codesign --verify --strict` 通过，`CFBundleIdentifier` 保持 `org.scholarflow.desktop`，`hdiutil verify` 校验通过。
  - 原生启动验证：使用隔离空库 `.build-tools/qa-redesign-e2e` 启动新版 `阅笺.app`，确认 SQLite v8 初始化成功且 `PRAGMA integrity_check` 返回 `ok`。
- 原生截图与目测核验：在开启 macOS 屏幕录制权限后，使用 `screencapture -l <wid>` 截取了新版原生 `阅笺.app` 窗口：
  - 空库启动状态（`01-empty.png`）：确认侧栏「文献库 / 收藏夹 / 标签 / 工作台 / 设置」、顶栏搜索与导入按钮、空状态引导（含 `⌘ O` 与 `⏎` 提示）和右侧详情空态排版对齐无裁切。
  - 隔离合成库（`.build-tools/qa-redesign-populated/lib`，含 3 篇合成 PDF，并将第 1 篇改为超长标题 + 作者/年份/期刊/星标，`02-library-populated.png`）：确认长标题双行截断、星标、`1 PDF` 标签与排序控件在 1260×820 窗口下排版清晰无重叠。
- 未验证项与环境限制：
  - 终端 `osascript` 无 macOS 辅助功能（Accessibility）按键发送权限（错误 1002），因此未能通过脚本自动完成「导入 → 搜索 → 打开 → 高亮和笔记 → 重开确认保留」的人机交互点击流与阅读器/设置页/窄窗口自动截屏。新版应用已用合成库启动在桌面供直接体验复核；试用 DMG 采用本机 ad-hoc 签名，未公证。


## 2026-12-11 · 阅笺 macOS 轻量级 Apple 原生质感精修

- 窗口与空间架构（零新增前端依赖）：
  - 在 `src-tauri/tauri.conf.json` 启用 macOS `titleBarStyle: "Overlay"`、`hiddenTitle: true`、`trafficLightPosition: { x: 18, y: 22 }` 与 `acceptFirstMouse: true`，并在 `capabilities` 仅最小化开放 `core:window:allow-start-dragging` 与 `core:window:allow-toggle-maximize`；侧栏顶部、主工具栏及阅读标签栏均加入 `data-tauri-drag-region`，侧栏收起或窄窗口时自动为红黄绿窗口控制点留出左侧安全区。
  - 采用 macOS Sequoia 风格「外层珠光侧栏（`#EEF0F5` / 深色 `#111217`）+ 内嵌悬浮圆角主画布（`border-radius: 12px` + `0.5px` 细高光边与柔和投影）」架构。
  - 支持侧栏收起/展开（`⌘\`）与右侧详情检查器收起/展开（`⌘I`），桌面宽屏载入非空库时自动选中首篇文献并展开书目与「阅读 PDF」入口。
- 克制而精致的视觉细节：
  - 列表行使用纯 CSS 绘制的微缩论文单行本页片（带模拟排印线与 `PDF` / `PDF×N` 标记），去除冗余胶囊堆砌；悬停或选中时浮现「阅读」胶囊按钮，同时保留双击与回车直达 PDF。
  - 空库欢迎态采用双层微倾悬浮纸页插画（纯 CSS，零位图/重组件开销），右侧未选态改为极简细横线提示，消除左右双大图标重复感。
  - 右侧详情页采用 macOS 分组内嵌圆角卡片（`0.5px` 分割线）承载书目元数据与摘要；「设置」外观页采用微缩 macOS 浅色/深色/自动分屏窗口预览卡。
  - 生产包体保持极度轻量：CSS gzip 后仅 `10.56 kB`，主业务 JS gzip 后 `112.06 kB`。
- 验证与截图：
  - `npm test`（21 项）、`npm run build`、`codesign --verify --strict` 与 `hdiutil verify`（`阅笺_0.1.2_aarch64.dmg`，14.56 MiB）全部通过。
  - 原生 `screencapture -l` 实拍核验空库首启态（`apple-01-empty.png`）与 3 篇合成文献库（含长标题、收藏夹、标签、星标及自动选中的右侧分组卡片详情，`apple-02-library.png`），红黄绿交通灯与内嵌画布对齐自然、无裁切。

## 2026-12-11 · 阅笺 0.1.3 阅读器体验优化

- 旧版只挂载当前页，缩放参数变更时先隐藏画布。改为连续滚动并渲染可见页与相邻页。缩放时保持页内阅读锚点，统一变换旧画布、文字层和批注层，待新画面完成后替换。保留新版界面、现有 PDF 后端与阅读进度格式。
- 修正全文查找的名称、页码框提交后的键盘焦点，以及连续模式下批注与选区 AI 的所属页。阅读页码与缩放值按顺序持久化。
- 前端 `npm test` 通过 24 项，包含混合页尺寸、可见范围与缩放锚点。TypeScript/Vite 构建和 macOS 试用打包通过，构建命令见 [README](../README.md)。原生测试使用 18 页横竖混排的合成样本，覆盖滚动跨页、连续放大缩小、全文查找、第 12 页高亮和笔记、重开恢复第 16 页、批注反向跳回第 12 页。
- 最终试用镜像 `阅笺_0.1.3_aarch64.dmg` 通过 `hdiutil verify` 与应用严格签名校验。安装副本复核回车提交页码后焦点回到 PDF，滚轮从第 12 页滚至第 14 页，连续缩放仍显示第 14 页，批注可跳回第 12 页。沿用本机 ad-hoc 签名。原生验收使用合成样本。

## 2026-12-11 · 阅笺 0.1.4 续读与阅读标签修复

- 阅读进度写入 SQLite schema v9 的可空 `position_json`，保存归一化页内位置。旧 v8 行的页码、缩放、批注继续可读。连续滚动时合并进度写入，切换标签时提交剩余更新。定位到新页时清除旧页的坐标。同一 PDF 打开期间，全文查找可重用已读的页面文字，缓存上限为 256 页和 512 Ki 个 UTF-16 代码单元。
- 列表和活动阅读标签在同一状态更新。删除书目时一次关闭所有对应附件标签，移除单份附件时关闭它对应的标签。
- `npm test` 通过 26 项，Rust 全 feature 通过 87 项。Rust 格式检查、Clippy `-D warnings`、TypeScript/Vite 构建、试用打包、应用签名和 `hdiutil verify` 通过。Rust 回归覆盖 v8 升级、页内位置重启保留、无效坐标拒绝及备份恢复保留页内坐标。
- 从 `阅笺_0.1.4_aarch64.dmg` 复制应用到 `.build-tools/reading-position-qa.ARxNgDo6/installed/`。只使用合成旧库副本。SQLite v8 升到 v9 且 `integrity_check` 为 `ok`。18 页样本在 231% 的第 12 页中段切换标签并退出重启，画面回到同一段。72 页样本查看了旋转页和纯图像页，全文查找定位到第 67 页。原生测试中删除双附件书目后两个标签均消失，无关文献标签仍在，随后单独移除该文献的附件也关闭其标签而保留书目。
- 验收使用合成样本。全文查找按页定位。升级到 v9 的库需要 0.1.4 或更新版本，回退使用升级前备份。试用包为本机 ad-hoc 签名。

## 2026-12-11 · 阅笺 0.1.5 全文查找与标签上下文

- 每处命中各有结果与摘要。同页可前后跳转，跨行命中分别绘制高亮。点击结果以页码和页内命中序号定位，适宽与缩放继续复用阅读锚点。原生初测发现界面语言影响文字层的字宽，已在 PDF.js 适配器中使用 PDF 文本流自身的语言。修正前后的 WebKit 测量见[上游核验](research/G1b-reader.md#2026-12-11--逐处查找与标签切换)。
- 每个打开标签在内存保存侧栏类型、查找词、最多 1,000 处命中、当前项及扫描进度。切换标签释放非活动 PDF 的 worker 与画布。切回时恢复侧栏与结果，扫描未完成时从最近提交的页继续。关闭标签会清理暂存状态，SQLite 仍负责记录阅读位置，格式为 schema v9。
- `npm test` 通过 27 项。TypeScript/Vite 生产构建通过。使用项目内 Rust 执行 `cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --all-features`，87 项通过，环回用例仅监听 127.0.0.1。使用项目内 `rustfmt --check --edition 2021 src-tauri/src/lib.rs src-tauri/src/main.rs`，格式检查通过。
- 用 [README](../README.md#启动) 的命令构建 `阅笺_0.1.5_aarch64.dmg`（14.58 MiB）。通过 `hdiutil verify` 与安装副本的 `codesign --verify --strict`。安装镜像 SHA-256 为 `25fe54106466fb4b713129fc350ca455880a7065ab3017a3de9cce4bb56831ca`。
- macOS Apple Silicon 原生验收使用 `.build-tools/find-reader.aHp1k5xK/` 的隔离库与合成 PDF。可运行其中的 `make-search-fixture.py` 复现查找样本。搜索 `Needle Target` 后显示三处，其中两处在第一页。选第二处滚到页内下半段，截图确认两行各自覆盖对应词；前后按钮在第二、第三处间跨页跳转。切到另一篇打开目录再切回，首篇保留搜索词、结果、2/3 命中和页内位置，第二篇再次打开时保留目录。最终一轮使用镜像安装副本的独立应用标识跑交互测试，镜像原应用标识与签名另行核验。
- 实际验收覆盖合成文本 PDF。之后补充双栏、混合字体与长文档搜索回归。扫描件需要已有文字层才能查找。本机试用包采用 ad-hoc 签名，尚未进行 Apple 公证。

## 2026-12-11 · 阅笺 0.1.6 macOS 阅读回归与论文助手

- `python3 scripts/make-reader-regression.py .build-tools/qa-fixtures` 生成原创的双栏混合字体样本和 120 页长文档。长样本含 Helvetica、Helvetica-Bold、Times-Italic、不同页盒及旋转页。四页样本的第三页同时有正文和参考文献，第四页为参考文献续页。
- 0.1.5 基线与 0.1.6 原生验收均复现长 PDF 连续滚动、旋转页缩放和全文查找。基线从双栏的栏间空白起拖会让 WebKit 按文本层顺序选进另一栏，产生跨栏误批注。新版只允许从文档文字节点开始选择。页 1 滚至页 4、第 66 页连续放大仍留在第 66 页、搜索第 113 页两处命中并定位右栏。新版从空白起拖未启用高亮，右栏斜体可单独高亮。保存笔记后从第 120 页回跳第 113 页，重启最终安装副本后仍恢复读页与笔记。
- 阅读器右侧默认打开论文助手，可收起、继续同一标签内对话、点击已核对的证据跳回原文。复用本地检索和现有模型预算、取消及缓存机制。使用本机模拟服务验证首轮问答、中文追问、收起再打开仍保留对话。最终安装副本复验从单译文打开证据时切到双语视图以显示原文。主界面和原生菜单标签改为中文；模型、文件格式、系统控件和文献原始内容按原有标识展示。
- 文献行右键打开单译文或双语对照。译文按当前页分批请求，保留页盒、栏位置和原有图形。原生截图验证双栏在两份视图中位置对应，第 3 页只有参考文献前的行被翻译，第 4 页显示「这页保留原文」。合成服务若收到参考文献条目会返回失败，已通过整套四页样本场景。使用真实模型的翻译质量、复杂背景和分段公式等尚未验收。该版保留不能安全覆盖的原文，尚未实现通用 PDF 重排及译文文件导出。
- `npm test` 通过 29 项，TypeScript/Vite 生产构建通过。项目内 `rustfmt --check --edition 2021 src-tauri/src/lib.rs src-tauri/src/main.rs` 通过，`cargo test --offline --locked --manifest-path src-tauri/Cargo.toml --all-features` 通过 87 项。原生测试只使用项目内隔离库、合成附件与环回模型服务，服务已停止。
- 按 [README](../README.md#启动) 构建 `阅笺_0.1.6_aarch64.dmg`。`hdiutil verify`、只读挂载与原始安装副本的 `codesign --verify --strict` 通过。最终镜像 SHA-256 为 `2f2042c7f27fc8fd57386a421a22bf4f304f4926b4bc127827e16f6a67b02cce`。原生验收副本使用独立应用标识以便区分。试用包为本机 ad-hoc 签名。
- 后续优先验证真实论文的排版保真和引用保护，补足中文问题检索英文段落的首轮命中率。技术取舍见[上游调研](research/G3-reader-translation.md)和[阅读器 ADR](adr/0002-reader-and-search.md)。

## 2026-12-11 · macOS 中英检索和复杂版式翻译

- 纯中文问题可先经已配置问答模型生成英文检索词，只提交问题与必要的上一问。扩词仍使用现有缓存、用量预算和取消机制，模型失败时保留本机术语映射和原词检索。最终模型回答仅接收排序后的证据段落，引用继续逐字核对。
- 翻译分组使用 PDF 文字几何，可合并同一行连续的混字体正文，分开处理表格单元格。网格、数字、单位、模型缩写与公式保持原样，彩色表头的底色来自原画布。发现公式、相邻文字重叠、穿行线条、数字不符或译文放不下时保留原文。参考文献按位置与内容流双重筛选，保护分段标题、顺序异常的条目和后续页。
- 生成 [本机合成样本](../README.md#阅读与书目交换)，另测试 Zhou 等 26 页公开论文。原生调试窗口用纯中文问「平均位移误差衡量的是什么？」时，模拟服务核对第 17 页英文证据排名第一，页码链接实际回到第 17 页。最新版本目视核对该页的公式 (16)–(18)、表 2 网格、模型简称和数值。公开论文第 24 页参考文献区域保留原文，第 25、26 页均显示「这页保留原文」。合成样本目视核对混字体正文、希腊变量和带底色表头。使用本机模拟模型，本轮验收判断检索、版式与保护逻辑，尚未测真实模型译文质量。
- `npm test` 通过 32 项，`npm run build` 随 Tauri 调试构建通过。以项目内工具链执行 `CI=true CARGO_NET_OFFLINE=true npm run tauri -- build --debug --ci --no-bundle` 生成调试可执行文件，用该二进制在独立 macOS 应用副本复测。本轮未生成 DMG。测试数据目录为 `.build-tools/complex-reader.18gmXzTV/`，环回模型服务已结束。
- 公开验收 PDF 的 SHA-256 为 `21b39e8a550cb23f63b32390afa6fadfd3a1f4395007483ab8944130dd272ab4`。署名、许可证与实现取舍见[调研记录](research/G3-reader-translation.md#2026-12-11--中英检索和复杂版式复核)。后续验收重点是更多期刊模板与真实译文长度。

## 2026-12-11 · 阅笺 0.1.7 本机发布构建

- 应用、Rust 包和前端包版本统一为 0.1.7。使用项目已有 Node、Rust 和 Xcode Command Line Tools 在 Apple Silicon Mac 构建优化版，版本和应用标识分别验证为 0.1.7 与 `org.scholarflow.desktop`。
- `npm test` 通过 32 项，`cargo test --offline --locked --all-features --manifest-path src-tauri/Cargo.toml` 通过 87 项。Rust 格式检查、TypeScript/Vite 和原生应用构建通过。生产应用未在个人文献库中启动，阅读工作流的原生验收见前一节。
- 按 [README](../README.md#启动) 构建 `阅笺.app`，经 `codesign --verify --strict` 核验并制成本机 ZIP，ZIP 完整性检查通过。使用 ad-hoc 本机签名，生成物为 arm64 应用包。
- 公开源码快照以白名单整理，包含代码、锁文件、原创测试样本和项目技术文档。开发缓存、个人文献、模型配置、凭据、私用交接文档及应用构建产物不在快照内。
