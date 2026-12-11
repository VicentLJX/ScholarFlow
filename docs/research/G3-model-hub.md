# G3 Model Hub 上游核验

2026-12-10 · 当前切片接通三种模型协议的流式文本输出。

- `jeremychone/rust-genai` 固定提交 `3663a2e8b3f461c71fe4c8ba53ee90a8e1a3b50b`（2026-12-03）。核对 README、MIT/Apache-2.0 许可、`Cargo.toml`、`src/adapter/adapters/{openai,anthropic,gemini}/streamer.rs` 和 `tests/anthropic_web_search_stream.rs`。上游 Rust 客户端使用 Reqwest 0.13 与多适配器，依赖覆盖的工具、云端认证和多媒体功能超出本轮。参考拆分传输与协议解析的做法，复用项目已用的 Reqwest，以自有 Rust 模块实现小范围的 SSE 文本流，未复制上游代码或运行上游套件。[固定源码](https://github.com/jeremychone/rust-genai/tree/3663a2e8b3f461c71fe4c8ba53ee90a8e1a3b50b)
- OpenAI-compatible 使用 Chat Completions 的 `choices[].delta`，并兼容 `[DONE]` 和 `finish_reason`。本轮用 `max_tokens`，只接受兼容该参数的模型端点。[OpenAI 流事件](https://developers.openai.com/api/reference/resources/chat/subresources/completions/streaming-events/)
- Anthropic 使用 Messages 流中的 `content_block_delta`、`message_stop`，汇总 `input_tokens` 与 `output_tokens`。Gemini 使用 `streamGenerateContent?alt=sse`、文本 parts、`finishReason` 与 `usageMetadata`，密钥用独立请求头。[Anthropic 流协议](https://platform.claude.com/docs/en/build-with-claude/streaming) · [Gemini 内容接口](https://ai.google.dev/api/generate-content)

## PDF 选区与引用

- 复核 Zotero 固定提交 `8d0b6eaea9346da6b3cd0b55e81f18b9ce62f1bc` 中 `chrome/content/zotero/xpcom/reader.js` 的 `location` 和 `navigate` 路径，以及文档从笔记引用返回 PDF 的行为。沿用 ScholarFlow 自有页面索引和 PDF 选区几何来定位，不引入新的 PDF 依赖。许可和目标平台构建入口见 [Zotero 审计](G1b-zotero.md)。[固定读取器源码](https://github.com/zotero/zotero/blob/8d0b6eaea9346da6b3cd0b55e81f18b9ce62f1bc/chrome/content/zotero/xpcom/reader.js)

## 模型发现和矩阵

- 三家模型发现均调用配置的 Base URL 下的 `GET /models`，沿用各自认证头。Anthropic 与 Gemini 用各自分页游标，Gemini 跳过纯向量模型。OpenAI-compatible 模型 ID 仍可手填，目录接口的模型 ID 不代表已验证聊天能力。[OpenAI 列表](https://developers.openai.com/api/reference/resources/models/methods/list/) · [Anthropic 列表](https://platform.claude.com/docs/en/api/models/list) · [Gemini 列表](https://ai.google.dev/api/models)
- ASReview 固定提交 `c1d7dee08da4b083c713340127e571fded2046b1`（2026-12-07）。核验 Apache-2.0 `LICENSE`、`README.md`、`pyproject.toml` 的 Python 3.10 与 pytest 配置，以及 `asreview/webapp/src/ProjectComponents/HistoryComponents/ExportDialog.js` 的数据集导出方式。参考把表格视图与导出范围衔接的行为。沿用项目 SQLite 和 Tauri 保存对话框，独立实现，未复制上游代码或运行上游套件。[固定源码](https://github.com/asreview/asreview/tree/c1d7dee08da4b083c713340127e571fded2046b1)
