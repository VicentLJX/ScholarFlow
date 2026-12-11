# G1b PDF 阅读器上游核验

核验日期 2026-12-10。比较已有 PDF.js 适配器可拓展的公开 API 与 G0 保留的 EmbedPDF 候选。本轮继续复用 `package-lock.json` 已固定的 `pdfjs-dist@5.7.284`，没有改变 npm 依赖。

| 来源 | 固定版本、实际查阅路径 | 许可与依赖 | 采用决定 |
| --- | --- | --- | --- |
| [Mozilla PDF.js](https://github.com/mozilla/pdf.js/releases/tag/v5.7.284) | [`v5.7.284` / `7e5b36c2d572ba82e1e3adeb1c266f0052746c73`](https://github.com/mozilla/pdf.js/commit/7e5b36c2d572ba82e1e3adeb1c266f0052746c73)。查阅 [`src/display/api.js`](https://github.com/mozilla/pdf.js/blob/v5.7.284/src/display/api.js)、[`src/display/text_layer.js`](https://github.com/mozilla/pdf.js/blob/v5.7.284/src/display/text_layer.js)、[`web/text_layer_builder.css`](https://github.com/mozilla/pdf.js/blob/v5.7.284/web/text_layer_builder.css) 和 [`web/pdf_link_service.js`](https://github.com/mozilla/pdf.js/blob/v5.7.284/web/pdf_link_service.js)，并核对安装包中 `build/pdf.mjs` 的 `PageViewport`、`PDFDataTransportStream`、`TextLayer`、`WorkerTransport` 实现及对应类型。 | [Apache-2.0](https://github.com/mozilla/pdf.js/blob/v5.7.284/LICENSE)。继续使用本地打包的 Worker、标准字体、CMap、ICC 和 WASM。安装包列出 Node 端可选的 `@napi-rs/canvas`。 | 复用公开 API 和现有构建资源，用 ScholarFlow 界面与 Rust 存储保留独立的文档状态和批注表达。 |
| [EmbedPDF Viewer](https://github.com/embedpdf/embed-pdf-viewer) | 复用 [G0 上游核验](G0-upstream-audit.md) 的 [`02b0480cbfc9c0e5dbb9ff8fff8903bc871531e8`](https://github.com/embedpdf/embed-pdf-viewer/tree/02b0480cbfc9c0e5dbb9ff8fff8903bc871531e8) 固定审查，并查阅 [`packages/viewer/react/README.md`](https://github.com/embedpdf/embed-pdf-viewer/blob/main/packages/viewer/react/README.md) 的客户端集成说明。 | G0 记录该固定 SHA 的客户端 SDK 为 Apache-2.0。客户端完整方案自带 Worker 和 PDFium WASM；服务器代码采用独立许可证。 | 保留为可替换的客户端候选。本次不引入第二套引擎，没有运行其构建或真机测试。 |

核验结论和本地证据：

- `getDocument` 支持自定义 `PDFDataRangeTransport`。`requestDataRange(begin, end)` 使用左闭右开字节范围，并通过一次 `onDataRange(begin, bytes)` 响应同一范围。该版本配合 `disableStream` 和 `disableAutoFetch` 可避免后台预读。用原始两页夹具插入合成填充并重写 xref 后，Node 探针通过 3 次读取打开了 901,049 字节的 PDF，区间为 `[0, 65536)`、`[65536, 131072)`、`[851968, 901049)`。此探针验证 PDF.js 的范围行为，IPC 读取上限与失败处理由项目测试另行覆盖。
- `TextLayer` 使用同页 viewport 将 PDF 文字映射到可选取的 DOM，必须配合字体大小和旋转相关 CSS。`PageViewport` 的正反坐标转换使用实际页盒、缩放、PDF 用户单位和固有方向。采用 `getOutline` 读取 PDF 内部目录，命名和显式目的地由 `getDestination` 与 `getPageIndex` 解析到页号。
- `tests/pdf-reader.test.mjs` 用安装包的真实 viewport 验证非零裁剪框、PDF 用户单位、缩放与旋转的坐标往返，并覆盖 IPC 分块上限、截短读取、取消与字面文本匹配。
- 以上是源码、Node 和项目构建验证。完整的 macOS WebView 交互验收单独记录在项目进度中，Windows、iPhone 和 iPad 需要各自验收。

## 2026-12-11 · macOS 阅读入口与受密码保护的附件

- 对照项目既有 Zotero 审计及[官方附件说明](https://www.zotero.org/support/attaching_files)，确认双击书目是成熟的打开习惯。阅笺将其接到自有阅读器，保留单击选中文献详情。没有复制 Zotero 源码。
- 继续复用固定版本 `pdfjs-dist@5.7.284` 对应提交 `7e5b36c2d572ba82e1e3adeb1c266f0052746c73`（Apache-2.0）。核对 `src/display/api.js` 和已锁定包的 `DocumentInitParameters.password` 及 `PasswordException`，让用户在本机按需解锁。没有引入新依赖或改变 Rust 附件协议。

## 2026-12-11 · 连续阅读与缩放

- 查阅 PDF.js 提交 `7e5b36c2d572ba82e1e3adeb1c266f0052746c73`（Apache-2.0）的 [`web/pdf_page_view.js`](https://github.com/mozilla/pdf.js/blob/7e5b36c2d572ba82e1e3adeb1c266f0052746c73/web/pdf_page_view.js) 和 [`web/pdf_rendering_queue.js`](https://github.com/mozilla/pdf.js/blob/7e5b36c2d572ba82e1e3adeb1c266f0052746c73/web/pdf_rendering_queue.js)。参考可见页调度、留住旧画布和缩放期间的 CSS 变换。项目沿用现有 PDF.js 版本和自有渲染接口，未引入上游 viewer 或新依赖。
- 查阅同一提交的 [`web/view_history.js`](https://github.com/mozilla/pdf.js/blob/7e5b36c2d572ba82e1e3adeb1c266f0052746c73/web/view_history.js)，参考按文档标识保存历史。阅笺沿用按附件内容哈希保存到本机 SQLite 的方式，使阅读进度随文献库备份。界面与存储逻辑均为独立实现。

## 2026-12-11 · 逐处查找与标签切换

- 核对 PDF.js `7e5b36c2d572ba82e1e3adeb1c266f0052746c73` 的 [许可证](https://github.com/mozilla/pdf.js/blob/7e5b36c2d572ba82e1e3adeb1c266f0052746c73/LICENSE)（Apache-2.0）、[查找控制器](https://github.com/mozilla/pdf.js/blob/7e5b36c2d572ba82e1e3adeb1c266f0052746c73/web/pdf_find_controller.js)、[高亮器](https://github.com/mozilla/pdf.js/blob/7e5b36c2d572ba82e1e3adeb1c266f0052746c73/web/text_highlighter.js)和[文字层](https://github.com/mozilla/pdf.js/blob/7e5b36c2d572ba82e1e3adeb1c266f0052746c73/src/display/text_layer.js)。查找控制器跟踪页内多处命中，文字层为 `hasEOL` 生成 `br`，高亮器将命中区间映射到文字节点。
- 阅笺采用自有字面匹配和 DOM Range，把选中命中映射为现有阅读器的归一化四边形。跨行短语可生成多块高亮，复用选区几何和连续页定位。继续使用固定依赖 `pdfjs-dist@5.7.284`，保留可替换渲染接口。核验方式为 GitHub 固定版本源文件与已安装依赖的离线探针。没有引入上游 viewer、复制其实现或改变依赖许可。
- 原生 WebKit 测量确认，中英文界面语言会影响缺少语言标记的 PDF 文字层。合成的 18 pt Helvetica 短句在原生截图中出现约 4% 横向偏差。在 125% 附近的离屏探针中，Canvas 和语言为空的 DOM Range 都约为 319.71 CSS px，继承应用的 `zh-CN` 时 DOM Range 约为 333.25 CSS px。文字层因此使用 PDF 文本流的语言，缺省时与 PDF.js 的 Canvas 测量一致。
