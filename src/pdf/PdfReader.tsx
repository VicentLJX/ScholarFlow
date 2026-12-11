import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ArrowUpRight, ChevronLeft, ChevronRight, FileSearch, FileWarning, Highlighter, ListTree, Lock, Maximize, MessageSquareText, Minus, Plus, Search, Sparkles } from "lucide-react";
import { errorText, library } from "../library";
import { ModelHubDialog } from "../ModelHubDialog";
import type { Attachment } from "../library";
import { PdfPage } from "./PdfPage";
import type { PageNavigation, PageSelection } from "./PdfPage";
import { AnnotationsPanel, FindPanel, OutlinePanel, ReaderPanel } from "./ReaderPanel";
import { useReaderFind } from "./readerFind";
import type { ReaderPanelKind, ReaderViewState } from "./readerFind";
import { readerState } from "./readerState";
import type { Annotation, AnnotationTarget, HighlightDraft, ReadingOffset, ReadingProgress } from "./readerState";
import type { PdfDocument } from "./renderer";
import { usePaperTranslation } from "./paperTranslation";
import { PaperChat } from "./PaperChat";
import { documentText } from "./pageText";
import type { SaveOutcome } from "./retrieval";
import "./reader.css";

type ReaderProps = { attachment: Attachment; aiEnabled: boolean; openModels: () => void; view: ReaderViewState };

export function PdfReader(props: ReaderProps) {
  return <ReaderWorkspace key={props.attachment.id} {...props} />;
}

const defaultProgress: ReadingProgress = { page: 1, zoom: null };

function ReaderWorkspace({ attachment, aiEnabled, openModels, view }: ReaderProps) {
  const { id, byteSize } = attachment;
  const [pdf, setPdf] = useState<PdfDocument | null>(null);
  const [progress, setProgress] = useState(defaultProgress);
  const [navigation, setNavigation] = useState<PageNavigation>({ page: 1, version: 0 });
  const [pageInput, setPageInput] = useState("1");
  const [scale, setScale] = useState(1);
  const [panel, setPanel] = useState<ReaderPanelKind | null>(view.panel === undefined ? (aiEnabled ? "ai" : null) : view.panel);
  const search = useReaderFind(pdf, view);
  useLayoutEffect(() => { view.panel = panel; }, [panel, view]);
  const [annotations, setAnnotations] = useState<Annotation[]>([]);
  const [selection, setSelection] = useState<PageSelection | null>(null);
  const [target, setTarget] = useState<AnnotationTarget | null>(null);
  const [source, setSource] = useState<{ page: number; draft: HighlightDraft } | null>(null);
  const [sourceFocus, setSourceFocus] = useState<{ page: number; quads: HighlightDraft["quads"] } | null>(null);
  const [creating, setCreating] = useState(false);
  const [asking, setAsking] = useState(false);
  const pageTexts = useRef<Promise<string[]> | null>(null);
  const [openError, setOpenError] = useState<{ message: string; passwordRequired: boolean } | null>(null);
  const [openAttempt, setOpenAttempt] = useState(0);
  const nextPassword = useRef<string>(undefined);
  const [progressError, setProgressError] = useState("");
  const [actionError, setActionError] = useState("");
  const latest = useRef(defaultProgress);
  const scrollSave = useRef(0);
  const pageInputId = useRef<HTMLInputElement>(null);
  const root = useRef<HTMLElement>(null);
  const { page, zoom } = progress;
  const [translationMode, setTranslationMode] = useState(view.translationMode);
  const translation = usePaperTranslation(pdf, page, translationMode);
  useLayoutEffect(() => { view.translationMode = translationMode; }, [view, translationMode]);

  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    const password = nextPassword.current;
    nextPassword.current = undefined;
    let active: PdfDocument | null = null;
    async function open() {
      const readState = readerState.load(id).catch(cause => {
        if (!signal.aborted) setProgressError(`无法读取阅读记录：${errorText(cause)}`);
        return { ...defaultProgress, annotations: [] };
      });
      try {
        const { pdfjsRenderer } = await import("./pdfjs");
        signal.throwIfAborted();
        active = await pdfjsRenderer.load({
          byteLength: byteSize,
          read: (offset, length) => invoke<ArrayBuffer>("read_pdf_range", { id, offset, length }),
        }, signal, password);
        if (signal.aborted) {
          void active.close().catch(() => undefined);
          return;
        }
        if (active.pageCount < 1) throw new Error("此文档 没有可阅读的页面。");
        const state = await readState;
        if (signal.aborted) return;
        const page = Math.max(1, Math.min(state.page, active.pageCount));
        const restored = { page, zoom: state.zoom, position: page === state.page ? state.position : null };
        latest.current = restored;
        setProgress(restored);
        setNavigation({ page, version: 0, position: restored.position });
        setPageInput(String(restored.page));
        setAnnotations(state.annotations);
        setPdf(active);
      } catch (cause) {
        if (signal.aborted) return;
        if (active) void active.close().catch(() => undefined);
        const kind = cause instanceof Error ? cause.name : "";
        if (kind === "PasswordException") {
          setOpenError({ passwordRequired: true,
            message: password === undefined ? "请输入打开此文档 所需的密码。" : "密码不正确，请重试。" });
        } else {
          setOpenError({ passwordRequired: false,
            message: kind === "InvalidPDFException" ? "此文件可能已损坏或不完整。" : errorText(cause) });
        }
      }
    }
    void open();
    return () => {
      controller.abort();
      if (active) void active.close().catch(() => undefined);
    };
  }, [id, byteSize, openAttempt]);

  function retryOpen(password?: string) {
    nextPassword.current = password;
    setOpenError(null);
    setActionError("");
    setOpenAttempt(attempt => attempt + 1);
  }

  function openInSystem() {
    setActionError("");
    void library.openPdf(id).catch(cause => setActionError(`系统阅读器无法打开文档：${errorText(cause)}`));
  }

  const persist = useCallback(() => {
    window.clearTimeout(scrollSave.current);
    scrollSave.current = 0;
    const next = latest.current;
    setProgressError("");
    void readerState.writeProgress(id, next).catch(cause => {
      if (latest.current === next) setProgressError(`无法保存阅读位置：${errorText(cause)}`);
    });
  }, [id]);

  useEffect(() => {
    const flush = () => { if (scrollSave.current) persist(); };
    window.addEventListener("pagehide", flush);
    return () => {
      window.removeEventListener("pagehide", flush);
      flush();
    };
  }, [persist]);

  function save(next: ReadingProgress) {
    latest.current = next;
    setProgress(next);
    persist();
  }

  const scrollPosition = useCallback((page: number, position: ReadingOffset) => {
    const previous = latest.current;
    if (previous.page === page && previous.position?.x === position.x && previous.position.y === position.y) return;
    latest.current = { ...previous, page, position };
    if (previous.page !== page) {
      setProgress(latest.current);
      const field = pageInputId.current;
      if (field?.ownerDocument.activeElement !== field) setPageInput(String(page));
    }
    if (!scrollSave.current) scrollSave.current = window.setTimeout(persist, 160);
  }, [persist]);

  function clearSelection() {
    const active = root.current?.ownerDocument.getSelection();
    if (active && root.current?.contains(active.anchorNode)) active.removeAllRanges();
    setSelection(null);
  }

  function goTo(nextPage: number, highlight?: AnnotationTarget, find = false) {
    if (!pdf || !Number.isSafeInteger(nextPage) || nextPage < 1 || nextPage > pdf.pageCount) return;
    setPageInput(String(nextPage));
    setTarget(highlight ?? null);
    setSourceFocus(null);
    setNavigation(old => ({ page: nextPage, version: old.version + 1, find }));
    clearSelection();
    if (nextPage !== latest.current.page || latest.current.position) {
      save({ ...latest.current, page: nextPage, position: null });
    }
  }

  function selectMatch(index: number) {
    const hit = search.find.hits[index];
    if (!hit) return;
    search.select(index);
    goTo(hit.page, undefined, true);
  }

  function changeZoom(next: number | null) {
    if (latest.current.zoom === next) return;
    clearSelection();
    save({ ...latest.current, zoom: next });
  }

  const currentZoom = zoom ?? scale;
  const zoomBy = (factor: number) => changeZoom(Math.max(0.25, Math.min(4, Math.round(currentZoom * factor * 100) / 100)));

  function loadDocumentText() {
    if (!pdf) return Promise.reject(new Error("文档正在打开。"));
    pageTexts.current ??= documentText(pdf, new AbortController().signal)
      .catch(cause => { pageTexts.current = null; throw cause; });
    return pageTexts.current;
  }

  function togglePanel(kind: ReaderPanelKind) {
    setPanel(panel === kind ? null : kind);
  }

  async function highlight() {
    if (!selection || creating) return;
    const { page: selectedPage, draft } = selection;
    if (draft.quads.length > 256 || [...draft.text].length > 8192) {
      setActionError("选中的文字过多，请缩小选区后再添加高亮。");
      return;
    }
    setActionError("");
    setCreating(true);
    try {
      const entry = await readerState.create(id, selectedPage, draft);
      setAnnotations(entries => [...entries, entry]);
      setPanel("annotations");
      clearSelection();
      setTarget({ id: entry.id });
    } catch (cause) {
      setActionError(`无法添加高亮：${errorText(cause)}`);
    } finally {
      setCreating(false);
    }
  }

  async function updateNote(annotationId: string, note: string) {
    await readerState.update(id, annotationId, note);
    setAnnotations(entries => entries.map(entry => entry.id === annotationId ? { ...entry, note } : entry));
  }

  async function deleteAnnotation(annotationId: string) {
    await readerState.delete(id, annotationId);
    setAnnotations(entries => entries.filter(entry => entry.id !== annotationId));
    setTarget(current => current?.id === annotationId ? null : current);
  }

  const activeAnnotation = target ? annotations.find(entry => entry.id === target.id) : undefined;
  const focus = sourceFocus?.quads[0] ? { page: sourceFocus.page, quad: sourceFocus.quads[0] }
    : activeAnnotation?.quads[0] ? { page: activeAnnotation.page, quad: activeAnnotation.quads[0] } : null;
  const match = panel === "find" && search.find.active !== null ? search.find.hits[search.find.active] : null;

  return <section className="reader-workspace" ref={root} aria-label="文档阅读器" onKeyDownCapture={event => {
    if (!pdf) return;
    const isEditable = event.target instanceof Element && event.target.closest("input, textarea, select, [contenteditable='true']");
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "f") {
      event.preventDefault();
      event.stopPropagation();
      if (panel === "find") root.current?.querySelector<HTMLInputElement>("[data-reader-search]")?.focus();
      else setPanel("find");
      return;
    }
    if ((event.metaKey || event.ctrlKey) && !event.shiftKey && !event.altKey) {
      if (event.key === "=" || event.key === "+") {
        event.preventDefault();
        zoomBy(1.25);
        return;
      }
      if (event.key === "-") {
        event.preventDefault();
        zoomBy(0.8);
        return;
      }
      if (event.key === "0") {
        event.preventDefault();
        changeZoom(null);
        return;
      }
    }
    if (!isEditable && !event.metaKey && !event.ctrlKey && !event.altKey) {
      if (event.key === "ArrowLeft" && page > 1) {
        event.preventDefault();
        goTo(page - 1);
      } else if (event.key === "ArrowRight" && page < pdf.pageCount) {
        event.preventDefault();
        goTo(page + 1);
      }
    }
  }}>
    <div className="reader-toolbar" role="group" aria-label="PDF 阅读操作">
      <div className="reader-tool-group" role="group" aria-label="页面">
        <button className="icon-button" type="button" disabled={!pdf || page <= 1} onClick={() => goTo(page - 1)}
          aria-label="上一页" title="上一页 (←)"><ChevronLeft size={16} /></button>
        <form className="reader-page-form" onSubmit={event => {
          event.preventDefault();
          if (pageInputId.current?.checkValidity() && /^[0-9]+$/.test(pageInput)) {
            goTo(Number(pageInput));
            root.current?.querySelector<HTMLElement>(".reader-scroll")?.focus({ preventScroll: true });
          }
        }}>
          <input ref={pageInputId} disabled={!pdf} type="text" inputMode="numeric" pattern="[0-9]+" required maxLength={8}
            aria-label="跳转页码" value={pageInput} onFocus={event => event.target.select()} onBlur={event => { event.target.setCustomValidity(""); setPageInput(String(latest.current.page)); }}
            onChange={event => {
              event.target.setCustomValidity("");
              const value = event.target.value;
              if (value && pdf && (!/^[0-9]+$/.test(value) || Number(value) < 1 || Number(value) > pdf.pageCount)) {
                event.target.setCustomValidity(`请输入 1 至 ${pdf.pageCount} 之间的页码。`);
              }
              setPageInput(value);
            }} />
          <span aria-hidden="true">/</span><span aria-label={`共 ${pdf?.pageCount ?? 0} 页`}>{pdf?.pageCount ?? "–"}</span>
        </form>
        <button className="icon-button" type="button" disabled={!pdf || page >= pdf.pageCount} onClick={() => goTo(page + 1)}
          aria-label="下一页" title="下一页 (→)"><ChevronRight size={16} /></button>
      </div>

      <div className="reader-tool-group" role="group" aria-label="缩放">
        <button className="icon-button" type="button" disabled={!pdf || currentZoom <= 0.25} onClick={() => zoomBy(0.8)}
          aria-label="缩小" title="缩小 (⌘-)"><Minus size={15} /></button>
        <button className="reader-zoom-label" type="button" disabled={!pdf} onClick={() => changeZoom(1)}
          aria-label="恢复到实际大小" title="恢复到 100%">{Math.round(currentZoom * 100)}%</button>
        <button className="icon-button" type="button" disabled={!pdf || currentZoom >= 4} onClick={() => zoomBy(1.25)}
          aria-label="放大" title="放大 (⌘+)"><Plus size={15} /></button>
        <button className="icon-button" type="button" disabled={!pdf} onClick={() => changeZoom(null)} aria-pressed={zoom === null}
          aria-label="适应宽度" title="适应宽度 (⌘0)"><Maximize size={14} /></button>
      </div>

      <button className={`reader-highlight-button ${selection ? "is-ready" : ""}`} type="button" disabled={!selection || creating}
        onMouseDown={event => event.preventDefault()} onClick={() => void highlight()}
        title={selection ? "高亮选中文字" : "先在页面中拖选文字，再点击高亮"}>
        <Highlighter size={15} /><span>高亮</span>
      </button>

      <div className="reader-toolbar-spacer" />

      {aiEnabled && <div className="reader-tool-group reader-ai-group" role="group" aria-label="论文助手">
        <button className="reader-panel-toggle" type="button" disabled={!pdf} aria-pressed={panel === "ai"} onClick={() => togglePanel("ai")}
          aria-label="论文助手" title="展开或收起论文助手">
          <FileSearch size={14} /><span>论文助手</span>
        </button>
        <button className="reader-panel-toggle" type="button" disabled={!selection}
          onMouseDown={event => event.preventDefault()} onClick={() => {
            if (!selection) return;
            if (new TextEncoder().encode(selection.draft.text).length > 12_000 || selection.draft.quads.length > 256) {
              setActionError("所选文字过多，请缩小选区后再使用智能工具。");
              return;
            }
            setActionError("");
            setSource(selection);
          }} aria-label="选区智能工具" title="先选中文字，再对选区提问、翻译或提取">
          <Sparkles size={14} /><span>选区工具</span>
        </button>
      </div>}

      <div className="reader-tool-group reader-view-tools" role="group" aria-label="目录、查找与批注">
        <button className="reader-panel-toggle" type="button" disabled={!pdf} onClick={() => togglePanel("outline")} aria-pressed={panel === "outline"}
          aria-label="文档目录" title="文档目录">
          <ListTree size={15} /><span>目录</span>
        </button>
        <button className="reader-panel-toggle" type="button" disabled={!pdf} onClick={() => togglePanel("find")} aria-pressed={panel === "find"}
          aria-label="全文查找" title="全文查找 (⌘F)">
          <Search size={14} /><span>查找</span>
        </button>
        <button className="reader-panel-toggle" type="button" disabled={!pdf} onClick={() => togglePanel("annotations")} aria-pressed={panel === "annotations"}
          aria-label="批注" title="批注">
          <MessageSquareText size={14} /><span>批注</span>
          {annotations.length > 0 && <span className="reader-badge">{annotations.length}</span>}
        </button>
      </div>

      <button className="icon-button reader-external" type="button" onClick={openInSystem}
        aria-label="用系统阅读器打开" title="用系统阅读器打开"><ArrowUpRight size={16} /></button>
    </div>

    {(progressError || actionError) && <div className="reader-alerts" role="alert">
      {progressError && <p>{progressError}</p>}{actionError && <p>{actionError}</p>}
    </div>}

    {translationMode && <div className="reader-translation-bar">
      <label>翻译视图<select value={translationMode} onChange={event => setTranslationMode(event.target.value === "parallel" ? "parallel" : "translated")}>
        <option value="translated">单译文</option><option value="parallel">双语对照</option>
      </select></label>
      {translationMode === "parallel" && <span>左：原文　右：译文</span>}
      <span className="muted" role="status">{translation.error || translation.status || "参考文献和无法保持位置的文字保留原文。"}</span>
      {translation.error && <><button className="reader-inline-button" type="button" onClick={translation.retry}>重试</button>
        <button className="reader-inline-button" type="button" onClick={openModels}>模型设置</button></>}
      <button className="reader-inline-button" type="button" onClick={() => setTranslationMode(undefined)}>退出翻译</button>
    </div>}
    <div className={`reader-layout${panel && pdf ? " has-reader-panel" : ""}`}>
      {pdf ? <PdfPage pdf={pdf} currentPage={page} navigation={navigation} zoom={zoom} annotations={annotations}
        activeAnnotation={target?.id} focus={focus} onScale={setScale} onSelection={setSelection} onPosition={scrollPosition}
        sourceFocus={sourceFocus} match={match} term={search.find.request?.term}
        translationMode={translationMode} translations={translation.pages} />
        : <div className="reader-message">
          {openError ? <div className="reader-message-card">
            <div className={`reader-message-icon ${openError.passwordRequired ? "" : "is-error"}`}>
              {openError.passwordRequired ? <Lock size={24} aria-hidden="true" /> : <FileWarning size={24} aria-hidden="true" />}
            </div>
            <strong>{openError.passwordRequired ? "文档受密码保护" : "无法打开文档"}</strong>
            <p role="alert">{openError.message}</p>
            {openError.passwordRequired && <form className="reader-unlock" onSubmit={event => {
              event.preventDefault();
              const password = new FormData(event.currentTarget).get("password");
              if (typeof password === "string" && password) retryOpen(password);
            }}>
              <input name="password" type="password" required aria-label="文档打开密码" placeholder="输入打开密码" autoComplete="off" autoFocus />
              <button className="primary" type="submit">解锁文档</button>
            </form>}
            <div className="reader-recovery">
              {!openError.passwordRequired && <button className="secondary" type="button" onClick={() => retryOpen()}>重试</button>}
              <button className="secondary" type="button" onClick={openInSystem}><ArrowUpRight size={14} />用系统阅读器打开</button>
            </div>
          </div> : <div className="reader-message-card">
            <span className="spinner" aria-hidden="true" />
            <p role="status">正在打开文档…</p>
          </div>}
        </div>}
      {pdf && aiEnabled && <ReaderPanel kind="ai" hidden={panel !== "ai"} onClose={() => setPanel(null)}>
        <PaperChat view={view} active={panel === "ai"} pages={loadDocumentText} locate={citationPage => {
            if (translationMode === "translated") setTranslationMode("parallel");
            goTo(citationPage);
          }}
          settings={openModels} extract={() => setAsking(true)} />
      </ReaderPanel>}
      {pdf && panel && panel !== "ai" && <ReaderPanel kind={panel} onClose={() => setPanel(null)}>
        {panel === "outline" && <OutlinePanel pdf={pdf} onPage={goTo} />}
        {panel === "find" && <FindPanel search={search} onSelect={selectMatch} />}
        {panel === "annotations" && <AnnotationsPanel annotations={annotations} target={target}
          onShow={entry => goTo(entry.page, { id: entry.id })} onUpdate={updateNote} onDelete={deleteAnnotation} />}
      </ReaderPanel>}
    </div>

    {asking && pdf && <ModelHubDialog close={() => setAsking(false)} initialTask="extract" document={{
      pages: loadDocumentText,
      locate: target => { setAsking(false); goTo(target); },
      save: ({ fields, evidence }) => {
        const [first] = evidence;
        return invoke<SaveOutcome>("save_matrix_entry", { draft: {
          attachmentId: id, page: first.page, excerpt: first.excerpt, quote: first.quote, fields,
          evidence: evidence.map(({ field, page: cited, excerpt, quote }) => ({ field, page: cited, excerpt, quote })),
        } });
      },
    }} />}
    {source && <ModelHubDialog close={() => setSource(null)} source={{ page: source.page, excerpt: source.draft.text,
      save: entry => invoke("save_matrix_entry", { draft: { attachmentId: id, page: source.page, excerpt: source.draft.text, ...entry } }),
      locate: () => {
        goTo(source.page);
        root.current?.ownerDocument.getSelection()?.removeAllRanges();
        setSourceFocus({ page: source.page, quads: source.draft.quads });
        setSource(null);
      },
    }} />}
  </section>;
}
