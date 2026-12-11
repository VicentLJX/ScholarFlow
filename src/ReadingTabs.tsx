import { FileText, LibraryBig, PanelLeft, X } from "lucide-react";
import type { Attachment } from "./library";

export function ReadingTabs({ tabs, active, select, close, toggleNavigation, toggleSidebar, sidebarCollapsed }: {
  tabs: Attachment[];
  active: number | null;
  select: (id: number | null) => void;
  close: (id: number) => void;
  toggleNavigation: () => void;
  toggleSidebar: () => void;
  sidebarCollapsed: boolean;
}) {
  return <nav className="reading-tabs" aria-label="工作区" data-tauri-drag-region>
    <button type="button" className="icon-button mobile-nav" aria-label="切换导航" onClick={toggleNavigation}>
      <PanelLeft size={15} />
    </button>
    <button type="button" className="icon-button desktop-sidebar-toggle" aria-label={sidebarCollapsed ? "展开侧栏" : "收起侧栏"}
      title={sidebarCollapsed ? "展开侧栏 (⌘\\)" : "收起侧栏 (⌘\\)"} aria-pressed={!sidebarCollapsed} onClick={toggleSidebar}>
      <PanelLeft size={15} />
    </button>
    <button type="button" className="tab-link" aria-current={active === null ? "page" : undefined} onClick={() => select(null)}>
      <LibraryBig size={14} /><span>文献库</span>
    </button>
    <div className="reading-tab-list" data-tauri-drag-region>
      {tabs.map(file => <div className="reading-tab" key={file.id} data-active={file.id === active}>
        <button type="button" className="tab-link" aria-current={active === file.id ? "page" : undefined}
          onClick={() => select(file.id)} title={file.filename}>
          <FileText size={13.5} /><span>{file.filename}</span>
        </button>
        <button type="button" className="icon-button tab-close" aria-label={`关闭 ${file.filename}`}
          onClick={() => close(file.id)}><X size={12.5} /></button>
      </div>)}
    </div>
  </nav>;
}
