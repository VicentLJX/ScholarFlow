import { useEffect, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { errorText, library } from "./library";
import type { Item } from "./library";
import { profileFor } from "./aiTasks";
import type { TaskModels } from "./aiTasks";
import { defaultFields } from "./pdf/evidence";
import { attachmentText } from "./pdf/pageText";
import { extractAll, outcomeText } from "./pdf/retrieval";
import type { BatchOutcome, SaveOutcome } from "./pdf/retrieval";

type Profile = { id: string; label: string };
type Hub = { profiles: Profile[]; defaultId: string | null; taskModels?: TaskModels };

const newId = () => crypto.randomUUID();

/** Runs whole-document extraction over several library items and saves verified results to the matrix. */
export function BatchExtractPanel({ onBusy, onSaved }: { onBusy: (busy: boolean) => void; onSaved: () => void }) {
  const [items, setItems] = useState<Item[] | null>(null);
  const [profile, setProfile] = useState<Profile | null | undefined>(undefined);
  const [chosen, setChosen] = useState<number[]>([]);
  const [fieldInput, setFieldInput] = useState(defaultFields.join("、"));
  const [outcomes, setOutcomes] = useState<Record<number, BatchOutcome | "running" | undefined>>({});
  const [running, setRunning] = useState(false);
  const [error, setError] = useState("");
  const stop = useRef(false);
  const request = useRef<string | null>(null);
  const abort = useRef<AbortController | null>(null);

  useEffect(() => {
    let current = true;
    void Promise.all([
      library.snapshot({ kind: "all" }, ""),
      invoke<{ hub: Hub }>("list_models"),
    ]).then(([snapshot, settings]) => {
      if (!current) return;
      setItems(snapshot.items.filter(item => item.attachmentCount > 0));
      setProfile(profileFor(settings.hub, "extract") ?? null);
    }).catch(cause => { if (current) setError(errorText(cause)); });
    return () => {
      current = false;
      stop.current = true;
      abort.current?.abort();
      if (request.current) void invoke("cancel_model", { requestId: request.current }).catch(() => undefined);
    };
  }, []);

  const fields = [...new Set(fieldInput.split(/[、，,\n]/u).map(value => value.trim()).filter(Boolean))];
  const fieldsValid = fields.length > 0 && fields.length <= 12 && fields.every(name => [...name].length <= 40);
  const selected = items?.filter(item => chosen.includes(item.id)) ?? [];
  const finished = Object.values(outcomes).filter((outcome): outcome is BatchOutcome => Boolean(outcome) && outcome !== "running");
  const done = finished.length;
  const saved = finished.filter(outcome => outcome.status === "saved").length;

  async function start() {
    if (running || !profile || !selected.length || !fieldsValid) return;
    const settings = await invoke<{ hub: Hub & { profiles: (Profile & Record<string, unknown>)[] } }>("list_models").catch(cause => {
      setError(errorText(cause)); return null;
    });
    const current = settings && profileFor(settings.hub, "extract");
    if (!current) { setError("请先在「模型设置」中保存模型。"); return; }
    stop.current = false;
    abort.current = new AbortController();
    const signal = abort.current.signal;
    setRunning(true); onBusy(true); setError("");
    setOutcomes(Object.fromEntries(selected.map(item => [item.id, undefined])));
    let wrote = false;
    try {
      await extractAll(selected, fields, item => {
        let attachmentId = 0;
        return {
          pages: async () => {
            const detail = await library.detail(item.id);
            const file = detail.attachments.find(attachment => attachment.available);
            if (!file) throw new Error("没有可用的本机文档。");
            attachmentId = file.id;
            return attachmentText(file, signal);
          },
          ask: async (prompt, fresh) => {
            if (stop.current) throw new Error("已停止。");
            const requestId = newId();
            request.current = requestId;
            try {
              return await invoke<{ text: string; cached: boolean }>("run_model", {
                requestId, profile: current, key: "", prompt, probe: false, fresh, output: new Channel<string>(),
              });
            } finally { request.current = null; }
          },
          save: async ({ fields: values, evidence }) => {
            const [first] = evidence;
            const outcome = await invoke<SaveOutcome>("save_matrix_entry", { draft: {
              attachmentId, page: first.page, excerpt: first.excerpt, quote: first.quote, fields: values,
              evidence: evidence.map(({ field, page, excerpt, quote }) => ({ field, page, excerpt, quote })),
            } });
            wrote = true;
            return outcome;
          },
        };
      }, (item, outcome) => setOutcomes(previous => ({ ...previous, [item.id]: outcome })), () => stop.current);
    } finally {
      abort.current = null;
      setRunning(false); onBusy(false);
      if (wrote) onSaved();
    }
  }

  async function halt() {
    stop.current = true;
    abort.current?.abort();
    if (request.current) {
      try { await invoke("cancel_model", { requestId: request.current }); }
      catch (cause) { setError(errorText(cause)); }
    }
  }

  return <section className="batch-extract" aria-label="批量提取">
    <p className="muted">对勾选的文献逐篇运行整篇结构化提取。每篇只发送本机检索出的段落和字段名，每个字段的引文都通过逐字核对后才自动保存到矩阵；未通过的不保存。已有整篇提取记录的文献会更新原记录：重新提取的字段被替换，其余字段保留。</p>
    {profile === null && <p className="form-error" role="alert">还没有可用的模型。请先在「模型设置」中保存模型。</p>}
    {profile && <p className="muted">使用模型「{profile.label}」（结构化提取任务）。每篇计入本月用量与预算。</p>}
    {error && <p className="form-error" role="alert">{error}</p>}
    <label>提取字段<input value={fieldInput} onChange={event => setFieldInput(event.target.value)} disabled={running}
      placeholder="用顿号分隔，最多 12 个字段" /></label>
    {!items && !error && <p className="muted" role="status">正在读取文献…</p>}
    {items?.length === 0 && <p className="muted">文献库中还没有带文档附件的文献。</p>}
    {!!items?.length && <>
      <label className="batch-all"><input type="checkbox" disabled={running} checked={chosen.length === items.length}
        onChange={event => setChosen(event.target.checked ? items.map(item => item.id) : [])} />全选（{chosen.length}/{items.length}）</label>
      <ul className="batch-list">{items.map(item => <li key={item.id}>
        <label><input type="checkbox" disabled={running} checked={chosen.includes(item.id)}
          onChange={event => setChosen(previous => event.target.checked ? [...previous, item.id] : previous.filter(id => id !== item.id))} />
          <span>{item.title}{item.year ? `（${item.year}）` : ""}</span></label>
        {item.id in outcomes && <span className={`batch-status${outcomes[item.id] && outcomes[item.id] !== "running" && (outcomes[item.id] as BatchOutcome).status !== "saved" ? " batch-problem" : ""}`}
          role="status">{outcomeText(outcomes[item.id])}</span>}
      </li>)}</ul>
    </>}
    <div className="model-actions">
      <button type="button" className="primary" disabled={running || !profile || !selected.length || !fieldsValid}
        onClick={() => void start()}>开始批量提取（{selected.length} 篇）</button>
      {running && <button type="button" className="secondary" onClick={() => void halt()}>停止</button>}
      {Object.keys(outcomes).length > 0 && <span className="muted" role="status">已完成 {done}/{Object.keys(outcomes).length} 篇，写入矩阵 {saved} 篇。</span>}
    </div>
  </section>;
}
