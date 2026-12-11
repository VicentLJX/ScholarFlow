import {
  ArrowLeft, ArrowUpRight, BookOpen, Download, FolderClosed,
  Pencil, Plus, Star, Tag, Trash2, Upload,
} from "lucide-react";
import { ActionDialog } from "./Dialog";
import type { Attachment, Detail, Group, GroupKind, Metadata, Snapshot } from "./library";

const dateFormatter = new Intl.DateTimeFormat("zh-CN", { dateStyle: "medium" });

export function ItemDetails({
  detail, snapshot, busy, error, selected, edit, favorite, preview, add, open, exportCopy, detach, remove, assign, back, refresh, className,
}: {
  detail: Detail | null;
  snapshot: Snapshot | null;
  busy: boolean;
  error: string;
  selected: boolean;
  edit: () => void;
  favorite: () => void;
  preview: (file: Attachment) => void;
  add: () => void;
  open: (file: Attachment) => void;
  exportCopy: (file: Attachment) => void;
  detach: (file: Attachment) => void;
  remove: () => void;
  assign: (kind: GroupKind, group: Group, assigned: boolean) => void;
  back: () => void;
  refresh: () => void;
  className: string;
}) {
  if (!detail) return <aside className={`details ${className}`} aria-label="文献详情">
    <div className="details-top">
      {selected && <button type="button" className="icon-button mobile-back" onClick={back} aria-label="返回文献列表"><ArrowLeft size={16} /></button>}
      <span>详情</span>
    </div>
    {error ? <div className="empty">
      <h2>无法读取详情</h2>
      <p role="alert">{error}</p>
      <button type="button" className="secondary" onClick={refresh}>重新加载</button>
    </div> : <div className="details-idle">
      <div className="details-idle-mark" aria-hidden="true" />
      <strong>{selected ? "正在读取…" : "未选择文献"}</strong>
      <p>{selected ? "正在加载书目与附件。" : "单击条目查看书目详情，双击或按回车直接打开文档 阅读。"}</p>
    </div>}
  </aside>;

  const meta = detail.metadata;
  const primaryPdf = detail.attachments.find(file => file.available) ?? null;
  const pendingOnly = !primaryPdf && detail.attachments.length > 0;

  return <aside className={`details ${className}`} aria-label="文献详情">
    <div className="details-top">
      <button type="button" className="icon-button mobile-back" onClick={back} aria-label="返回文献列表"><ArrowLeft size={16} /></button>
      <span>详情</span>
      <div className="icon-actions">
        <button type="button" className="icon-button" aria-label={detail.favorite ? "取消星标" : "添加星标"}
          title={detail.favorite ? "取消星标" : "添加星标"}
          aria-pressed={detail.favorite} disabled={busy} onClick={favorite}>
          <Star size={15} className={detail.favorite ? "starred" : ""} />
        </button>
        <button type="button" className="icon-button" aria-label="编辑书目信息" title="编辑书目信息" disabled={busy} onClick={edit}><Pencil size={14} /></button>
        <button type="button" className="icon-button" aria-label="删除文献" title="删除文献" disabled={busy} onClick={remove}><Trash2 size={14} /></button>
      </div>
    </div>
    <div className="details-scroll">
      <div className="detail-title">
        <h2>{meta.title}</h2>
        <p className="detail-subtitle">{[meta.authors, meta.year, meta.publication].filter(Boolean).join(" · ") || "未填写作者与发表年份"}</p>
      </div>

      <div className="detail-read-cta">
        {primaryPdf ? <>
          <button type="button" className="primary detail-read-button" disabled={busy} onClick={() => preview(primaryPdf)}>
            <BookOpen size={15} /><span>阅读文档</span>
          </button>
          <span className="detail-read-hint">双击列表行或按回车亦可打开</span>
        </> : pendingOnly ? <>
          <button type="button" className="secondary detail-read-button" disabled>
            <BookOpen size={15} /><span>文档待同步下载</span>
          </button>
        </> : <button type="button" className="secondary detail-read-button" disabled={busy} onClick={add}>
          <Upload size={14} /><span>添加文档附件</span>
        </button>}
      </div>

      <section className="detail-section">
        <h3>书目信息</h3>
        <dl className="metadata">
          <div><dt>作者</dt><dd>{meta.authors || "—"}</dd></div>
          <div><dt>年份</dt><dd>{meta.year ?? "—"}</dd></div>
          <div><dt>出版来源</dt><dd>{meta.publication || "—"}</dd></div>
          <div><dt>数字对象标识符</dt><dd>{meta.doi || "—"}</dd></div>
          <div><dt>导入时间</dt><dd>{dateFormatter.format(new Date(detail.addedAt * 1000))}</dd></div>
        </dl>
        {meta.abstractText && <><h4>摘要</h4><p className="abstract">{meta.abstractText}</p></>}
      </section>

      <section className="detail-section">
        <h3>分类</h3>
        <GroupPicker kind="collection" groups={snapshot?.collections ?? []} assigned={detail.collections} assign={assign} busy={busy} />
        <GroupPicker kind="tag" groups={snapshot?.tags ?? []} assigned={detail.tags} assign={assign} busy={busy} />
      </section>

      <section className="detail-section">
        <div className="attachment-heading">
          <h3>文档附件 <span>{detail.attachments.length}</span></h3>
          <button type="button" className="icon-button" aria-label="为文献添加附件" title="为文献添加附件" disabled={busy} onClick={add}><Plus size={14} /></button>
        </div>
        {!detail.attachments.length && <p className="muted">尚无附件</p>}
        <div className="attachments">{detail.attachments.map(file => <div className="attachment" key={file.id}>
          <button type="button" className="attachment-file" onClick={() => preview(file)} disabled={!file.available}
            aria-label={`阅读文档：${file.filename}`} title={file.available ? file.filename : "请先同步下载此文档"}>
            <BookOpen size={15} />
            <span>
              <strong>{file.filename}</strong>
              <small>{file.available ? "内置阅读" : "待同步下载"} · {formatSize(file.byteSize)}</small>
            </span>
          </button>
          <div className="attachment-actions">
            <button type="button" className="icon-button" disabled={busy || !file.available} onClick={() => open(file)} title="在系统阅读器打开" aria-label="在系统阅读器打开"><ArrowUpRight size={14} /></button>
            <button type="button" className="icon-button" disabled={busy || !file.available} onClick={() => exportCopy(file)} title="导出文档副本" aria-label="导出文档副本"><Download size={14} /></button>
            <button type="button" className="icon-button" disabled={busy} onClick={() => detach(file)} title="移除附件" aria-label="移除附件"><Trash2 size={14} /></button>
          </div>
        </div>)}</div>
      </section>
    </div>
  </aside>;
}

function formatSize(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 ** 2) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${(bytes / 1024 ** 2).toFixed(1)} MiB`;
}

function GroupPicker({ kind, groups, assigned, assign, busy }: {
  kind: GroupKind; groups: Group[]; assigned: Group[]; busy: boolean;
  assign: (kind: GroupKind, group: Group, assigned: boolean) => void;
}) {
  const Icon = kind === "collection" ? FolderClosed : Tag;
  const label = kind === "collection" ? "收藏夹" : "标签";
  return <details className="group-picker">
    <summary><Icon size={14} /><span>{label}</span><span className="pick-label">{assigned.length ? assigned.map(group => group.name).join("、") : "添加"}</span></summary>
    {groups.length > 0 ? <div className="group-options">{groups.map(group => <label key={group.id}>
      <input type="checkbox" disabled={busy} checked={assigned.some(value => value.id === group.id)}
        onChange={event => assign(kind, group, event.target.checked)} />{group.name}
    </label>)}</div> : <p className="muted">从左侧栏创建{label}。</p>}
  </details>;
}

export function MetadataDialog({ detail, onClose, save }: { detail: Detail; onClose: () => void; save: (metadata: Metadata) => Promise<void> }) {
  const meta = detail.metadata;
  return <ActionDialog title="编辑书目信息" onClose={onClose} submitLabel="保存更改" onSubmit={data => {
    const field = (name: string) => String(data.get(name) ?? "");
    return save({
      title: field("title"), authors: field("authors"), year: field("year") ? Number(field("year")) : null,
      publication: field("publication"), doi: field("doi"), abstractText: field("abstract"),
    });
  }}>
    <div className="field-grid">
      <label className="full">标题<input name="title" defaultValue={meta.title} required maxLength={1024} data-dialog-focus /></label>
      <label className="full">作者<input name="authors" defaultValue={meta.authors} maxLength={4096} /></label>
      <label>年份<input name="year" type="number" min={1} max={9999} defaultValue={meta.year ?? ""} /></label>
      <label>出版来源<input name="publication" defaultValue={meta.publication} maxLength={1024} /></label>
      <label className="full">DOI<input name="doi" defaultValue={meta.doi} maxLength={512} /></label>
      <label className="full">摘要<textarea name="abstract" defaultValue={meta.abstractText} maxLength={40000} rows={4} /></label>
    </div>
  </ActionDialog>;
}
