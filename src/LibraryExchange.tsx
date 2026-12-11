import { useRef, useState } from "react";
import { BookCopy, ChevronDown, ClipboardCopy, Download, FileUp } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { Dialog } from "./Dialog";
import { errorText } from "./library";

export type BibliographyFormat = "bibtex" | "ris";
type ImportSummary = { imported: number; duplicates: number; firstItemId: number | null };

export const bibliography = {
  import: (format: BibliographyFormat) => invoke<ImportSummary | null>("import_bibliography", { format }),
  export: (ids: number[], format: BibliographyFormat) => invoke<boolean>("export_bibliography", { ids, format }),
  citation: (id: number) => invoke<string>("formatted_citation", { id }),
};

export function LibraryExchange({ busy, count, selected, onImport, onExport, onCitation, onMigrate }: {
  busy: boolean;
  count: number;
  selected: boolean;
  onImport: (format: BibliographyFormat) => void;
  onExport: (format: BibliographyFormat) => void;
  onCitation: () => void;
  onMigrate: () => void;
}) {
  const menu = useRef<HTMLDetailsElement>(null);
  const select = (action: () => void) => {
    if (menu.current) menu.current.open = false;
    action();
  };
  return <details ref={menu} className="exchange-menu" onKeyDown={event => {
    if (event.key === "Escape" && menu.current?.open) {
      menu.current.open = false;
      menu.current.querySelector("summary")?.focus();
    }
  }}>
    <summary className="secondary" aria-label="书目与迁移"><BookCopy size={16} /><span>书目</span><ChevronDown size={14} /></summary>
    <div className="exchange-options">
      <button disabled={busy} onClick={() => select(() => onImport("bibtex"))}><FileUp size={15} />导入 BibTeX</button>
      <button disabled={busy} onClick={() => select(() => onImport("ris"))}><FileUp size={15} />导入 RIS</button>
      <button disabled={busy} onClick={() => select(onMigrate)}><FileUp size={15} />从 Zotero 迁移</button>
      <hr />
      <button disabled={busy || count === 0} onClick={() => select(() => onExport("bibtex"))}><Download size={15} />导出当前结果为 BibTeX</button>
      <button disabled={busy || count === 0} onClick={() => select(() => onExport("ris"))}><Download size={15} />导出当前结果为 RIS</button>
      <button disabled={busy || !selected} onClick={() => select(onCitation)}><ClipboardCopy size={15} />查看选中文献的引用</button>
    </div>
  </details>;
}

export function CitationDialog({ citation, close }: { citation: string; close: () => void }) {
  const field = useRef<HTMLTextAreaElement>(null);
  const [feedback, setFeedback] = useState("");
  async function copy() {
    try {
      if (navigator.clipboard) {
        await navigator.clipboard.writeText(citation);
      } else {
        field.current?.focus();
        field.current?.select();
        if (!document.execCommand("copy")) throw new Error("请按系统复制快捷键。");
      }
      setFeedback("已复制引用");
    } catch (cause) {
      field.current?.focus();
      field.current?.select();
      setFeedback(errorText(cause));
    }
  }
  return <Dialog title="书目引用" onClose={close}>
    <div className="dialog-body">
      <label>引用文本<textarea ref={field} value={citation} readOnly rows={5} /></label>
      {feedback && <p role="status">{feedback}</p>}
    </div>
    <div className="dialog-footer">
      <button className="primary" onClick={() => void copy()}><ClipboardCopy size={16} />复制引用</button>
    </div>
  </Dialog>;
}
