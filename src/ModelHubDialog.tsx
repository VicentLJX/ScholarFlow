import { useEffect, useRef, useState } from "react";
import type { FormEvent } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { Dialog } from "./Dialog";
import { errorText } from "./library";
import { defaultFields, evidencePrompt, verifyEvidence, verifyExtraction } from "./pdf/evidence";
import type { SelectionTask, VerifiedEvidence, VerifiedExtraction } from "./pdf/evidence";
import { profileFor } from "./aiTasks";
import { chunkPages, documentExtractionPrompt, documentPrompt, rankForExtraction, rankForQuestion, verifyDocumentAnswer, verifyDocumentExtraction } from "./pdf/retrieval";
import type { DocumentAnswer, DocumentExtraction, RankedPassage, SaveOutcome } from "./pdf/retrieval";
import { requestEnglishTerms } from "./pdf/questionModel";
import type { TaskModels } from "./aiTasks";

type Provider = "openAi" | "anthropic" | "gemini";
export type ModelProfile = { id: string; label: string; provider: Provider; baseUrl: string; model: string; maxOutputTokens: number };
export type ModelSettings = {
  hub: { profiles: ModelProfile[]; defaultId: string | null; taskModels?: TaskModels; monthlyTokenBudget?: number | null };
  canRemember: boolean;
};
type Usage = { inputTokens: number | null; outputTokens: number | null };
type MonthUsage = { inputTokens: number; outputTokens: number; requests: number; estimatedRequests: number; cachedRequests: number };
type RunResult = Usage & { text: string; cached: boolean; estimated: boolean; month: string; usage: MonthUsage };
type UsageSummary = { month: string; usage: MonthUsage; reserved: number; cacheEntries: number };
const taskNames: Record<SelectionTask, string> = { question: "证据问答", translate: "双语翻译", extract: "结构化提取" };
type Source = { page: number; excerpt: string; locate: () => void; save: (entry: VerifiedExtraction) => Promise<void> };

const bases: Record<Provider, string> = {
  openAi: "https://api.openai.com/v1",
  anthropic: "https://api.anthropic.com/v1",
  gemini: "https://generativelanguage.googleapis.com/v1beta",
};

function newId() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = Array.from(bytes, byte => byte.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

function monthTotal(usage: MonthUsage) {
  return usage.inputTokens + usage.outputTokens;
}

function newProfile(): ModelProfile {
  return { id: newId(), label: "", provider: "openAi", baseUrl: bases.openAi, model: "", maxOutputTokens: 256 };
}

export type DocumentSource = {
  pages: () => Promise<string[]>;
  locate: (page: number) => void;
  save: (extraction: DocumentExtraction) => Promise<SaveOutcome | void>;
};

export function ModelHubDialog({ close, source, document, initialTask = "question" }: { close: () => void; source?: Source; document?: DocumentSource; initialTask?: SelectionTask }) {
  const [settings, setSettings] = useState<ModelSettings | null>(null);
  const [models, setModels] = useState<string[]>([]);
  const [discovering, setDiscovering] = useState(false);
  const [draft, setDraft] = useState(newProfile);
  const [key, setKey] = useState("");
  const [remember, setRemember] = useState(false);
  const [makeDefault, setMakeDefault] = useState(false);
  const [prompt, setPrompt] = useState("");
  const [answer, setAnswer] = useState("");
  const [usage, setUsage] = useState<Usage | null>(null);
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const [running, setRunning] = useState(false);
  const [task, setTask] = useState<SelectionTask>(initialTask);
  const [targetLanguage, setTargetLanguage] = useState("简体中文");
  const [evidence, setEvidence] = useState<VerifiedEvidence | null>(null);
  const [extraction, setExtraction] = useState<VerifiedExtraction | null>(null);
  const [fieldInput, setFieldInput] = useState(defaultFields.join("、"));
  const [stored, setStored] = useState(false);
  const [unverified, setUnverified] = useState(false);
  const [lastRun, setLastRun] = useState<RunResult | null>(null);
  const [summary, setSummary] = useState<UsageSummary | null>(null);
  const [taskModels, setTaskModels] = useState<TaskModels>({});
  const [budgetInput, setBudgetInput] = useState("");
  const [documentAnswer, setDocumentAnswer] = useState<DocumentAnswer | null>(null);
  const [documentExtraction, setDocumentExtraction] = useState<DocumentExtraction | null>(null);
  const [sentPassages, setSentPassages] = useState<RankedPassage[]>([]);
  const tasked = Boolean(source || document);
  const active = useRef<string | null>(null);
  const activeSignal = useRef<AbortController | null>(null);
  const saved = settings?.hub.profiles.some(profile => profile.id === draft.id) ?? false;
  const locked = running || saving || discovering || !settings;
  const awaitingEvidence = Boolean((source || document) && task === "question");
  const extracting = Boolean((source || document) && task === "extract");
  const fields = [...new Set(fieldInput.split(/[、，,\n]/u).map(value => value.trim()).filter(Boolean))];

  useEffect(() => {
    let current = true;
    void invoke<ModelSettings>("list_models").then(data => {
      if (!current) return;
      setSettings(data);
      setTaskModels(data.hub.taskModels ?? {});
      setBudgetInput(data.hub.monthlyTokenBudget ? String(data.hub.monthlyTokenBudget) : "");
      const profile = profileFor(data.hub, tasked ? initialTask : undefined);
      if (profile) { setDraft(profile); setMakeDefault(data.hub.defaultId === profile.id); }
    }).catch(cause => { if (current) setError(errorText(cause)); });
    void invoke<UsageSummary>("ai_usage").then(data => { if (current) setSummary(data); }).catch(() => undefined);
    return () => { current = false; };
  }, []);

  function choose(id: string) {
    const profile = settings?.hub.profiles.find(profile => profile.id === id) ?? newProfile();
    setDraft(profile);
    setModels([]);
    setKey("");
    setRemember(false);
    setMakeDefault(settings?.hub.defaultId === profile.id);
    setError("");
    setStatus("");
  }

  function setField<K extends keyof ModelProfile>(field: K, value: ModelProfile[K]) {
    setDraft(profile => ({ ...profile, [field]: value }));
  }

  async function discover() {
    if (locked) return;
    setDiscovering(true);
    setModels([]);
    setError("");
    setStatus("正在获取模型列表…");
    try {
      const returned = await invoke<string[]>("discover_models", { profile: draft, key });
      setModels(returned);
      if (returned.length === 1 && !draft.model.trim()) setField("model", returned[0]);
      setStatus(returned.length ? `找到 ${returned.length} 个模型。` : "服务未列出可选模型，可手填模型标识。");
    } catch (cause) { setError(errorText(cause)); setStatus(""); }
    finally { setDiscovering(false); }
  }

  async function save(event: FormEvent) {
    event.preventDefault();
    if (locked) return;
    setSaving(true);
    setError("");
    setStatus("");
    try {
      const result = await invoke<ModelSettings>("save_model", { profile: draft, makeDefault, rememberKey: remember ? key : null });
      setSettings(result);
      setMakeDefault(result.hub.defaultId === draft.id);
      setStatus("已保存模型配置。");
      if (remember) { setKey(""); setRemember(false); }
    } catch (cause) { setError(errorText(cause)); }
    finally { setSaving(false); }
  }

  async function remove() {
    if (locked) return;
    setSaving(true);
    setError("");
    try {
      setSettings(await invoke<ModelSettings>("remove_model", { id: draft.id }));
      choose("");
      setStatus("已移除模型配置。");
    } catch (cause) { setError(errorText(cause)); }
    finally { setSaving(false); }
  }

  async function savePreferences() {
    if (locked) return;
    const budget = budgetInput.trim() ? Number(budgetInput) : null;
    if (budget !== null && (!Number.isInteger(budget) || budget < 1 || budget > 1_000_000_000)) {
      setError("每月 词元预算须为 1 到 1,000,000,000 之间的整数，留空表示不限。");
      return;
    }
    setSaving(true);
    setError("");
    try {
      const result = await invoke<ModelSettings>("save_ai_preferences", { taskModels, monthlyTokenBudget: budget });
      setSettings(result);
      setStatus("已保存任务模型与预算。");
    } catch (cause) { setError(errorText(cause)); }
    finally { setSaving(false); }
  }

  async function clearCache() {
    if (locked) return;
    setSaving(true);
    setError("");
    try {
      const removed = await invoke<number>("clear_ai_cache");
      setSummary(await invoke<UsageSummary>("ai_usage"));
      setStatus(`已清除 ${removed} 条本机缓存回答。`);
    } catch (cause) { setError(errorText(cause)); }
    finally { setSaving(false); }
  }

  /** Forgets the last run's output so results of one task never show under another. */
  function clearResults() {
    setAnswer("");
    setEvidence(null);
    setExtraction(null);
    setDocumentAnswer(null);
    setDocumentExtraction(null);
    setSentPassages([]);
    setStored(false);
    setUnverified(false);
    setUsage(null);
    setLastRun(null);
    setError("");
  }

  function chooseTask(next: SelectionTask) {
    setTask(next);
    clearResults();
    setStatus("");
    const profile = settings && profileFor(settings.hub, next);
    if (profile && profile.id !== draft.id) choose(profile.id);
  }

  async function run(probe: boolean, fresh = false) {
    if (locked || active.current) return;
    const requestId = newId();
    active.current = requestId;
    const controller = new AbortController();
    activeSignal.current = controller;
    const { signal } = controller;
    setRunning(true);
    clearResults();
    setStatus(probe ? "正在发送固定测试提示…" : "正在等待模型…");
    const output = new Channel<string>();
    const verify = Boolean(((source && task !== "translate") || document) && !probe);
    let input = source && !probe ? evidencePrompt(task, source.excerpt, task === "question" ? prompt : targetLanguage, fields) : prompt;
    let passages: RankedPassage[] = [];
    output.onmessage = text => {
      if (active.current !== requestId) return;
      if (!verify) setAnswer(previous => previous + text);
      setStatus("正在接收回答…");
    };
    try {
      if (document && !probe) {
        setStatus("正在本机检索全文…");
        const chunks = chunkPages(await document.pages());
        signal.throwIfAborted();
        passages = extracting ? rankForExtraction(chunks, fields) : await rankForQuestion(chunks, prompt, {
          signal,
          expand: input => {
            setStatus("正在将问题转成英文检索词…");
            return requestEnglishTerms(requestId, draft, key, input);
          },
        });
        signal.throwIfAborted();
        if (!passages.length) {
          setStatus("");
          setError(extracting ? "未能从文档中读取到文字，无法提取。" : "全文中没有找到与问题相关的段落。请使用文中出现的词语提问。");
          return;
        }
        setSentPassages(passages);
        input = extracting ? documentExtractionPrompt(fields, passages) : documentPrompt(prompt, passages);
        setStatus(`正在发送 ${passages.length} 个相关段落并等待模型…`);
      }
      const report = await invoke<RunResult>("run_model", { requestId, profile: draft, key, prompt: input, probe, fresh, output });
      signal.throwIfAborted();
      if (document && verify && extracting) {
        const result = verifyDocumentExtraction(report.text, passages, fields);
        setDocumentExtraction(result);
        setUnverified(!result);
      } else if (document && verify) {
        const result = verifyDocumentAnswer(report.text, passages);
        setDocumentAnswer(result);
        setUnverified(!result);
      } else if (source && verify) {
        if (task === "extract") {
          const result = verifyExtraction(report.text, source.excerpt, fields);
          setExtraction(result);
          setUnverified(!result);
        } else {
          const result = verifyEvidence(report.text, source.excerpt);
          setEvidence(result);
          setUnverified(!result);
        }
      } else setAnswer(report.text);
      setUsage(report);
      setLastRun(report);
      setSummary(previous => previous && previous.month === report.month ? { ...previous, usage: report.usage } : previous);
      if (report.cached) void invoke<UsageSummary>("ai_usage").then(setSummary).catch(() => undefined);
      setStatus(probe ? "连通性测试通过。" : report.cached ? "已使用本机缓存的回答，未再次请求模型。" : "回答已完成。");
    } catch (cause) {
      const text = errorText(cause);
      if (signal.aborted || text === "请求已取消。") setStatus("请求已取消。");
      else { setError(text); setStatus(""); }
    } finally { active.current = null; activeSignal.current = null; setRunning(false); }
  }

  async function stop() {
    if (!active.current) return;
    activeSignal.current?.abort();
    try { await invoke("cancel_model", { requestId: active.current }); }
    catch (cause) { setError(errorText(cause)); }
  }

  async function saveExtraction() {
    if (saving || stored) return;
    const pending = document && documentExtraction ? () => document.save(documentExtraction)
      : source && extraction ? () => source.save(extraction) : null;
    if (!pending) return;
    setSaving(true);
    setError("");
    try {
      const outcome = await pending();
      setStored(true);
      setStatus(outcome === "updated" ? "已更新科研矩阵中此文献的整篇提取记录：重新提取的字段已替换，其余字段保留。" : "已保存到科研矩阵。");
    } catch (cause) { setError(errorText(cause)); }
    finally { setSaving(false); }
  }

  return <Dialog title={source ? "选区工具" : document ? "整篇文献工具" : "模型设置"} onClose={() => { if (!running && !saving && !discovering) close(); }} className="model-dialog">
    <div className="dialog-body">
      <label>已保存模型<select disabled={locked} value={saved ? draft.id : ""} onChange={event => choose(event.target.value)}>
        <option value="">新建模型配置</option>
        {settings?.hub.profiles.map(profile => <option key={profile.id} value={profile.id}>
          {profile.label}{profile.id === settings.hub.defaultId ? " · 默认" : ""}
        </option>)}
      </select></label>
      <form onSubmit={event => void save(event)} autoComplete="off">
        <fieldset className="field-grid model-fields" disabled={locked}>
          <label>配置名称<input value={draft.label} onChange={event => setField("label", event.target.value)} required maxLength={80} /></label>
          <label>接口类型<select value={draft.provider} onChange={event => {
            const provider = event.target.value as Provider;
            setDraft(profile => ({ ...profile, provider, baseUrl: bases[provider] })); setKey(""); setModels([]);
          }}><option value="openAi">OpenAI-compatible</option><option value="anthropic">Anthropic</option><option value="gemini">Gemini</option></select></label>
          <label className="full">接口地址<input type="url" value={draft.baseUrl} onChange={event => {
            setField("baseUrl", event.target.value); setKey(""); setModels([]);
          }} required /></label>
          <label className="full">接口密钥<input type="password" autoComplete="off" value={key} onChange={event => { setKey(event.target.value); setModels([]); }}
            placeholder={saved && settings?.canRemember ? "如已保存在此端点的钥匙串项，可留空" : undefined} /></label>
          <div className="full model-discovery">
            <button className="secondary" type="button" disabled={locked || !draft.baseUrl.trim() || (!key && !(saved && settings?.canRemember))}
              onClick={() => void discover()}>{discovering ? "正在获取模型…" : "获取模型"}</button>
            {models.length > 0 && <label>可用模型<select value={models.includes(draft.model) ? draft.model : ""}
              onChange={event => { if (event.target.value) setField("model", event.target.value); }}>
              <option value="">选择一个模型</option>{models.map(model => <option key={model} value={model}>{model}</option>)}
            </select></label>}
          </div>
          <label>模型标识<input value={draft.model} onChange={event => setField("model", event.target.value)} required maxLength={160} /></label>
          <label>最大输出词元数<input type="number" min={1} max={4096} required value={draft.maxOutputTokens || ""}
            onChange={event => setField("maxOutputTokens", Number(event.target.value))} /></label>
          <label className="model-check"><input type="checkbox" checked={makeDefault} onChange={event => setMakeDefault(event.target.checked)} />设为默认模型</label>
          {settings?.canRemember && <label className="model-check"><input type="checkbox" checked={remember} disabled={!key}
            onChange={event => setRemember(event.target.checked)} />保存密钥到钥匙串</label>}
        </fieldset>
        <div className="model-actions">
          <button className="secondary" type="submit" disabled={locked}>保存配置</button>
          {saved && <button className="secondary" type="button" disabled={locked} onClick={() => void remove()}>移除配置</button>}
        </div>
      </form>
      {!tasked && settings && <section className="model-testing" aria-label="任务模型与预算">
        <h3>任务模型与预算</h3>
        <p className="muted">未指定的任务使用默认模型。预算按协调世界时的自然月累计输入与输出词元，发送前预留「输入估算 + 最大输出」，超出即不发送。</p>
        <fieldset className="field-grid model-fields" disabled={locked}>
          {(Object.keys(taskNames) as SelectionTask[]).map(name => <label key={name}>{taskNames[name]}
            <select value={taskModels[name] ?? ""} onChange={event => {
              const value = event.target.value;
              setTaskModels(previous => { const next = { ...previous }; if (value) next[name] = value; else delete next[name]; return next; });
            }}>
              <option value="">使用默认模型</option>
              {settings.hub.profiles.map(profile => <option key={profile.id} value={profile.id}>{profile.label}</option>)}
            </select></label>)}
          <label>每月 词元预算<input type="number" min={1} max={1000000000} value={budgetInput} placeholder="不限"
            onChange={event => setBudgetInput(event.target.value)} /></label>
        </fieldset>
        <div className="model-actions">
          <button type="button" className="secondary" disabled={locked} onClick={() => void savePreferences()}>保存任务与预算</button>
          <button type="button" className="secondary" disabled={locked || !summary?.cacheEntries} onClick={() => void clearCache()}>
            清除本机缓存{summary ? `（${summary.cacheEntries}）` : ""}</button>
        </div>
      </section>}
      <section className="model-testing" aria-label={source ? "选区任务" : document ? "整篇任务" : "模型测试"}>
        {document && <>
          <p className="muted">先在本机检索全文，只把最相关的若干段落（附页码）和任务指令发送给上方服务，不发送文件或其余页面。每条引文都必须在所引段落中逐字出现。</p>
          <label>整篇任务<select value={task} disabled={locked} onChange={event => chooseTask(event.target.value as SelectionTask)}>
            <option value="question">证据问答</option><option value="extract">结构化提取</option>
          </select></label>
        </>}
        {source ? <>
          <p className="muted">运行任务会向上方服务发送第 {source.page} 页的选区原文及任务指令。</p>
          <blockquote className="model-quote">{source.excerpt}</blockquote>
          <label>选区任务<select value={task} disabled={locked} onChange={event => chooseTask(event.target.value as SelectionTask)}>
            <option value="question">证据问答</option><option value="translate">双语翻译</option><option value="extract">结构化提取</option>
          </select></label>
          <p className="muted">{settings?.hub.taskModels?.[task] ? `此任务使用指定模型「${draft.label}」。` : `此任务使用${draft.label ? `「${draft.label}」` : "上方模型"}。`}</p>
        </> : !document && <p className="muted">测试会向上方服务发送固定短提示。试用仅发送下方输入的文字。</p>}
        {(!tasked || awaitingEvidence) ? <label>{tasked ? "问题" : "试用输入"}
          <textarea rows={3} value={prompt} onChange={event => setPrompt(event.target.value)} disabled={locked} maxLength={tasked ? 2000 : 8000} />
        </label> : extracting ? <label>提取字段<input value={fieldInput} onChange={event => setFieldInput(event.target.value)} disabled={locked}
          placeholder="用顿号分隔，最多 12 个字段" /></label> : <label>译文语言<select value={targetLanguage} onChange={event => setTargetLanguage(event.target.value)} disabled={locked}>
          <option>简体中文</option><option>英语</option><option>日语</option>
        </select></label>}
        <div className="model-actions">
          {!tasked && <button className="secondary" type="button" disabled={locked} onClick={() => void run(true)}>测试连通性</button>}
          <button className="primary" type="button" disabled={locked || ((!tasked || awaitingEvidence) && !prompt.trim()) ||
            (extracting && (fields.length === 0 || fields.length > 12 || fields.some(name => [...name].length > 40)))}
            onClick={() => void run(false)}>{source ? (awaitingEvidence ? "发送问题" : extracting ? "提取选区" : "翻译选区") : document ? (extracting ? "检索并提取" : "检索并提问") : "发送试用"}</button>
          {running && <button className="secondary" type="button" onClick={() => void stop()}>取消请求</button>}
        </div>
        {status && <p className="muted" role="status">{status}</p>}
        {error && <p className="form-error" role="alert">{error}</p>}
        {answer && <pre className="model-output" aria-label={source ? "译文" : "模型输出"}>{answer}</pre>}
        {evidence && <>
          <pre className="model-output" aria-label="回答">{evidence.answer}</pre>
          <blockquote className="model-quote" aria-label="已核对的原文引用">{evidence.quote}</blockquote>
          <div><button type="button" className="secondary" onClick={source?.locate}>回到第 {source?.page} 页选区</button></div>
        </>}
        {sentPassages.length > 0 && <p className="muted">本机检索选出 {sentPassages.length} 个相关段落，来自第 {[...new Set(sentPassages.map(passage => passage.page))].sort((a, b) => a - b).join("、")} 页；请求只包含这些段落和{extracting ? "提取字段" : "问题"}。</p>}
        {documentAnswer && <>
          <pre className="model-output" aria-label="回答">{documentAnswer.answer}</pre>
          {documentAnswer.citations.map(citation => <div className="model-citation" key={`${citation.id}-${citation.quote}`}>
            <blockquote className="model-quote" aria-label={`第 ${citation.page} 页的已核对引文`}>{citation.quote}</blockquote>
            <button type="button" className="secondary" onClick={() => document?.locate(citation.page)}>转到第 {citation.page} 页</button>
          </div>)}
        </>}
        {documentExtraction && <>
          <dl className="matrix-extraction">{documentExtraction.evidence.map(item => <div key={item.field}>
            <dt>{item.field}</dt>
            <dd>{documentExtraction.fields[item.field]}
              <div className="model-citation">
                <blockquote className="model-quote" aria-label={`${item.field}：第 ${item.page} 页的已核对引文`}>{item.quote}</blockquote>
                <button type="button" className="secondary" onClick={() => document?.locate(item.page)}>转到第 {item.page} 页</button>
              </div>
            </dd>
          </div>)}</dl>
          <div><button type="button" className="secondary" disabled={saving || stored} onClick={() => void saveExtraction()}>
            {stored ? "已保存到科研矩阵" : "保存到科研矩阵"}
          </button></div>
        </>}
        {extraction && <>
          <dl className="matrix-extraction">{Object.entries(extraction.fields).map(([name, value]) => <div key={name}><dt>{name}</dt><dd>{value}</dd></div>)}</dl>
          <blockquote className="model-quote" aria-label="已核对的原文引用">{extraction.quote}</blockquote>
          <div><button type="button" className="secondary" disabled={saving || stored} onClick={() => void saveExtraction()}>
            {stored ? "已保存到科研矩阵" : "保存到科研矩阵"}
          </button></div>
        </>}
        {unverified && <p className="form-error" role="alert">{extracting ? "提取格式或原文引用未通过核对，无法保存。" : document ? "模型返回的引文未能在所引段落中逐字核对，回答未采纳。" : "模型没有返回可在选区内核对的逐字引用，回答未采纳。"}</p>}
        {usage && (usage.inputTokens !== null || usage.outputTokens !== null) && <p className="muted">词元用量 · 输入 {usage.inputTokens ?? "—"} · 输出 {usage.outputTokens ?? "—"}{lastRun?.cached ? "（缓存回答，未计入本月用量）" : ""}</p>}
        {lastRun && !lastRun.cached && lastRun.estimated && <p className="muted">服务未返回用量，本月累计按文本长度估算。</p>}
        {lastRun?.cached && <div className="model-actions"><span className="muted">此回答来自本机缓存。</span>
          <button type="button" className="secondary" disabled={locked} onClick={() => void run(false, true)}>重新生成</button></div>}
        {summary && <p className="muted">本月（{summary.month}）累计 {monthTotal(summary.usage).toLocaleString()}
          {settings?.hub.monthlyTokenBudget ? ` / ${settings.hub.monthlyTokenBudget.toLocaleString()}` : ""} 词元 · 请求 {summary.usage.requests} 次 · 缓存命中 {summary.usage.cachedRequests} 次</p>}
      </section>
    </div>
  </Dialog>;
}
