import { useCallback, useEffect, useRef, useState } from "react";
import { BookOpen, CircleAlert, CircleCheck, PanelLeft, PanelRight, Search, Upload, X } from "lucide-react";
import { BackupDialog } from "./BackupDialog";
import { ActionDialog } from "./Dialog";
import { ItemDetails, MetadataDialog } from "./ItemDetails";
import { LibraryList } from "./LibraryList";
import { Sidebar } from "./Sidebar";
import type { Theme } from "./Sidebar";
import { areaTitle, attachmentForReading, errorText, groupLabel, library } from "./library";
import type { Area, Attachment, Detail, GroupKind, Snapshot } from "./library";
import { PdfReader } from "./pdf/PdfReader";
import type { TranslationMode } from "./pdf/translationText";
import type { ReaderViewState } from "./pdf/readerFind";
import { ReadingTabs } from "./ReadingTabs";
import { removeReadingTabs } from "./readingTabsState";
import type { ReadingTabsState } from "./readingTabsState";
import { bibliography, CitationDialog, LibraryExchange } from "./LibraryExchange";
import type { BibliographyFormat } from "./LibraryExchange";
import { ZoteroMigration } from "./ZoteroMigration";
import { SyncDialog } from "./SyncDialog";
import { AccountDialog } from "./AccountDialog";
import type { AccountStatus } from "./AccountDialog";
import { ModelHubDialog } from "./ModelHubDialog";
import { MatrixDialog } from "./MatrixDialog";
import type { MatrixEntry } from "./MatrixDialog";
import { readerState } from "./pdf/readerState";
import { invoke } from "@tauri-apps/api/core";

type Modal =
  | { type: "metadata"; detail: Detail }
  | { type: "group"; kind: GroupKind; existing?: { id: number; name: string } }
  | { type: "removeGroup"; kind: GroupKind; id: number; name: string }
  | { type: "detach"; file: Attachment }
  | { type: "deleteItem"; detail: Detail }
  | { type: "citation"; text: string }
  | { type: "zotero" }
  | { type: "backup" }
  | { type: "sync" }
  | { type: "ai" }
  | { type: "account" }
  | { type: "matrix" };

type Notice = {
  error?: boolean;
  message: string;
  hint?: string;
  details?: string[];
  pdf?: { itemId: number; attachmentId: number };
};

function readTheme(): Theme {
  const saved = localStorage.getItem("scholarflow.theme");
  return saved === "dark" || saved === "light" ? saved : "system";
}

export function App() {
  const [area, setArea] = useState<Area>({ kind: "all" });
  const [query, setQuery] = useState("");
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [detail, setDetail] = useState<Detail | null>(null);
  const [selected, setSelected] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState("");
  const [detailError, setDetailError] = useState("");
  const [revision, setRevision] = useState(0);
  const [busy, setBusy] = useState(false);
  const [importing, setImporting] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [modal, setModal] = useState<Modal | null>(null);
  const [aiEnabled, setAiEnabled] = useState(false);
  const [accountEnabled, setAccountEnabled] = useState(false);
  const [account, setAccount] = useState<AccountStatus | null>(null);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [inspectorCollapsed, setInspectorCollapsed] = useState(false);
  useEffect(() => {
    let current = true;
    void invoke<boolean>("ai_enabled").then(value => {
      if (current) setAiEnabled(value);
    }).catch(() => undefined);
    void invoke<boolean>("account_enabled").then(async enabled => {
      if (!current) return;
      setAccountEnabled(enabled);
      if (!enabled) return;
      const status = await invoke<AccountStatus>("account_status");
      if (current) setAccount(status);
    }).catch(() => undefined);
    return () => { current = false; };
  }, []);
  const [showNav, setShowNav] = useState(false);
  const [{ tabs, activeReader }, setReaders] = useState<ReadingTabsState<Attachment>>({ tabs: [], activeReader: null });
  const readerViews = useRef(new Map<number, ReaderViewState>());
  const setActiveReader = useCallback((activeReader: number | null) => {
    setReaders(old => old.activeReader === activeReader ? old : { ...old, activeReader });
  }, []);
  const [readerRefresh, setReaderRefresh] = useState(0);
  const [theme, setTheme] = useState(readTheme);
  const search = useRef<HTMLInputElement>(null);
  const locked = useRef(false);
  const currentFilter = useRef({ area, query });
  const refresh = () => setRevision(value => value + 1);

  useEffect(() => {
    const system = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      document.documentElement.dataset.theme = theme === "system" ? (system.matches ? "dark" : "light") : theme;
    };
    apply();
    localStorage.setItem("scholarflow.theme", theme);
    system.addEventListener("change", apply);
    return () => system.removeEventListener("change", apply);
  }, [theme]);

  useEffect(() => {
    let current = true;
    setLoading(true);
    setLoadError("");
    if (currentFilter.current.area !== area || currentFilter.current.query !== query) {
      setSnapshot(previous => previous && { ...previous, items: [] });
      currentFilter.current = { area, query };
    }
    const timer = window.setTimeout(() => {
      void library.snapshot(area, query).then(value => {
        if (!current) return;
        setSnapshot(value);
        setSelected(previous => {
          if (value.items.some(item => item.id === previous)) return previous;
          return window.innerWidth > 680 ? (value.items[0]?.id ?? null) : null;
        });
      }).catch(cause => {
        if (current) setLoadError(errorText(cause));
      }).finally(() => {
        if (current) setLoading(false);
      });
    }, query ? 120 : 0);
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [area, query, revision]);

  useEffect(() => {
    if (selected === null) return;
    let current = true;
    setDetailError("");
    void library.detail(selected).then(value => {
      if (current) setDetail(value);
    }).catch(cause => {
      if (current) {
        setDetail(null);
        setDetailError(errorText(cause));
      }
    });
    return () => { current = false; };
  }, [selected, revision]);

  const perform = useCallback(async (operation: () => Promise<void>) => {
    if (locked.current) return;
    locked.current = true;
    setBusy(true);
    setNotice(null);
    try {
      await operation();
    } catch (cause) {
      setNotice({ error: true, message: errorText(cause) });
    } finally {
      locked.current = false;
      setBusy(false);
    }
  }, []);

  const pick = useCallback((itemId: number | null) => {
    void perform(async () => {
      setImporting(true);
      try {
        const report = await library.import(itemId);
        if (report.items.length === 0 && report.errors.length === 0) return;
        const added = report.items.filter(item => item.status === "imported");
        const repeats = report.items.length - added.length;
        const parts = [];
        if (added.length) parts.push(`已导入 ${added.length} 份文档`);
        if (repeats) parts.push(`${repeats} 份文档 已在库中`);
        if (report.errors.length) parts.push(`${report.errors.length} 个文件导入失败`);
        const single = report.items.length === 1 ? report.items[0] : undefined;
        setNotice({
          error: !!report.errors.length,
          message: parts.join(" · "),
          hint: single ? "点击右侧立即阅读，或在列表中双击、按回车随时打开" : undefined,
          details: report.errors,
          pdf: single,
        });
        if (report.items.length) {
          if (itemId === null) {
            setActiveReader(null);
            setArea({ kind: "all" });
            setQuery("");
            setSelected(added.at(-1)?.itemId ?? report.items.at(-1)?.itemId ?? null);
          }
          refresh();
        }
      } finally {
        setImporting(false);
      }
    });
  }, [perform]);

  useEffect(() => {
    function shortcut(event: KeyboardEvent) {
      if (modal || !(event.metaKey || event.ctrlKey) || event.shiftKey || event.altKey) return;
      const key = event.key.toLowerCase();
      if (key === "k") {
        event.preventDefault();
        setActiveReader(null);
        window.requestAnimationFrame(() => search.current?.focus());
      } else if (key === "o") {
        event.preventDefault();
        pick(null);
      } else if (event.key === "\\") {
        event.preventDefault();
        setSidebarCollapsed(value => !value);
      } else if (key === "i") {
        event.preventDefault();
        setInspectorCollapsed(value => !value);
      }
    }
    window.addEventListener("keydown", shortcut);
    return () => window.removeEventListener("keydown", shortcut);
  }, [modal, pick]);

  const visibleDetail = selected !== null && detail?.id === selected ? detail : null;
  const chosenGroup = area.kind === "collection" || area.kind === "tag"
    ? { kind: area.kind, id: area.id, name: areaTitle(area, snapshot) }
    : null;

  function choose(next: Area) {
    setActiveReader(null);
    setArea(next);
    setSelected(null);
    setQuery("");
    setShowNav(false);
  }

  function editLibrary(operation: () => Promise<void>) {
    void perform(async () => { await operation(); refresh(); });
  }

  function openReader(file: Attachment, translationMode?: TranslationMode) {
    const view = readerViews.current.get(file.id) ?? {};
    if (translationMode) view.translationMode = translationMode;
    readerViews.current.set(file.id, view);
    setReaders(old => ({ tabs: old.tabs.some(tab => tab.id === file.id) ? old.tabs : [...old.tabs, file], activeReader: file.id }));
    setNotice(null);
  }

  function openItemPdf(itemId: number, attachmentId?: number, translationMode?: TranslationMode) {
    void perform(async () => {
      setSelected(itemId);
      const item = await library.detail(itemId);
      openReader(attachmentForReading(item.attachments, attachmentId), translationMode);
    });
  }

  async function openMatrixSource(entry: MatrixEntry) {
    const detail = await library.detail(entry.itemId);
    const file = detail.attachments.find(attachment => attachment.id === entry.attachmentId && attachment.available);
    if (!file) throw Error("原 文档附件已移除或尚未下载。");
    const progress = await readerState.load(file.id);
    await readerState.writeProgress(file.id, { page: entry.page, zoom: progress.zoom });
    setReaderRefresh(value => value + 1);
    openReader(file);
    setModal(null);
  }

  function closeReaders(ids: number[]) {
    for (const id of ids) readerViews.current.delete(id);
    setReaders(old => removeReadingTabs(old, ids));
  }

  const activeFile = tabs.find(tab => tab.id === activeReader);

  function importReferences(format: BibliographyFormat) {
    void perform(async () => {
      const report = await bibliography.import(format);
      if (!report) return;
      setNotice({ message: `已导入 ${report.imported} 篇 · 跳过 ${report.duplicates} 篇重复文献` });
      setArea({ kind: "all" });
      setQuery("");
      setSelected(report.firstItemId);
      refresh();
    });
  }

  function exportReferences(format: BibliographyFormat) {
    const ids = snapshot?.items.map(item => item.id) ?? [];
    void perform(async () => {
      if (await bibliography.export(ids, format)) setNotice({ message: `已导出 ${ids.length} 篇文献` });
    });
  }

  function showCitation() {
    if (selected === null) return;
    void perform(async () => setModal({ type: "citation", text: await bibliography.citation(selected) }));
  }

  function changeTheme() {
    setTheme(current => current === "system" ? "light" : current === "light" ? "dark" : "system");
  }

  const mod = /Mac|iPhone|iPad/.test(navigator.platform) ? "⌘" : "Ctrl";

  return <div className={`workspace ${selected !== null ? "has-selection" : ""} ${sidebarCollapsed ? "sidebar-collapsed" : ""}`}>
    <Sidebar snapshot={snapshot} area={area} choose={choose} aiEnabled={aiEnabled} accountEnabled={accountEnabled} account={account} createGroup={kind => setModal({ type: "group", kind })}
      theme={theme} cycleTheme={changeTheme} showTool={type => { setShowNav(false); setModal({ type }); }} className={showNav ? "nav-open" : ""} />
    {showNav && <button type="button" className="nav-scrim" onClick={() => setShowNav(false)} aria-label="关闭导航" />}
    <div className="app-content">
      {!!tabs.length && <ReadingTabs tabs={tabs} active={activeReader} select={setActiveReader}
        close={id => closeReaders([id])} toggleNavigation={() => setShowNav(!showNav)}
        toggleSidebar={() => setSidebarCollapsed(value => !value)} sidebarCollapsed={sidebarCollapsed} />}
      {activeFile && <div className="reader-workspace"><PdfReader key={`${activeFile.id}/${readerRefresh}`}
        attachment={activeFile} aiEnabled={aiEnabled} openModels={() => setModal({ type: "ai" })} view={readerViews.current.get(activeFile.id)!} /></div>}
      <div className="main" hidden={!!activeFile}>
        <header className="toolbar" data-tauri-drag-region>
          <div className="toolbar-start">
            {!tabs.length && <>
              <button type="button" className="icon-button mobile-nav" onClick={() => setShowNav(!showNav)} aria-label="切换导航"><PanelLeft size={16} /></button>
              <button type="button" className="icon-button desktop-sidebar-toggle" onClick={() => setSidebarCollapsed(value => !value)}
                aria-label={sidebarCollapsed ? "展开侧栏" : "收起侧栏"} title={sidebarCollapsed ? `展开侧栏 (${mod} \\)` : `收起侧栏 (${mod} \\)`}
                aria-pressed={!sidebarCollapsed}><PanelLeft size={16} /></button>
            </>}
            <label className="search">
              <Search size={14} />
              <input ref={search} value={query} onChange={event => setQuery(event.target.value)}
                onKeyDown={event => { if (event.key === "Escape" && query) { event.preventDefault(); setQuery(""); } }}
                type="search" aria-label="搜索文献" placeholder="搜索标题、作者、年份或标签…" />
              {query ? <button type="button" className="search-clear" aria-label="清除搜索" onClick={() => { setQuery(""); search.current?.focus(); }}>
                <X size={11} />
              </button> : <kbd>{mod} K</kbd>}
            </label>
          </div>
          <div className="toolbar-actions">
            <LibraryExchange busy={busy || loading} count={snapshot?.items.length ?? 0} selected={!!visibleDetail}
              onImport={importReferences} onExport={exportReferences} onCitation={showCitation}
              onMigrate={() => setModal({ type: "zotero" })} />
            <button type="button" className="primary import-button" aria-label={importing ? "正在导入" : "导入文档"} disabled={busy} onClick={() => pick(null)}
              title={`${mod} O`}>
              {importing ? <span className="spinner small" /> : <Upload size={14} />}
              <span>{importing ? "正在导入…" : "导入文档"}</span>
            </button>
            <span className="toolbar-divider desktop-inspector-toggle" aria-hidden="true" />
            <button type="button" className="icon-button desktop-inspector-toggle" onClick={() => setInspectorCollapsed(value => !value)}
              aria-label={inspectorCollapsed ? "展开详情栏" : "收起详情栏"} title={inspectorCollapsed ? `展开详情栏 (${mod} I)` : `收起详情栏 (${mod} I)`}
              aria-pressed={!inspectorCollapsed}><PanelRight size={16} /></button>
          </div>
        </header>
        <div className={`panes ${inspectorCollapsed ? "inspector-collapsed" : ""}`}>
          <LibraryList snapshot={snapshot} area={area} query={query} clearQuery={() => setQuery("")} selected={selected} select={id => { setSelected(id); setInspectorCollapsed(false); }} read={openItemPdf} translate={aiEnabled ? (id, mode) => openItemPdf(id, undefined, mode) : undefined} loadError={loadError}
            loading={loading} refresh={refresh} importing={busy} pick={() => pick(null)}
            rename={() => { if (chosenGroup) setModal({ type: "group", kind: chosenGroup.kind, existing: chosenGroup }); }}
            remove={() => { if (chosenGroup) setModal({ type: "removeGroup", ...chosenGroup }); }} />
          <ItemDetails
            className={selected !== null ? "detail-open" : ""} detail={visibleDetail} snapshot={snapshot} busy={busy}
            error={detailError} selected={selected !== null} edit={() => { if (visibleDetail) setModal({ type: "metadata", detail: visibleDetail }); }}
            favorite={() => {
              if (visibleDetail) editLibrary(() => library.favorite(visibleDetail.id, !visibleDetail.favorite));
            }}
            preview={openReader} add={() => { if (selected !== null) pick(selected); }}
            open={file => void perform(() => library.openPdf(file.id))}
            exportCopy={file => void perform(async () => {
              if (await library.exportPdf(file)) setNotice({ message: "已导出文档副本" });
            })}
            detach={file => setModal({ type: "detach", file })}
            remove={() => { if (visibleDetail) setModal({ type: "deleteItem", detail: visibleDetail }); }} assign={(kind, group, assigned) => {
              if (visibleDetail) editLibrary(() => library.setGroup(kind, group.id, visibleDetail.id, assigned));
            }} back={() => setSelected(null)} refresh={refresh} />
        </div>
      </div>
    </div>
    {notice && <div className={`toast ${notice.error ? "toast-error" : ""}`}>
      {notice.error ? <CircleAlert size={18} /> : <CircleCheck size={18} />}
      <div className="toast-body" role={notice.error ? "alert" : "status"}>
        <strong>{notice.message}</strong>
        {notice.hint && <span className="toast-hint">{notice.hint}</span>}
        {!!notice.details?.length && <ul>{notice.details.map((message, index) => <li key={index}>{message}</li>)}</ul>}
      </div>
      {notice.pdf && <button className="primary toast-read" type="button" disabled={busy}
        onClick={() => { if (notice.pdf) openItemPdf(notice.pdf.itemId, notice.pdf.attachmentId); }}>
        <BookOpen size={14} />立即阅读
      </button>}
      <button type="button" className="icon-button" onClick={() => setNotice(null)} aria-label="关闭提示"><X size={16} /></button>
    </div>}
    {modal?.type === "matrix" && <MatrixDialog close={() => setModal(null)} openSource={openMatrixSource} />}
    {modal && modal.type !== "matrix" && <LibraryModal modal={modal} close={() => setModal(null)} refresh={refresh} choose={choose}
      onDetached={closeReaders}
      accountChanged={setAccount} theme={theme} setTheme={setTheme} accountEnabled={accountEnabled}
      onDeleted={() => setSelected(null)} />}
  </div>;
}

function LibraryModal({ modal, close, refresh, choose, onDetached, onDeleted, accountChanged, theme, setTheme, accountEnabled }: {
  modal: Exclude<Modal, { type: "matrix" }>; close: () => void; refresh: () => void; choose: (area: Area) => void; onDetached: (ids: number[]) => void;
  onDeleted: () => void; accountChanged: (status: AccountStatus) => void; theme: Theme; setTheme: (theme: Theme) => void; accountEnabled: boolean;
}) {
  if (modal.type === "citation") return <CitationDialog citation={modal.text} close={close} />;
  if (modal.type === "backup") return <BackupDialog close={close} />;
  if (modal.type === "sync") return <SyncDialog close={close} refresh={refresh} />;
  if (modal.type === "ai") return <ModelHubDialog close={close} />;
  if (modal.type === "account") return <AccountDialog close={close} refresh={refresh} changed={accountChanged} theme={theme} setTheme={setTheme} accountEnabled={accountEnabled} />;
  if (modal.type === "zotero") return <ZoteroMigration onClose={close} onChanged={refresh} />;
  if (modal.type === "metadata") return <MetadataDialog detail={modal.detail} onClose={close} save={async metadata => {
    await library.update(modal.detail.id, metadata);
    refresh();
  }} />;
  if (modal.type === "group") {
    const label = groupLabel(modal.kind);
    return <ActionDialog title={modal.existing ? `重命名${label}` : `新建${label}`} onClose={close}
      submitLabel={modal.existing ? "保存" : "创建"} onSubmit={async data => {
        const name = String(data.get("name") ?? "");
        if (modal.existing) {
          await library.renameGroup(modal.kind, modal.existing.id, name);
        } else {
          const id = await library.addGroup(modal.kind, name);
          choose({ kind: modal.kind, id });
        }
        refresh();
      }}>
      <label>{label}名称<input name="name" defaultValue={modal.existing?.name} maxLength={80} required data-dialog-focus /></label>
    </ActionDialog>;
  }
  if (modal.type === "removeGroup") return <ActionDialog title={`移除${groupLabel(modal.kind)}`} onClose={close}
    submitLabel="移除" destructive onSubmit={async () => {
      await library.removeGroup(modal.kind, modal.id);
      choose({ kind: "all" });
      refresh();
    }}><p>移除「{modal.name}」？其中的文献仍可在所有文献中找到。</p></ActionDialog>;
  if (modal.type === "deleteItem") return <ActionDialog title="删除文献" onClose={close} submitLabel="删除文献" destructive
    onSubmit={async () => {
      await library.deleteItem(modal.detail.id);
      onDetached(modal.detail.attachments.map(file => file.id));
      onDeleted();
      refresh();
    }}>
    <p>删除「{modal.detail.metadata.title}」及其分类与附件关联？已同步的副本会在下次同步时一并删除；若对方已修改此文献，会保留并显示为冲突。库内 文档内容、阅读位置和批注仍保留。</p>
  </ActionDialog>;
  return <ActionDialog title="移除 文档附件" onClose={close} submitLabel="移除附件" destructive onSubmit={async () => {
    await library.removeAttachment(modal.file.id);
    onDetached([modal.file.id]);
    refresh();
  }}><p>从这篇文献中移除「{modal.file.filename}」？原始文件会留在原处。</p></ActionDialog>;
}
