import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { Send, Settings2 } from "lucide-react";
import { profileFor } from "../aiTasks";
import { errorText } from "../library";
import type { ModelSettings } from "../ModelHubDialog";
import { chunkPages, documentPrompt, rankForQuestion, verifyDocumentAnswer } from "./retrieval";
import { requestEnglishTerms } from "./questionModel";
import type { DocumentAnswer } from "./retrieval";
import type { ReaderViewState } from "./readerFind";

export type PaperTurn = { question: string; result?: DocumentAnswer };
const conversationLimit = 30;

export function PaperChat({ view, pages, locate, settings, extract, active }: {
  view: ReaderViewState;
  pages: () => Promise<string[]>;
  locate: (page: number) => void;
  settings: () => void;
  extract: () => void;
  active: boolean;
}) {
  const [draft, setDraft] = useState(view.chatDraft ?? "");
  const [turns, setTurns] = useState<PaperTurn[]>(view.chat ?? []);
  const [status, setStatus] = useState("");
  const [running, setRunning] = useState(false);
  const [model, setModel] = useState("");
  const request = useRef<{ id: string; controller: AbortController } | null>(null);
  const transcript = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => { view.chat = turns; view.chatDraft = draft; }, [view, turns, draft]);
  useEffect(() => {
    if (active && transcript.current) transcript.current.scrollTop = transcript.current.scrollHeight;
  }, [turns, status, active]);
  useEffect(() => () => {
    const current = request.current;
    if (!current) return;
    current.controller.abort();
    void invoke("cancel_model", { requestId: current.id }).catch(() => undefined);
  }, []);

  async function ask() {
    const question = draft.trim();
    if (!question || request.current) return;
    const current = { id: crypto.randomUUID(), controller: new AbortController() };
    const { signal } = current.controller;
    request.current = current;
    setRunning(true);
    setStatus("正在读取模型配置…");
    try {
      const configuration = await invoke<ModelSettings>("list_models");
      signal.throwIfAborted();
      const profile = profileFor(configuration.hub, "question");
      if (!profile) throw new Error("请先在模型设置中保存一个问答模型。");
      setModel(profile.label);
      setDraft("");
      setTurns(previous => [...previous.slice(-conversationLimit + 1), { question }]);
      setStatus("正在本机查找论文原文…");
      const history = turns.filter(turn => turn.result).slice(-3);
      const chunks = chunkPages(await pages());
      const passages = await rankForQuestion(chunks, question, {
        previousQuestion: history.at(-1)?.question, signal,
        expand: prompt => {
          setStatus("正在将问题转成英文检索词…");
          return requestEnglishTerms(current.id, profile, "", prompt);
        },
      });
      signal.throwIfAborted();
      if (!passages.length) throw new Error("未找到相关原文，请用论文中的术语提问。");
      const context = history.map(turn => ({
        问题: turn.question.slice(0, 400), 回答: turn.result?.answer.slice(0, 500),
      }));
      const input = context.length ? `当前问题：${question}\n此前对话（只用于理解追问）：${JSON.stringify(context)}` : question;
      const output = new Channel<string>();
      output.onmessage = () => { if (!signal.aborted) setStatus("正在接收并核对回答…"); };
      const response = await invoke<{ text: string }>("run_model", {
        requestId: current.id, profile, key: "", prompt: documentPrompt(input, passages), probe: false, fresh: false, output,
      });
      signal.throwIfAborted();
      const result = verifyDocumentAnswer(response.text, passages);
      if (!result) throw new Error("回答缺少可核对的原文引用，请换个问题重试。");
      setTurns(previous => [...previous.slice(0, -1), { question, result }]);
      setStatus("");
    } catch (cause) {
      if (!signal.aborted) setStatus(errorText(cause));
    } finally {
      if (!signal.aborted) {
        request.current = null;
        setRunning(false);
      }
    }
  }

  function stop() {
    const current = request.current;
    if (!current) return;
    current.controller.abort();
    request.current = null;
    setRunning(false);
    setStatus("请求已取消。");
    void invoke("cancel_model", { requestId: current.id }).catch(() => undefined);
  }

  return <div className="paper-chat">
    <div className="paper-chat-actions">
      <button type="button" className="reader-inline-button" onClick={settings}><Settings2 size={14} />模型设置</button>
      <button type="button" className="reader-inline-button" disabled={running} onClick={extract}>整篇提取</button>
    </div>
    <div ref={transcript} className="paper-chat-transcript" role="log" aria-label="论文对话记录">
      {!turns.length && <p className="muted">可以用中文问英文论文。模型会先转写检索词，再结合本机找到的段落回答。</p>}
      {turns.map((turn, index) => <div className="paper-chat-turn" key={index}>
        <p className="paper-chat-question">{turn.question}</p>
        {!turn.result && (index !== turns.length - 1 || !running) && <p className="muted">未获得可用回答</p>}
        {turn.result && <div className="paper-chat-answer">
          <p>{turn.result.answer}</p>
          {turn.result.citations.map(citation => <button type="button" className="reader-result" title={citation.quote}
            key={`${citation.id}/${citation.quote}`} onClick={() => locate(citation.page)}>原文 · 第 {citation.page} 页</button>)}
        </div>}
      </div>)}
      {status && <p className="muted" role="status">{status}</p>}
    </div>
    <form className="paper-chat-composer" onSubmit={event => { event.preventDefault(); void ask(); }}>
      <textarea aria-label="向论文提问" placeholder="向论文提问…" value={draft} rows={2} maxLength={1600}
        onChange={event => setDraft(event.target.value)} onKeyDown={event => {
          if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
            event.preventDefault();
            void ask();
          }
        }} />
      <div>
        <span className="muted">{model}</span>
        {running ? <button className="secondary" type="button" onClick={stop}>取消</button>
          : <button className="primary" type="submit" disabled={!draft.trim()}><Send size={13} />发送</button>}
      </div>
    </form>
  </div>;
}
