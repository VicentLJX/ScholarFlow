# macOS 论文助手与原版式翻译调研

2026-12-11。用 GitHub 核对固定修订中的许可、依赖与源码路径。未下载模型权重、执行上游构建或调用外部翻译服务。

| 上游 | 固定版本与证据 | 平台与取舍 |
| --- | --- | --- |
| PDFMathTranslate | [`489b248dd37b83e188db68753213f8f206f8149b`](https://github.com/PDFMathTranslate/PDFMathTranslate/tree/489b248dd37b83e188db68753213f8f206f8149b)，2026-12-11。核对 `README.md`、`LICENSE`、`pyproject.toml` 和 `pdf2zh/converter.py`。 | AGPL-3.0，依赖 Python、PyMuPDF、pdfminer.six、OpenCV 和 BabelDOC。命令行及自托管可作完整排版能力的参考。阅笺的软件包不集成其仓库、依赖或代码。 |
| BabelDOC | [`9db85baad07e55dfd896f7b55507f9099925c9dd`](https://github.com/funstory-ai/BabelDOC/tree/9db85baad07e55dfd896f7b55507f9099925c9dd)，2026-12-08。核对 `README.md`、`LICENSE`、`pyproject.toml` 和 `rust/pipeline_stages/src/stages/typesetting.rs`。 | AGPL-3.0。有独立的版面中间表示、段落和字形排版，运行时涉及 Python、PyMuPDF、OpenCV 和原生组件。适合评估单独授权的高保真排版方案，本轮未复制或依赖。 |
| Chatbot UI | [`81328b61d2a4ab597a7a057be70e785cf756d9f8`](https://github.com/mckaywrigley/chatbot-ui/tree/81328b61d2a4ab597a7a057be70e785cf756d9f8)，2024-06-22。核对 `README.md`、`package.json` 和 `components/chat/chat-ui.tsx`。`LICENSE` 在该路径未取到。 | 网页客户端，聊天页依赖 Next.js、Supabase 和远端持久化。本机阅读侧栏独立实现，复用阅笺现有证据校验，不引入其存储或代码。 |
| PDF.js | [`7e5b36c2d572ba82e1e3adeb1c266f0052746c73`](https://github.com/mozilla/pdf.js/tree/7e5b36c2d572ba82e1e3adeb1c266f0052746c73)，见[既有阅读器审计](G1b-reader.md)。 | Apache-2.0。锁定的 npm 依赖继续提供本机 WebView 的画布和文字层，不增加渲染器或改变许可。目标平台仍为本轮验收的 Apple Silicon macOS。 |

原版式视图使用 PDF 页面图层和现有文字几何。全量复杂公式、旋转、跨字形排版需要独立排版引擎。本轮只将可验证位置的单段文字覆盖到副本画布。可复现结果见[进度记录](../progress.md)。

## 2026-12-11 · 中英检索和复杂版式复核

| 上游 | 固定版本及实查路径 | 依赖与决定 |
| --- | --- | --- |
| Haystack | [`6d5abe000942c04d355fe6140358e67f24b9ff68`](https://github.com/deepset-ai/haystack/tree/6d5abe000942c04d355fe6140358e67f24b9ff68)（2026-12-11），核对 `README.md`、`LICENSE`、`pyproject.toml`、`haystack/components/query/query_expander.py` 和 `haystack/components/retrievers/in_memory/bm25_retriever.py`。 | Apache-2.0，Python 3.11 以上。参考“先生成结构化检索词，再由本机 BM25 排序”。沿用阅笺已有模型客户端、预算和证据校验，未引入 Python 依赖或复制实现。 |
| BabelDOC | [`9db85baad07e55dfd896f7b55507f9099925c9dd`](https://github.com/funstory-ai/BabelDOC/tree/9db85baad07e55dfd896f7b55507f9099925c9dd)，追加核对 `rust/pipeline_stages/src/stages/paragraph_finder.rs` 和 `rust/pipeline_stages/src/stages/styles_and_formulas.rs`。 | AGPL-3.0。它为公式设置专用结构和保护原因。阅笺保留可替换的阅读后端，只在稳定的原有画布范围内处理译文，不引入该引擎。 |
| PDF.js | [`7e5b36c2d572ba82e1e3adeb1c266f0052746c73`](https://github.com/mozilla/pdf.js/tree/7e5b36c2d572ba82e1e3adeb1c266f0052746c73)，复核 `src/display/text_layer.js` 的 `textDivs` 和条目顺序。 | 沿用 Apache-2.0 的锁定依赖，在 PDF.js 适配器中提供文字几何，绘制前逐块核对可见文字，匹配才覆盖。 |

上游核验仅涉及文档、许可证和源码，未执行上游构建。使用项目现有依赖和 macOS 原生调试程序验收，未引入新的发布依赖。

公开回归样本来自 Zhou、Zhang、Sun、Zhang 的 PLOS ONE 论文 *Maritime traffic congestion identification and ship trajectory prediction using temporal graph convolutional networks*（2026），出版社声明为开放署名许可。使用官方下载的原版 PDF，保存在本机隔离验收目录，未并入安装包。验证重点为第 17 页公式与表 2、第 24 页参考文献起始及第 25–26 页续页。 [出版社论文和许可](https://journals.plos.org/plosone/article?id=10.1371/journal.pone.0342781)
