# 阅笺（ScholarFlow）

阅笺是用 Rust 重写的现代化 Zotero 式文献管理器，面向桌面与移动设备。文献管理采用本地优先设计，支持离线导入、搜索、PDF 阅读与批注、书目交换和 Zotero 文献库迁移，也支持论文问答与保留原版式的翻译。

当前版本为 [0.1.7](docs/releases/0.1.7.md)。Rust 与 SQLite 管理本地文献，Tauri 2、React 和 TypeScript 提供桌面与移动端的共用基础。

## 平台状态

- **macOS** 已在 Apple Silicon 上完成构建和原生验收。
- **Windows** 是桌面目标平台，发布构建与真机验收待完成。
- **iPhone 与 iPad** 是移动目标平台。iPhone 模拟器已验证离线启动和导入，移动端阅读与 iPad 布局仍待完成。

## 启动

本轮环境为 macOS arm64、Xcode Command Line Tools、Node.js 24.20.0、npm 11.19.0 和 Rust 1.96.0。先运行 `node --version`、`rustc --version` 和 `xcode-select -p` 确认环境。此工作区若使用已安装的项目内 Rust，从项目根目录运行：

```sh
export PATH="$PWD/.build-tools/toolchain/bin:$PATH"
export CARGO_HOME="$PWD/.build-tools/cargo"
```

```sh
npm ci --cache "$PWD/.build-tools/npm"
npm run tauri -- dev
```

开发模式使用本机 Vite 服务。为隔离空库而启动开发版，可从项目根运行：

```sh
mkdir -p .build-tools/qa-library
SCHOLARFLOW_DEV_LIBRARY_DIR="$PWD/.build-tools/qa-library" \
SCHOLARFLOW_DEV_PICKER_DIR="$PWD/fixtures" npm run tauri -- dev
```

macOS 本地离线应用包可用下列命令构建。调试包可使用相同的测试库路径。

```sh
APPLE_SIGNING_IDENTITY=- npm run tauri -- build --debug --bundles app
open -n --env "SCHOLARFLOW_DEV_LIBRARY_DIR=$PWD/.build-tools/qa-library" \
  --env "SCHOLARFLOW_DEV_PICKER_DIR=$PWD/fixtures" \
  "$PWD/src-tauri/target/debug/bundle/macos/阅笺.app"
```

在 Apple Silicon Mac 上构建优化后的本机应用：

```sh
export DEVELOPER_DIR=/Library/Developer/CommandLineTools
APPLE_SIGNING_IDENTITY=- npm run tauri -- build --ci --bundles app
codesign --verify --strict "src-tauri/target/release/bundle/macos/阅笺.app"
```

关闭正在运行的旧版后，可在访达打开构建出的 `阅笺.app`，或将它复制到「应用程序」。应用沿用现有标识和本机数据目录。以上命令使用本机 ad-hoc 签名，供本机使用。

## 测试与复现

```sh
npm test
npm run build
cargo test --locked --manifest-path src-tauri/Cargo.toml --no-default-features
cargo test --locked --manifest-path src-tauri/Cargo.toml
```

1. 导入 [North Star 样本](fixtures/ScholarFlow%20Sample%20-%20North%20Star.pdf)，再用相同 PDF 复查去重。样本 PDF 是用 `python3 scripts/make-fixtures.py` 生成的测试文档，空库启动时不会预置数据。
2. 编辑标题、作者、年份和摘要，添加星标。在侧栏新建一个收藏夹和标签，再从文献详情关联它们。
3. 用标题、作者或标签搜索。打开两个 PDF 页面，并把 [Tidal Notes 样本](fixtures/ScholarFlow%20Sample%20-%20Tidal%20Notes.pdf) 作为现有文献的第二个附件。
4. 导出 PDF 副本、移除附件，然后退出并重新启动。检查元数据、分类和仍关联的附件。系统阅读器按钮将本地临时副本交给系统 PDF 应用。

`⌘ K` 聚焦搜索，`⌘ O` 打开 PDF 导入窗口。星标、收藏夹和标签可在侧栏进入。默认使用系统外观，也可在侧栏切换浅色或深色。

## 阅读与书目交换

生成可用于阅读器回归的双栏、混合字体和 120 页合成样本。

```sh
python3 scripts/make-reader-regression.py .build-tools/qa-fixtures
python3 scripts/make-complex-reader-fixture.py .build-tools/qa-fixtures/复杂版式合成样本.pdf
```

长样本可从第 1 页向下滚动，跳到第 66 页连续缩放，再搜索 `Needle Target 113` 并点第二处。拖选第 113 页右栏斜体创建批注，在笔记中写入自定义文字，再跳到第 120 页并点击该批注回跳。四页样本第 3 页含正文和参考文献，第 4 页是参考文献续页。

PDF 支持滚轮和触控板连续滚动。页码随阅读位置更新，也可直接输入页码或用左右方向键跳页。缩放时保留正在看的位置，清晰画面就绪后再替换。

0.1.4 会保存页内阅读位置，并在切换标签或重开应用时恢复。首次打开旧文献库会自动迁移到 SQLite schema v9。需要切回旧应用时，使用升级前的文献库备份。

- 在阅读器中用 `⌘ F` 查找 PDF 文字。搜索结果逐处列出，点击结果或使用上下按钮定位并高亮原文。尚未关闭的标签保留查找词、结果、当前命中和右侧面板。
- 双击文献行或聚焦后按回车，打开第一份本机 PDF。也可点击详情中的「阅读文档」，或在导入单份文件后从提示直接打开对应附件。可通过页码、前后页或内嵌目录导航，切换适宽和缩放，并在 PDF 的可选文字层查找。选中文字后点击「高亮」，在批注面板编辑笔记。同一 PDF 再次打开时恢复页码和缩放。
- 需要密码的 PDF 可在内置阅读器解锁。密码仅用于当前打开操作。打不开时可以重试或选择「用系统阅读器打开」。
- 「书目」菜单支持导入 UTF-8 BibTeX 和 RIS、将当前列表结果导出为两种格式，以及查看和复制选中论文的作者–年份引用。可用 `fixtures/ScholarFlow Sample.bib` 与 `fixtures/ScholarFlow Sample.ris` 复现，两份均为合成书目。
- 「书目 → 从 Zotero 迁移」先预览，再导入个人库的文献、标签、收藏及库内存储的 PDF。退出 Zotero 后选择 `zotero.sqlite`。导入完成可查看跳过或失败的原因，并撤销未被进一步修改的最近迁移。合成源库可用 `python3 scripts/make-zotero-fixture.py .build-tools/new-zotero-fixture` 生成。
- 测试原生对话框时，调试包的 `SCHOLARFLOW_DEV_PICKER_DIR` 和 `SCHOLARFLOW_DEV_EXPORT_DIR` 可指定对话框的初始路径。选区、导航和较小分块可用 `fixtures/ScholarFlow Sample - Reading Outline.pdf` 复现。

## 本地备份与恢复

侧栏打开「备份与恢复」，在本机选择目录保存备份。生成的 `ScholarFlow-Backup-*` 目录包含一致的 SQLite 快照、受管 PDF 和校验清单。可复制完整备份目录进行保存，活跃库仍在本机应用数据目录。

恢复时选择包含 `manifest.json` 的备份目录。校验通过后，应用在本机创建独立恢复副本。选中「下次打开」后退出并重新启动，即可在副本中工作。随时可在同一对话框将原文献库设为下次启动的库。调试包用 `SCHOLARFLOW_DEV_BACKUP_DIR` 指定原生目录选择器的初始位置。

## 本地元数据同步

1. 在当前版本中备份文献库，并用同一个备份恢复第二个副本。两个副本共享文献库标识，拥有各自的设备标识。
2. 在任一副本编辑一篇已有文献或导入测试 PDF，然后打开「元数据同步」，点击「选择目录并同步」，选中独立、可信的目录。目录将保存书目 JSON 同步包以及需要传输的 PDF。
3. 切换到另一副本并选择同一目录同步。展开冲突可对照版本，并可对支持的冲突选择采用、保留或同意删除。保留传输目录中的历史同步包供重试和补收。

在「同步副本」展开查看本机标识和已知副本。暂停后会跳过该副本的收件，恢复后可继续接收历史包。此设置作用于当前本机副本，远端存储权限仍由对应服务管理。

手动同步涵盖新文献、元数据编辑、收藏夹和标签、PDF 附件、批注及删除。阅读位置保存在本机。为第二个副本建立种子时，请使用当前版本的备份，确保 v5 之前导入的文献也在两个副本中。调试包用 `SCHOLARFLOW_DEV_SYNC_DIR` 指定目录选择器的初始位置。

### 可选的 WebDAV 和 S3

```sh
npm run tauri -- dev --features remote-sync
APPLE_SIGNING_IDENTITY=- npm run tauri -- build --debug --bundles app --features remote-sync
cargo test --locked --manifest-path src-tauri/Cargo.toml --no-default-features --features remote-sync --test remote_sync
```

带 `remote-sync` feature 的桌面包在「元数据同步」中提供「WebDAV 或 S3」。填写端点和凭据，再点击「连接并同步」。macOS 可勾选「在钥匙串中记住」，再次同步可留空密码或密钥，也可在表单中忘记设置。WebDAV 使用预先创建的独立目录，要求支持带 `Overwrite: F` 的 `MOVE`。S3 使用已有存储桶的 `scholarflow-metadata/v1/` 前缀，要求支持条件创建。远程端点使用 HTTPS，活跃 SQLite 保留在本机。集成测试绑定 `127.0.0.1`，使用合成书目和假凭据。实际服务的兼容性有待验证。

留空凭据仅适用于本机副本的原有远端设置。更改地址、账号或 S3 存储参数时需重新填写。旧版保存的非机密设置仍可预填，升级后请重新输入凭据并保存。

## 自建同步服务

在侧栏底部打开「设置」，填写自建 ScholarFlow 服务的 HTTPS 地址后可分别「保存地址」和「测试连接」。保存可以离线完成，留空保存即可清除。连接测试只查询 [同步协议版本](docs/api/account-sync-v1.md#服务状态)。MySQL 和附件存储在服务端配置。同步保持手动，未配置服务器也可以使用本机文献库。

使用合成服务复现连接测试时，在项目根目录运行 `python3 -I scripts/mock-account.py 53371`，在设置填入 `http://127.0.0.1:53371` 并测试连接。退出应用重开可核对保存状态，停止模拟服务后再次测试可核对连接错误。正式服务器待实现。

## 模型设置

侧栏的「模型设置」可配置 OpenAI-compatible、Anthropic、Gemini，保存多个配置并选择默认项。填写 Base URL 和 API 密钥后，点击「获取模型」，从返回列表选择或手填模型 ID。「测试连通性」发送固定短提示，「发送试用」仅发送输入框内容。流式输出可取消，服务返回 Token 用量时会显示。macOS 可显式将密钥保存到钥匙串。

打开论文后，右侧默认显示「论文助手」。可以多轮追问、跳转原文，也可以收起后再打开。每个阅读标签保留自己的对话，关闭该标签会清除对话。模型请求仅由发送操作触发。 中文问题可以先由模型转成英文检索词，再与原词一起在本地匹配；扩词请求只含提问及必要的上一问。

在文献列表右键带本机附件的论文，选择「单译文」或「双语对照」。两种视图都按页读取和翻译，双语视图左侧为原文、右侧为译文。识别到的参考文献区段不发送到翻译服务。译文在可安全覆盖的原始文字位置绘制，复杂背景、旋转、公式和放不下的行保留原文。可处理浅色底纹里的文字单元格及同一行相邻的混字体正文，保留网格、数值和单位。查找、选区与批注仍基于原文，文档原件保留。使用真实服务前先配置翻译模型与密钥，调试时可使用下方本机模拟服务。

在 PDF 阅读器选中文字，点击「对选区使用 AI」。选区问答和双语翻译会在点击发送后传输该段文字。问答只显示通过逐字引用核对的结果，可从结果返回原页选区；翻译在同一窗口保留原文。

选区任务选「结构化提取」可编辑字段名。结果须通过原文引文核对才能保存。侧栏「科研矩阵」汇总多篇文献的记录，支持筛选、切换字段、回到原文页及导出当前 CSV。记录存于本机文献库，随备份恢复。解除原 PDF 附件关联会移除对应提取记录。

在项目根目录运行 `python3 scripts/mock-ai.py`，将终端输出的环回地址填入「接口地址」。选择 OpenAI-compatible，密钥填 `scholarflow-fixture`，点击「获取模型」并选择 `fixture-chat`。测试应显示 `OK`，普通试用应逐段显示模拟文本；输入 `/slow` 后点击取消可验证中断，输入 `/rate-limit` 可验证限流提示。模拟服务使用合成数据，退出可按 `Ctrl+C`。

阅读器工具栏的「整篇文献 AI」无需选区，可做证据问答或结构化提取（提取结果按字段附来源页，可存入科研矩阵）。科研矩阵的「批量提取」可一次勾选多篇文献逐篇提取，通过核对的结果自动保存；模拟服务对含「Tidal」的段落返回伪造引文，用于验证拒绝：提问后先在本机检索全文，只把最相关的若干段落（附页码）发给模型。回答的引文须在所引段落中逐字出现，可点击跳到对应页。模拟服务对以 `/unverified` 开头的问题返回伪造引文，可验证拒绝。

「模型设置」对话框的「任务模型与预算」可为证据问答、双语翻译、结构化提取分别指定模型（未指定用默认），并设置每月 Token 预算（UTC 自然月累计输入与输出）。发送前预留「输入估算 + 最大输出」，超出即不发送。相同模型与提示的完整回答缓存在本机，再次发送直接显示且不计用量，可「重新生成」或「清除本机缓存」。调试包可用环境变量 `SCHOLARFLOW_DEV_AI_KEY` 提供模拟密钥，避免自动化无法向密码框输入。

## 本地数据与边界

默认 macOS 文献库存放于 `~/Library/Application Support/org.scholarflow.desktop/`，内含 `library.sqlite3` 和 `attachments/`。优先使用侧栏中的在线备份。手动复制整个应用数据目录前，请先退出应用。活跃库请保留在本机应用数据目录。移除附件会解除文献关联，源文件及库中内容对象仍保留。导出使用新文件名，已存在的目标文件不会被覆盖。

每份 PDF 最大 100 MiB，可以一次选择多个文件。导入以文件名初始化标题。书目信息和摘要使用 SQLite FTS5 三字符索引，短查询和分类名称支持字面匹配。PDF 按页渲染。Zotero 链接文件、共享组库、原有批注以及正式 CSL 样式输出待后续工作。Windows 和 iOS/iPadOS 尚待平台适配验证。

实现取舍见 [ADR](docs/adr/0001-local-library.md)，上游核验见 [调研记录](docs/research/G0-upstream-audit.md)，实际验收见 [进度记录](docs/progress.md)。
