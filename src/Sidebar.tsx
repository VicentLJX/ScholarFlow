import { Archive, FolderClosed, LibraryBig, Monitor, Moon, Plus, RefreshCw, Settings, Sparkles, Star, Sun, Table2, Tag } from "lucide-react";
import type { AccountStatus } from "./AccountDialog";
import type { Area, Group, GroupKind, Snapshot } from "./library";
import { groupLabel } from "./library";

export type Theme = "system" | "light" | "dark";
const themeLabels: Record<Theme, string> = { system: "跟随系统", light: "浅色", dark: "深色" };

export function Sidebar({ snapshot, area, choose, createGroup, theme, cycleTheme, showTool, aiEnabled, accountEnabled, account, className }: {
  snapshot: Snapshot | null;
  area: Area;
  choose: (area: Area) => void;
  createGroup: (kind: GroupKind) => void;
  theme: Theme;
  cycleTheme: () => void;
  showTool: (type: "backup" | "sync" | "ai" | "matrix" | "account") => void;
  aiEnabled: boolean;
  accountEnabled: boolean;
  account: AccountStatus | null;
  className: string;
}) {
  const ThemeIcon = theme === "system" ? Monitor : theme === "light" ? Sun : Moon;
  const settingsSub = accountEnabled && account?.signedIn
    ? (account.profile?.displayName || account.profile?.email)
    : undefined;

  return <aside className={`sidebar ${className}`}>
    <div className="sidebar-drag-top" data-tauri-drag-region />
    <div className="brand" data-tauri-drag-region>
      <img className="brand-icon" src="/yuejian-icon.png" alt="" width={30} height={30} data-tauri-drag-region />
      <div className="brand-text" data-tauri-drag-region>
        <strong data-tauri-drag-region>阅笺</strong>
        <small data-tauri-drag-region>本地文献</small>
      </div>
    </div>
    <nav aria-label="文献库导航">
      <div className="nav-section">
        <div className="section-label">文献库</div>
        <button type="button" className="nav-button" aria-current={area.kind === "all" ? "page" : undefined} onClick={() => choose({ kind: "all" })}>
          <LibraryBig size={15} /><span>所有文献</span><small>{snapshot?.total ?? "—"}</small>
        </button>
        <button type="button" className="nav-button" aria-current={area.kind === "favorites" ? "page" : undefined} onClick={() => choose({ kind: "favorites" })}>
          <Star size={15} /><span>星标文献</span><small>{snapshot?.favorites ?? "—"}</small>
        </button>
      </div>
      <GroupSection kind="collection" groups={snapshot?.collections ?? []} area={area} choose={choose} create={createGroup} />
      <GroupSection kind="tag" groups={snapshot?.tags ?? []} area={area} choose={choose} create={createGroup} />
      <div className="nav-section">
        <div className="section-label">工具</div>
        {aiEnabled && <button type="button" className="nav-button" onClick={() => showTool("matrix")}>
          <Table2 size={15} /><span>科研矩阵</span>
        </button>}
        {aiEnabled && <button type="button" className="nav-button" onClick={() => showTool("ai")}>
          <Sparkles size={15} /><span>模型设置</span>
        </button>}
        <button type="button" className="nav-button" onClick={() => showTool("backup")}>
          <Archive size={15} /><span>备份与恢复</span>
        </button>
        <button type="button" className="nav-button" onClick={() => showTool("sync")}>
          <RefreshCw size={15} /><span>元数据同步</span>
        </button>
      </div>
    </nav>
    <div className="sidebar-bottom">
      <button type="button" className="account-entry" onClick={() => showTool("account")}>
        <Settings size={15} />
        <span>
          <strong>设置</strong>
          {settingsSub && <small>{settingsSub}</small>}
        </span>
      </button>
      <button type="button" className="icon-button theme" onClick={cycleTheme} aria-label={`切换外观，当前${themeLabels[theme]}`} title={`外观：${themeLabels[theme]}`}>
        <ThemeIcon size={15} />
      </button>
    </div>
  </aside>;
}

function GroupSection({ kind, groups, area, choose, create }: {
  kind: GroupKind; groups: Group[]; area: Area; choose: (area: Area) => void; create: (kind: GroupKind) => void;
}) {
  const Icon = kind === "collection" ? FolderClosed : Tag;
  const label = groupLabel(kind);
  return <div className="nav-section">
    <div className="section-label">
      {label}
      <button type="button" className="icon-button" aria-label={`新建${label}`} title={`新建${label}`} onClick={() => create(kind)}>
        <Plus size={13} />
      </button>
    </div>
    {groups.length === 0 && <div className="nav-empty">{kind === "collection" ? "暂无收藏夹" : "暂无标签"}</div>}
    {groups.map(group => <button type="button" key={group.id} className="nav-button"
      aria-current={area.kind === kind && "id" in area && area.id === group.id ? "page" : undefined}
      onClick={() => choose({ kind, id: group.id })}>
      <Icon size={14} /><span>{group.name}</span><small>{group.count}</small>
    </button>)}
  </div>;
}
