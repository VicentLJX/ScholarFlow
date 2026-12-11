import { useEffect, useState } from "react";
import type { FormEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Cloud, CloudUpload, Info, LogOut, MonitorSmartphone, Palette, UserRound } from "lucide-react";
import { Dialog } from "./Dialog";
import { errorText } from "./library";
import type { Theme } from "./Sidebar";

export type AccountProfile = {
  server: string; email: string; displayName: string; userId: string;
  deviceId: string; deviceName: string; remembered: boolean;
};
export type AccountStatus = { canRemember: boolean; signedIn: boolean; profile: AccountProfile | null };
type AccountDevice = {
  id: string; name: string; platform: string; createdAt: number; lastSeenAt: number;
  revokedAt: number | null; current: boolean;
};
type SyncReport = {
  published: number; applied: number; conflicts: number; hasMore: boolean;
  uploaded: number; downloaded: number; pendingAttachments: number;
};

type SettingsTab = "sync" | "appearance" | "about";

const platformNames: Record<string, string> = {
  macos: "macOS", windows: "Windows", ios: "iOS", ipados: "iPadOS", linux: "Linux", other: "其他",
};

function syncSummary(report: SyncReport) {
  const parts = [`发送 ${report.published} 个同步包`, `应用 ${report.applied} 项更改`];
  if (report.uploaded || report.downloaded) parts.push(`上传 ${report.uploaded} 个、下载 ${report.downloaded} 个 PDF`);
  if (report.conflicts) parts.push(`${report.conflicts} 个冲突待在「元数据同步」中处理`);
  if (report.pendingAttachments) parts.push(`${report.pendingAttachments} 个 PDF 待下载`);
  return `同步完成：${parts.join("，")}。${report.hasMore ? "还有更多更改，请再同步一次。" : ""}`;
}

export function AccountDialog({ close, refresh, changed, theme, setTheme, accountEnabled }: {
  close: () => void;
  refresh: () => void;
  changed: (status: AccountStatus) => void;
  theme: Theme;
  setTheme: (theme: Theme) => void;
  accountEnabled: boolean;
}) {
  const [tab, setTab] = useState<SettingsTab>(accountEnabled ? "sync" : "appearance");
  const [status, setStatus] = useState<AccountStatus | null>(null);
  const [error, setError] = useState("");
  const [ended, setEnded] = useState("");
  const [server, setServer] = useState<string | null>(null);
  const [address, setAddress] = useState("");
  const [loadingServer, setLoadingServer] = useState(accountEnabled);
  const [serverAction, setServerAction] = useState<"save" | "check" | null>(null);
  const [serverFeedback, setServerFeedback] = useState<{ text: string; error?: boolean } | null>(null);

  function update(next: AccountStatus) {
    setStatus(next);
    changed(next);
  }

  useEffect(() => {
    if (!accountEnabled) return;
    let current = true;
    void invoke<AccountStatus>("account_status").then(value => {
      if (current) update(value);
    }).catch(cause => {
      if (current) setError(errorText(cause));
    });
    void invoke<string | null>("load_sync_server").then(value => {
      if (!current) return;
      setServer(value);
      setAddress(value ?? "");
    }).catch(cause => {
      if (current) setServerFeedback({ text: errorText(cause), error: true });
    }).finally(() => {
      if (current) setLoadingServer(false);
    });
    return () => { current = false; };
  }, [accountEnabled]);

  async function updateServer(action: "save" | "check") {
    setServerAction(action);
    setServerFeedback(null);
    try {
      if (action === "save") {
        const saved = await invoke<string | null>("save_sync_server", { address });
        setServer(saved);
        setAddress(saved ?? "");
        setServerFeedback({ text: saved ? "已保存服务地址。" : "已清除服务地址。" });
      } else {
        const version = await invoke<number>("check_sync_server", { address });
        setServerFeedback({ text: `连接成功。服务器支持同步协议 v${version}。` });
      }
    } catch (cause) {
      setServerFeedback({ text: errorText(cause), error: true });
    } finally {
      setServerAction(null);
    }
  }

  const mod = /Mac|iPhone|iPad/.test(navigator.platform) ? "⌘" : "Ctrl";

  return <Dialog title="设置" onClose={close} className="settings-dialog">
    <div className="settings-shell">
      <nav className="settings-nav" role="tablist" aria-label="设置分类">
        {accountEnabled && <button type="button" role="tab" className="settings-tab" aria-selected={tab === "sync"} onClick={() => setTab("sync")}>
          <Cloud size={15} /><span>自建同步服务</span>
        </button>}
        <button type="button" role="tab" className="settings-tab" aria-selected={tab === "appearance"} onClick={() => setTab("appearance")}>
          <Palette size={15} /><span>外观与快捷键</span>
        </button>
        <button type="button" role="tab" className="settings-tab" aria-selected={tab === "about"} onClick={() => setTab("about")}>
          <Info size={15} /><span>关于阅笺</span>
        </button>
      </nav>

      <div className="settings-content dialog-body">
        {tab === "sync" && accountEnabled && <>
          <form className="sync-server-settings settings-section" onSubmit={event => { event.preventDefault(); void updateServer("save"); }}>
            <h3>自建同步服务</h3>
            <p className="muted">填写自建 ScholarFlow 服务的 HTTPS 地址。MySQL 和附件存储在服务端配置，未配置时所有本机功能仍可离线使用。</p>
            <label>服务地址
              <input type="url" value={address} placeholder="https://sync.example.com" autoComplete="off"
                aria-describedby="sync-server-hint" disabled={loadingServer || serverAction !== null} data-dialog-focus
                onChange={event => { setAddress(event.currentTarget.value); setServerFeedback(null); }} />
            </label>
            <p id="sync-server-hint" className="muted">测试连接只查询协议版本。留空后保存即可清除地址。</p>
            <div className="account-actions">
              <button type="submit" className="primary" disabled={loadingServer || serverAction !== null}>
                {serverAction === "save" ? "正在保存…" : "保存地址"}
              </button>
              <button type="button" className="secondary" disabled={loadingServer || serverAction !== null || !address.trim()}
                onClick={() => void updateServer("check")}>
                {serverAction === "check" ? "正在测试…" : "测试连接"}
              </button>
            </div>
            {serverFeedback && <p className={serverFeedback.error ? "form-error" : "account-report"}
              role={serverFeedback.error ? "alert" : "status"}>{serverFeedback.text}</p>}
          </form>

          <details className="sync-account-settings" open={status?.signedIn || undefined}>
            <summary>账号与手动同步</summary>
            {error && <p className="form-error" role="alert">{error}</p>}
            {!status && !error && <p className="muted" role="status">正在读取账号状态…</p>}
            {status && (status.signedIn && status.profile
              ? <SignedIn profile={status.profile} canSync={server === status.profile.server} refresh={refresh}
                  signedOut={reason => {
                    setEnded(reason);
                    void invoke<AccountStatus>("account_status").then(update).catch(cause => setError(errorText(cause)));
                  }} />
              : server
                ? <SignInForm key={server} server={server} status={status} notice={ended}
                    signedIn={next => { setEnded(""); update(next); }} />
                : <p className="muted">保存服务地址后可以登录。离线使用无需账号。</p>)}
          </details>
        </>}

        {tab === "appearance" && <>
          <section className="settings-section">
            <h3>界面外观</h3>
            <p className="muted">选择始终使用浅色、深色，或跟随 macOS 系统外观自动切换。</p>
            <div className="theme-cards" role="group" aria-label="界面外观">
              <button type="button" className="theme-card" aria-pressed={theme === "system"} onClick={() => setTheme("system")}>
                <span className="theme-mini-window is-auto" aria-hidden="true"><i /><b /></span>
                <span>跟随系统</span>
              </button>
              <button type="button" className="theme-card" aria-pressed={theme === "light"} onClick={() => setTheme("light")}>
                <span className="theme-mini-window is-light" aria-hidden="true"><i /><b /></span>
                <span>浅色</span>
              </button>
              <button type="button" className="theme-card" aria-pressed={theme === "dark"} onClick={() => setTheme("dark")}>
                <span className="theme-mini-window is-dark" aria-hidden="true"><i /><b /></span>
                <span>深色</span>
              </button>
            </div>
          </section>

          <section className="settings-section">
            <h3>常用快捷键</h3>
            <ul className="shortcut-list">
              <li><span>搜索文献</span><kbd>{mod} K</kbd></li>
              <li><span>导入文档</span><kbd>{mod} O</kbd></li>
              <li><span>展开 / 收起侧栏</span><kbd>{mod} \</kbd></li>
              <li><span>展开 / 收起详情栏</span><kbd>{mod} I</kbd></li>
              <li><span>打开选中论文</span><kbd>回车 / 双击</kbd></li>
              <li><span>阅读器页内查找</span><kbd>{mod} F</kbd></li>
              <li><span>阅读器翻页</span><kbd>← / →</kbd></li>
              <li><span>阅读器缩放与适宽</span><kbd>{mod} + / - / 0</kbd></li>
            </ul>
          </section>
        </>}

        {tab === "about" && <>
          <section className="settings-section">
            <div className="about-card">
              <img src="/yuejian-icon.png" alt="" width={48} height={48} />
              <div>
                <strong>阅笺</strong>
                <small>本地优先的文献管理与阅读工作台</small>
              </div>
            </div>
            <dl className="about-meta">
              <div><dt>应用标识</dt><dd>org.scholarflow.desktop</dd></div>
              <div><dt>本地存储</dt><dd>本机文献库与按内容校验的附件</dd></div>
              <div><dt>离线模式</dt><dd>无需账号与网络即可使用基础功能</dd></div>
            </dl>
          </section>
        </>}
      </div>
    </div>
  </Dialog>;
}

function SignInForm({ server, status, notice, signedIn }: {
  server: string;
  status: AccountStatus; notice: string; signedIn: (status: AccountStatus) => void;
}) {
  const [register, setRegister] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const saved = status.profile?.server === server ? status.profile : null;

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    const form = event.currentTarget;
    const fields = new FormData(form);
    const value = (name: string) => String(fields.get(name) ?? "");
    if (register && value("password") !== value("confirm")) {
      setError("两次输入的密码不一致。");
      return;
    }
    setBusy(true);
    setError("");
    try {
      const next = await invoke<AccountStatus>("account_sign_in", {
        request: {
          server, email: value("email"), password: value("password"),
          register, displayName: value("displayName"), deviceName: value("deviceName"),
          remember: fields.get("remember") === "on",
        },
      });
      form.querySelectorAll<HTMLInputElement>("input[type=password]").forEach(input => { input.value = ""; });
      signedIn(next);
    } catch (cause) {
      setError(errorText(cause));
    } finally {
      setBusy(false);
    }
  }

  return <form className="account-form" onSubmit={submit}>
    <div className="account-intro">
      <UserRound size={18} />
      <p>登录到 <strong>{server}</strong>。离线使用无需账号。</p>
    </div>
    {notice && <p className="account-ended" role="alert">{notice}</p>}
    <div className="account-mode" role="tablist" aria-label="登录方式">
      <button type="button" role="tab" aria-selected={!register} onClick={() => { setRegister(false); setError(""); }}>登录</button>
      <button type="button" role="tab" aria-selected={register} onClick={() => { setRegister(true); setError(""); }}>注册新账号</button>
    </div>
    <fieldset disabled={busy}>
      <label>邮箱<input name="email" type="email" required autoComplete="username" defaultValue={saved?.email} /></label>
      {register && <label>显示名称<input name="displayName" maxLength={80} placeholder="可选" /></label>}
      <label>密码<input name="password" type="password" minLength={register ? 10 : undefined}
        autoComplete={register ? "new-password" : "current-password"} placeholder={register ? "至少 10 个字符" : undefined} /></label>
      {register && <label>确认密码<input name="confirm" type="password" autoComplete="new-password" /></label>}
      <label>本设备名称<input name="deviceName" maxLength={80} placeholder="例如：实验室的 Mac" defaultValue={saved?.deviceName} /></label>
      {status.canRemember && <label className="account-remember">
        <input name="remember" type="checkbox" defaultChecked={saved?.remembered} />
        在钥匙串中记住登录（只保存登录令牌，不保存密码）
      </label>}
    </fieldset>
    {error && <p className="form-error" role="alert">{error}</p>}
    <div className="account-actions">
      <button className="primary" disabled={busy}>{busy ? "正在连接…" : register ? "注册并登录" : "登录"}</button>
    </div>
    <p className="muted account-note">密码只发送给填写的服务器，不会保存在本机。服务器只能使用 HTTPS（本机测试地址除外）。</p>
  </form>;
}

function SignedIn({ profile, canSync, refresh, signedOut }: {
  profile: AccountProfile; canSync: boolean; refresh: () => void; signedOut: (reason: string) => void;
}) {
  const [devices, setDevices] = useState<AccountDevice[] | null>(null);
  const [busy, setBusy] = useState<"sync" | "signOut" | string | null>(null);
  const [error, setError] = useState("");
  const [report, setReport] = useState("");
  const [confirming, setConfirming] = useState<string | null>(null);

  async function loadDevices() {
    try {
      setDevices(await invoke<AccountDevice[]>("account_devices"));
    } catch (cause) {
      const text = errorText(cause);
      setError(text);
      void invoke<AccountStatus>("account_status").then(value => { if (!value.signedIn) signedOut(`已退出登录：${text}`); });
    }
  }

  useEffect(() => { void loadDevices(); }, []);

  async function run(action: string, task: () => Promise<void>) {
    setBusy(action);
    setError("");
    try {
      await task();
    } catch (cause) {
      const text = errorText(cause);
      setError(text);
      const value = await invoke<AccountStatus>("account_status").catch(() => null);
      if (value && !value.signedIn) signedOut(`已退出登录：${text}`);
    } finally {
      setBusy(null);
    }
  }

  const sync = () => run("sync", async () => {
    setReport("");
    const value = await invoke<SyncReport>("account_sync");
    setReport(syncSummary(value));
    refresh();
  });
  const signOut = () => run("signOut", async () => {
    await invoke("account_sign_out");
    signedOut("");
  });
  const revoke = (device: AccountDevice) => run(device.id, async () => {
    setConfirming(null);
    setDevices(await invoke<AccountDevice[]>("account_revoke_device", { id: device.id }));
  });

  return <div className="account-signed-in">
    <section className="account-card">
      <div className="account-avatar">{(profile.displayName || profile.email).slice(0, 1).toUpperCase()}</div>
      <div>
        <strong>{profile.displayName || profile.email}</strong>
        <small>{profile.displayName ? `${profile.email} · ` : ""}{profile.server}</small>
        <small>本设备：{profile.deviceName}{profile.remembered ? " · 已在钥匙串中记住登录" : " · 关闭应用后需重新登录"}</small>
      </div>
    </section>
    <div className="account-actions">
      <button className="primary" disabled={busy !== null || !canSync} onClick={() => void sync()}>
        <CloudUpload size={15} />{busy === "sync" ? "正在同步…" : "立即同步"}
      </button>
      <button className="secondary" disabled={busy !== null} onClick={() => void signOut()}>
        <LogOut size={15} />{busy === "signOut" ? "正在退出…" : "退出登录"}
      </button>
    </div>
    {!canSync && <p className="muted">当前登录绑定原服务地址。退出后可登录新服务。</p>}
    {report && <p className="account-report" role="status">{report}</p>}
    {error && <p className="form-error" role="alert">{error}</p>}
    <section className="account-devices">
      <h3><MonitorSmartphone size={15} />已登录的设备</h3>
      {!devices && !error && <p className="muted" role="status">正在读取设备…</p>}
      {devices && <ul>{devices.map(device => <li key={device.id}>
        <div>
          <strong>{device.name || "未命名设备"}{device.current && <em>本机</em>}</strong>
          <small>{platformNames[device.platform] ?? device.platform} · 最近使用 {new Date(device.lastSeenAt).toLocaleString("zh-CN")}
            {device.revokedAt ? " · 已撤销" : ""}</small>
        </div>
        {!device.current && !device.revokedAt && (confirming === device.id
          ? <span className="account-confirm">
              <button type="button" className="secondary" disabled={busy !== null} onClick={() => setConfirming(null)}>取消</button>
              <button type="button" className="danger-button" disabled={busy !== null}
                aria-label={`确认撤销设备 ${device.name}`} onClick={() => void revoke(device)}>
                {busy === device.id ? "正在撤销…" : "确认撤销"}
              </button>
            </span>
          : <button type="button" className="secondary" disabled={busy !== null}
              aria-label={`撤销设备 ${device.name}`} onClick={() => setConfirming(device.id)}>撤销</button>)}
      </li>)}</ul>}
      <p className="muted">撤销后，该设备会退出登录，且不能再用这个文献库副本登录或上传，无法恢复；它已上传的内容仍会保留。</p>
    </section>
  </div>;
}
