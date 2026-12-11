import { useEffect, useRef, useState } from "react";
import { ChevronDown, ChevronRight, ChevronUp, Highlighter, ListTree, PencilLine, Search, Trash2, X } from "lucide-react";
import { errorText } from "../library";
import type { Annotation, AnnotationTarget } from "./readerState";
import type { PdfDocument, PdfOutlineEntry } from "./renderer";
import type { ReaderPanelKind, useReaderFind } from "./readerFind";

const headings = { outline: "文档目录", find: "文档查找", annotations: "批注", ai: "论文助手" };

export function ReaderPanel({ kind, onClose, children, hidden }: {
  kind: ReaderPanelKind;
  onClose: () => void;
  children: React.ReactNode;
  hidden?: boolean;
}) {
  return <aside className="reader-panel" aria-label={headings[kind]} hidden={hidden}>
    <div className="reader-panel-header">
      <h3>{headings[kind]}</h3>
      <button type="button" className="icon-button" onClick={onClose} aria-label={`收起${headings[kind]}`}><X size={16} /></button>
    </div>
    {children}
  </aside>;
}

function OutlineList({ entries, onNavigate }: {
  entries: PdfOutlineEntry[];
  onNavigate: (destination: () => Promise<number>) => void;
}) {
  return <ul className="reader-outline-list">{entries.map((entry, index) =>
    <li key={index}>
      {entry.destination ? <button type="button" className="reader-result" onClick={() => onNavigate(entry.destination!)}>
        <ChevronRight size={14} /><span>{entry.title}</span>
      </button> : <span className="reader-outline-heading">{entry.title}</span>}
      {!!entry.children.length && <OutlineList entries={entry.children} onNavigate={onNavigate} />}
    </li>,
  )}</ul>;
}

export function OutlinePanel({ pdf, onPage }: { pdf: PdfDocument; onPage: (page: number) => void }) {
  const [entries, setEntries] = useState<PdfOutlineEntry[] | null>(null);
  const [error, setError] = useState("");
  const navigation = useRef(0);
  useEffect(() => {
    let active = true;
    void pdf.outline().then(entries => { if (active) setEntries(entries); })
      .catch(cause => { if (active) setError(errorText(cause)); });
    return () => { active = false; navigation.current++; };
  }, [pdf]);

  function navigate(destination: () => Promise<number>) {
    const version = ++navigation.current;
    setError("");
    void destination().then(page => { if (navigation.current === version) onPage(page); })
      .catch(cause => { if (navigation.current === version) setError(errorText(cause)); });
  }

  return <div className="reader-panel-content">
    {error && <p className="form-error" role="alert">{error}</p>}
    {entries === null && !error && <p className="muted" role="status">正在读取目录…</p>}
    {entries?.length === 0 && <div className="reader-panel-empty"><ListTree size={24} /><p>此文档 没有内置目录。</p></div>}
    {!!entries?.length && <OutlineList entries={entries} onNavigate={navigate} />}
  </div>;
}

export function FindPanel({ search, onSelect }: {
  search: ReturnType<typeof useReaderFind>;
  onSelect: (index: number) => void;
}) {
  const { draft, setDraft, find, start, stop } = search;
  const { active, hits, request, status, error } = find;
  const input = useRef<HTMLInputElement>(null);
  const selected = useRef<HTMLButtonElement>(null);
  const count = hits.length;
  const term = draft.trim();
  const canNavigate = count > 0 && term === request?.term;

  useEffect(() => { input.current?.focus({ preventScroll: true }); }, []);
  useEffect(() => {
    if (active !== null) selected.current?.scrollIntoView({ block: "nearest" });
  }, [active]);

  function step(direction: number) {
    if (!canNavigate) return;
    const current = active ?? (direction > 0 ? -1 : 0);
    onSelect((current + direction + count) % count);
  }

  let summary = count ? `${count} 处匹配` : "没有找到匹配文字";
  if (status === "scanning") summary = count ? `正在查找，已找到 ${count} 处` : "正在查找…";
  if (status === "limited") summary = `已显示前 ${count} 处匹配，请缩小查找范围。`;
  if (status === "stopped") summary = `查找已停止，已找到 ${count} 处`;
  if (status === "error") summary = count ? `已找到 ${count} 处` : "";

  return <div className="reader-panel-content">
    <form className="reader-search" onSubmit={event => {
      event.preventDefault();
      if (canNavigate && status !== "stopped" && status !== "error") step(1);
      else if (term && (term !== request?.term || status !== "scanning")) start(term);
    }}>
      <input ref={input} data-reader-search aria-label="查找文档文字" placeholder="查找文字" value={draft}
        onChange={event => setDraft(event.target.value)} maxLength={256} />
      <button className="icon-button" aria-label="在文档中查找" disabled={!term}><Search size={16} /></button>
    </form>
    {status !== "idle" && <div className="reader-find-status">
      <p className="muted reader-result-count" role="status">{summary}</p>
      {count > 0 && <div className="reader-find-steps" role="group" aria-label="浏览查找结果">
        {active !== null && <span className="muted">{active + 1}/{count}</span>}
        <button type="button" className="icon-button" onClick={() => step(-1)} disabled={!canNavigate}
          aria-label="上一个匹配" title="上一个匹配"><ChevronUp size={15} /></button>
        <button type="button" className="icon-button" onClick={() => step(1)} disabled={!canNavigate}
          aria-label="下一个匹配" title="下一个匹配"><ChevronDown size={15} /></button>
      </div>}
    </div>}
    {status === "scanning" && <button type="button" className="reader-inline-button" onClick={stop}>停止查找</button>}
    {error && <p className="form-error" role="alert">查找中断：{error}</p>}
    {count > 0 && <ul className="reader-results">{hits.map((hit, index) => <li key={`${hit.page}/${hit.occurrence}`}>
      <button className="reader-result reader-search-hit" type="button" aria-current={active === index ? "true" : undefined}
        ref={active === index ? selected : undefined} onClick={() => onSelect(index)}>
        <strong>第 {hit.page} 页 · 第 {hit.occurrence + 1} 处</strong><span>{hit.excerpt}</span>
      </button>
    </li>)}</ul>}
  </div>;
}

export function AnnotationsPanel({ annotations, target, onShow, onUpdate, onDelete }: {
  annotations: Annotation[];
  target: AnnotationTarget | null;
  onShow: (annotation: Annotation) => void;
  onUpdate: (id: string, note: string) => Promise<void>;
  onDelete: (id: string) => Promise<void>;
}) {
  const [editing, setEditing] = useState<{ id: string; note: string } | null>(null);
  const [confirm, setConfirm] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");

  async function save(id: string, note: string) {
    setPending(true);
    setError("");
    try {
      await onUpdate(id, note.trim());
      setEditing(null);
    } catch (cause) {
      setError(errorText(cause));
    } finally {
      setPending(false);
    }
  }

  async function remove(id: string) {
    setPending(true);
    setError("");
    try {
      await onDelete(id);
      setConfirm("");
      if (editing?.id === id) setEditing(null);
    } catch (cause) {
      setError(errorText(cause));
    } finally {
      setPending(false);
    }
  }

  return <div className="reader-panel-content">
    {error && <p className="form-error" role="alert">{error}</p>}
    {!annotations.length && <div className="reader-panel-empty">
      <Highlighter size={24} /><p>选择 PDF 中的文字即可添加高亮或笔记。</p>
    </div>}
    {!!annotations.length && <ul className="reader-results">{annotations.map(entry => <li key={entry.id}>
      <article className="reader-annotation" data-current={entry.id === target?.id || undefined}>
        <button className="reader-annotation-quote" type="button" onClick={() => onShow(entry)}
          title={`定位到第 ${entry.page} 页`}>
          <span>第 {entry.page} 页</span><strong>{entry.text}</strong>
        </button>
        {editing?.id === entry.id ? <form className="reader-note" onSubmit={event => {
          event.preventDefault();
          if (!pending) void save(entry.id, editing.note);
        }}>
          <textarea aria-label="批注笔记" value={editing.note} maxLength={8192} rows={3}
            onChange={event => setEditing({ id: entry.id, note: event.target.value })} placeholder="写下笔记" autoFocus />
          <div><button className="secondary" type="button" onClick={() => setEditing(null)} disabled={pending}>取消</button>
            <button className="primary" disabled={pending}>保存</button></div>
        </form> : <>
          {entry.note && <p className="reader-annotation-note">{entry.note}</p>}
          {confirm === entry.id ? <div className="reader-annotation-actions">
            <button className="secondary" type="button" onClick={() => setConfirm("")} disabled={pending}>取消</button>
            <button className="danger-button" type="button" onClick={() => void remove(entry.id)} disabled={pending}>移除批注</button>
          </div> : <div className="reader-annotation-actions">
            <button className="reader-inline-button" type="button" disabled={pending} onClick={() => {
              setError("");
              setConfirm("");
              setEditing({ id: entry.id, note: entry.note });
            }}><PencilLine size={14} />{entry.note ? "编辑笔记" : "写笔记"}</button>
            <button className="icon-button" type="button" aria-label="移除这条批注" title="移除这条批注"
              disabled={pending} onClick={() => { setError(""); setConfirm(entry.id); }}><Trash2 size={15} /></button>
          </div>}
        </>}
      </article>
    </li>)}</ul>}
  </div>;
}
