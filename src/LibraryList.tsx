import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowDownWideNarrow, BookOpen, FolderOpen, Pencil, Search, Star, Trash2, Upload, X } from "lucide-react";
import type { TranslationMode } from "./pdf/translationText";
import type { Area, Item, Snapshot } from "./library";
import { areaTitle, groupLabel } from "./library";

const dateFormatter = new Intl.DateTimeFormat("zh-CN", { month: "short", day: "numeric" });

export function LibraryList({ snapshot, area, query, clearQuery, selected, select, read, translate, loadError, loading, refresh, importing, pick, rename, remove }: {
  snapshot: Snapshot | null;
  area: Area;
  query: string;
  clearQuery: () => void;
  selected: number | null;
  select: (id: number) => void;
  read: (id: number) => void;
  translate?: (id: number, mode: TranslationMode) => void;
  loadError: string;
  loading: boolean;
  refresh: () => void;
  importing: boolean;
  pick: () => void;
  rename: () => void;
  remove: () => void;
}) {
  const [sort, setSort] = useState("recent");
  const [menu, setMenu] = useState<{ id: number; x: number; y: number; anchor: HTMLElement } | null>(null);
  const menuBox = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!menu) return;
    menuBox.current?.querySelector("button")?.focus();
    function dismiss(event: PointerEvent) {
      if (event.target instanceof Node && !menuBox.current?.contains(event.target)) setMenu(null);
    }
    function resize() { setMenu(null); }
    window.addEventListener("pointerdown", dismiss);
    window.addEventListener("resize", resize);
    return () => {
      window.removeEventListener("pointerdown", dismiss);
      window.removeEventListener("resize", resize);
    };
  }, [menu]);

  function openMenu(id: number, x: number, y: number, anchor: HTMLElement) {
    setMenu({ id, x: Math.max(6, Math.min(x, window.innerWidth - 196)),
      y: Math.max(6, Math.min(y, window.innerHeight - 112)), anchor });
  }
  const items = useMemo(() => {
    const rows = snapshot?.items ?? [];
    if (sort === "title") return [...rows].sort((a, b) => a.title.localeCompare(b.title, "zh-CN"));
    if (sort === "year") return [...rows].sort((a, b) => (b.year ?? 0) - (a.year ?? 0));
    return rows;
  }, [snapshot, sort]);
  const isGroup = area.kind === "collection" || area.kind === "tag";
  const searching = query.trim().length > 0;

  return <section className="library-pane" aria-label="文献列表" aria-busy={loading}>
    <div className="list-heading">
      <div className="list-heading-title">
        <h1>{searching ? "搜索结果" : areaTitle(area, snapshot)}</h1>
        {snapshot && items.length > 0 && <span className="list-count">{items.length} 篇</span>}
        {searching && <button type="button" className="search-chip" onClick={clearQuery} title="清除搜索">
          <span>“{query.trim()}”</span><X size={11} />
        </button>}
      </div>
      <div className="list-heading-controls">
        {isGroup && !searching && <div className="icon-actions">
          <button type="button" className="icon-button" onClick={rename} aria-label={`重命名${groupLabel(area.kind)}`} title={`重命名${groupLabel(area.kind)}`}><Pencil size={14} /></button>
          <button type="button" className="icon-button" onClick={remove} aria-label={`移除${groupLabel(area.kind)}`} title={`移除${groupLabel(area.kind)}`}><Trash2 size={14} /></button>
        </div>}
        {items.length > 1 && <label className="sort">
          <ArrowDownWideNarrow size={13} />
          <select aria-label="文献排序" value={sort} onChange={event => setSort(event.target.value)}>
            <option value="recent">最近导入</option>
            <option value="title">按标题</option>
            <option value="year">发表年份</option>
          </select>
        </label>}
      </div>
    </div>
    {loadError ? <div className="empty">
      <div className="empty-icon"><FolderOpen size={22} /></div>
      <h2>无法打开文献库</h2>
      <p role="alert">{loadError}</p>
      <div className="empty-actions">
        <button type="button" className="secondary" onClick={refresh}>重新加载</button>
      </div>
    </div> : items.length > 0 ? <ol className="item-list">{items.map(item => <li key={item.id}>
      <ItemRow item={item} selected={selected === item.id} onClick={() => select(item.id)} onRead={() => read(item.id)}
        onTranslateMenu={translate && item.attachmentCount ? (x, y, anchor) => openMenu(item.id, x, y, anchor) : undefined} />
    </li>)}</ol> : loading ? <div className="empty" role="status"><span className="spinner" />正在读取…</div>
      : <EmptyList snapshot={snapshot} query={query} clearQuery={clearQuery} area={area} pick={pick} importing={importing} />}
    {menu && translate && <div ref={menuBox} className="paper-context-menu" role="menu" aria-label="翻译论文"
      style={{ left: menu.x, top: menu.y }} onKeyDown={event => {
        if (event.key === "Escape") {
          event.preventDefault();
          setMenu(null);
          menu.anchor.focus();
        } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
          event.preventDefault();
          const options = menuBox.current?.querySelectorAll("button");
          if (options?.length === 2) options[event.target === options[0] ? 1 : 0].focus();
        } else if (event.key === "Tab") setMenu(null);
      }}>
      <strong>翻译论文</strong>
      <button type="button" role="menuitem" onClick={() => { setMenu(null); translate(menu.id, "translated"); }}>单译文</button>
      <button type="button" role="menuitem" onClick={() => { setMenu(null); translate(menu.id, "parallel"); }}>双语对照</button>
    </div>}
  </section>;
}

function ItemRow({ item, selected, onClick, onRead, onTranslateMenu }: {
  item: Item; selected: boolean; onClick: () => void; onRead: () => void;
  onTranslateMenu?: (x: number, y: number, anchor: HTMLElement) => void;
}) {
  const attribution = [item.authors, item.year, item.publication].filter(Boolean).join(" · ");
  const hasPdf = item.attachmentCount > 0;

  return <div
    role="button"
    tabIndex={0}
    className={`item-row ${selected ? "selected" : ""}`}
    onClick={onClick}
    aria-pressed={selected}
    title={hasPdf ? `${item.title}\n双击或按回车阅读文档` : item.title}
    onDoubleClick={hasPdf ? onRead : undefined}
    onContextMenu={onTranslateMenu && (event => {
      event.preventDefault();
      onTranslateMenu(event.clientX, event.clientY, event.currentTarget);
    })}
    onKeyDown={event => {
      if (onTranslateMenu && (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10"))) {
        event.preventDefault();
        const box = event.currentTarget.getBoundingClientRect();
        onTranslateMenu(box.left + 10, box.bottom, event.currentTarget);
        return;
      }
      if (event.key === " " && event.target === event.currentTarget) {
        event.preventDefault();
        onClick();
        return;
      }
      if (!hasPdf || event.key !== "Enter" || event.target !== event.currentTarget) return;
      event.preventDefault();
      if (!event.repeat) onRead();
    }}>
    <div className={`paper-sheet-icon ${hasPdf ? "" : "is-empty"}`} aria-hidden="true">
      <div className="paper-sheet-lines"><i /><i /><i /></div>
      <span className="paper-sheet-tag">{hasPdf ? (item.attachmentCount > 1 ? `附件×${item.attachmentCount}` : "文档") : "条目"}</span>
    </div>
    <div className="row-text">
      <strong>{item.title}</strong>
      <span className="row-meta">{attribution || "尚未填写书目信息"}</span>
    </div>
    <div className="row-aside">
      {hasPdf && <button
        type="button"
        className="row-quick-read"
        aria-label={`阅读 ${item.title}`}
        title="打开阅读器（也可双击或按回车）"
        onClick={event => {
          event.stopPropagation();
          onRead();
        }}
        onDoubleClick={event => event.stopPropagation()}>
        <BookOpen size={12} /><span>阅读</span>
      </button>}
      <div className="row-meta-right">
        {item.favorite && <Star size={13} className="starred" aria-label="已加星标" />}
        <span className="row-date">{dateFormatter.format(new Date(item.addedAt * 1000))}</span>
      </div>
    </div>
  </div>;
}

function EmptyList({ snapshot, query, clearQuery, area, pick, importing }: {
  snapshot: Snapshot | null; query: string; clearQuery: () => void; area: Area; pick: () => void; importing: boolean;
}) {
  const searching = query.trim().length > 0;
  const newLibrary = !searching && area.kind === "all" && snapshot?.total === 0;
  const title = searching ? "未找到匹配文献" : newLibrary ? "静候第一篇论文" : "此分类暂无文献";
  const description = searching ? `没有包含“${query.trim()}”的条目，试试其他标题、作者或标签。`
    : newLibrary ? "导入本地文档 建立离线文献库，原文件会安全留在原处。"
    : area.kind === "favorites" ? "为重要论文点亮星标，即可在此快速查阅。"
    : "选中一篇文献后，在右侧详情中将其归入此分类。";
  const mod = /Mac|iPhone|iPad/.test(navigator.platform) ? "⌘" : "Ctrl";

  return <div className="empty list-empty">
    {searching ? <div className="empty-icon"><Search size={21} /></div> : <div className="desk-emblem" aria-hidden="true">
      <div className="desk-emblem-back" />
      <div className="desk-emblem-front">
        <i /><i className="highlight" /><i /><i className="short" />
      </div>
    </div>}
    <h2>{title}</h2>
    <p>{description}</p>
    <div className="empty-actions">
      {newLibrary && <button type="button" className="primary" onClick={pick} disabled={importing}>
        <Upload size={14} />导入文档
      </button>}
      {searching && <button type="button" className="secondary" onClick={clearQuery}>清除搜索</button>}
    </div>
    {newLibrary && <div className="empty-tips">
      <span><kbd>{mod} O</kbd> 导入文件</span>
      <span><kbd>⏎</kbd> 或双击即刻阅读</span>
    </div>}
  </div>;
}
