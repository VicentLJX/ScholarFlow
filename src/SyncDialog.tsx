import { useEffect, useState } from "react";
import type { FormEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { FolderSync } from "lucide-react";
import { Dialog } from "./Dialog";
import { SyncDevicesPanel } from "./SyncDevicesPanel";
import { errorText } from "./library";
import type { Metadata } from "./library";

type SyncReport = {
  published: number; applied: number; conflicts: number; hasMore: boolean;
  uploaded: number; downloaded: number; pendingAttachments: number;
  pausedDevices: number;
};
type RemoteAvailability = { available: boolean; canRemember: boolean };
type AttachmentRef = { uuid: string; sha256: string; byteSize: number; filename: string };
type GroupValue = { kind: "collection" | "tag"; name: string };
type SyncConflict = {
  operationId: string; kind: string; local: Metadata | null;
  incoming: Metadata | null; attachment: AttachmentRef | null;
  group: GroupValue | null; localGroup: GroupValue | null;
  note: string | null; localNote: string | null;
};

function conflictTitle(conflict: SyncConflict) {
  if (conflict.group) {
    const label = conflict.group.kind === "tag" ? "标签" : "收藏夹";
    return `${label}改名：收到「${conflict.group.name}」，本机为「${conflict.localGroup?.name ?? "—"}」`;
  }
  if (conflict.kind === "createAnnotation" || conflict.kind === "editNote") {
    return `批注：收到「${conflict.note || "（空）"}」，本机为「${conflict.localNote ?? "已删除"}」`;
  }
  if (conflict.kind === "setMembership") return "分类调整未应用：文献或分类在本机尚不存在";
  if (conflict.attachment) return `附件：${conflict.attachment.filename}`;
  return `${conflict.kind === "deleteItem" ? "对方删除，本机已修改：" : ""}${conflict.incoming?.title ?? "未知文献"}`;
}

const readConflicts = () => invoke<SyncConflict[]>("list_metadata_conflicts");

const ADOPTABLE = new Set(["edit", "createItem", "setGroup", "editNote", "createAnnotation", "deleteItem"]);

function adoptLabel(conflict: SyncConflict) {
  return conflict.kind === "deleteItem" ? "同意删除" : "采用收到的版本";
}

export function SyncDialog({ close, refresh }: { close: () => void; refresh: () => void }) {
  const [conflicts, setConflicts] = useState<SyncConflict[] | null>(null);
  const [running, setRunning] = useState(false);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [conflictError, setConflictError] = useState("");
  const [report, setReport] = useState<SyncReport | null>(null);
  const [remote, setRemote] = useState<RemoteAvailability | null>(null);
  const [resolving, setResolving] = useState<string | null>(null);
  const [deviceRevision, setDeviceRevision] = useState(0);

  async function resolve(conflict: SyncConflict, useIncoming: boolean) {
    setResolving(conflict.operationId);
    setConflictError("");
    try {
      setConflicts(await invoke<SyncConflict[]>("resolve_metadata_conflict", {
        operationId: conflict.operationId, useIncoming,
      }));
      refresh();
    } catch (cause) {
      setConflictError(errorText(cause));
    } finally {
      setResolving(null);
    }
  }

  useEffect(() => {
    let current = true;
    void invoke<RemoteAvailability>("remote_sync_available").then(value => {
      if (current) setRemote(value);
    }).catch(() => {
      if (current) setRemote(null);
    });
    void readConflicts().then(value => {
      if (current) setConflicts(value);
    }).catch(cause => {
      if (current) setConflictError(errorText(cause));
    }).finally(() => {
      if (current) setLoading(false);
    });
    return () => { current = false; };
  }, []);

  async function sync(operation: () => Promise<SyncReport | null>) {
    if (running || loading) return;
    setRunning(true);
    setReport(null);
    setError("");
    setConflictError("");
    try {
      setReport(await operation());
    } catch (cause) {
      setError(errorText(cause));
    } finally {
      refresh();
      setDeviceRevision(value => value + 1);
      try {
        setConflicts(await readConflicts());
      } catch (cause) {
        setConflictError(errorText(cause));
      } finally {
        setRunning(false);
      }
    }
  }

  return <Dialog title="元数据同步" onClose={() => { if (!running) close(); }} className="sync-dialog">
    <div className="dialog-body">
      <p className="muted">让同一份备份恢复出的文献库使用同一个独立目录收发同步包。同步新文献、书目修改、收藏夹与标签、PDF 附件（按内容哈希传输）、高亮批注和删除；阅读位置只保存在本机。</p>
      <div><button type="button" className="primary" disabled={running || loading}
        onClick={() => void sync(() => invoke<SyncReport | null>("sync_local_metadata"))}>
        <FolderSync size={17} />选择目录并同步
      </button></div>
      {remote?.available && <RemoteForm disabled={running || loading} canRemember={remote.canRemember}
        submit={(target, remember) => sync(() => invoke<SyncReport>("sync_remote_metadata", { target, remember }))} />}
      {running && <p className="backup-message" role="status"><span className="spinner small" />正在准备或交换同步包…</p>}
      {error && <p className="form-error" role="alert">{error}</p>}
      {report && <p className="backup-message backup-success" role="status">
        {`已发布 ${report.published} 个同步包，接收 ${report.applied} 项修改，记录 ${report.conflicts} 条新冲突。`}
        {` 上传 ${report.uploaded} 份、下载 ${report.downloaded} 份 PDF。`}
        {report.pendingAttachments > 0 && ` 还有 ${report.pendingAttachments} 份 PDF 待下载。`}
        {report.pausedDevices > 0 && ` 已跳过 ${report.pausedDevices} 个暂停接收的副本。`}
        {report.hasMore && " 还有修改待发布，请再次同步。"}
      </p>}
      <SyncDevicesPanel revision={deviceRevision} syncRunning={running} />
      <section className="sync-conflicts" aria-label="同步冲突">
        <h3>同步冲突{conflicts !== null && `（${conflicts.length}）`}</h3>
        {loading && <p className="muted" role="status">正在读取冲突记录…</p>}
        {conflictError && <p className="form-error" role="alert">{`冲突处理失败。${conflictError}`}</p>}
        {conflicts?.length === 0 && <p className="muted">暂无同步冲突。</p>}
        {conflicts?.map(conflict => <details key={conflict.operationId}>
          <summary>{conflictTitle(conflict)}</summary>
          {!conflict.incoming ? (conflict.attachment && <p className="muted">{`收到的附件关联未应用：同一 PDF（SHA-256 ${conflict.attachment.sha256.slice(0, 12)}…）已关联到另一篇文献，或目标文献不存在。`}</p>) : conflict.attachment
            ? <p className="muted">{`收到的附件关联未应用：同一 PDF（SHA-256 ${conflict.attachment.sha256.slice(0, 12)}…）已关联到另一篇文献，或目标文献不存在。`}</p>
            : <div className="sync-versions">
              <MetadataVersion title="发生冲突时的本机记录" value={conflict.local} />
              <MetadataVersion title={conflict.kind === "deleteItem" ? "对方删除时的版本" : "收到的版本"} value={conflict.incoming} />
            </div>}
          <div className="sync-resolve">
            {ADOPTABLE.has(conflict.kind) && <button type="button" className="primary" disabled={resolving !== null}
              onClick={() => void resolve(conflict, true)}>{adoptLabel(conflict)}</button>}
            <button type="button" disabled={resolving !== null} onClick={() => void resolve(conflict, false)}>
              {ADOPTABLE.has(conflict.kind) && conflict.kind !== "deleteItem" ? "保留本机版本" : conflict.kind === "deleteItem" ? "保留本机文献" : "忽略"}
            </button>
          </div>
        </details>)}
      </section>
    </div>
  </Dialog>;
}

type RemoteTarget =
  | { provider: "webDav"; endpoint: string; username: string; password: string }
  | { provider: "s3"; endpoint: string; bucket: string; region: string; accessId: string; secret: string };

type SavedRemote = {
  profile:
    | { provider: "webDav"; endpoint: string; username: string }
    | { provider: "s3"; endpoint: string; bucket: string; region: string; accessId: string };
  hasSecret: boolean;
};

function RemoteForm({ disabled, canRemember, submit }: {
  disabled: boolean; canRemember: boolean; submit: (target: RemoteTarget, remember: boolean) => Promise<void>;
}) {
  const [provider, setProvider] = useState<RemoteTarget["provider"]>("webDav");
  const [saved, setSaved] = useState<SavedRemote | null>(null);
  const [formKey, setFormKey] = useState(0);
  const [notice, setNotice] = useState("");

  useEffect(() => {
    if (!canRemember) return;
    let current = true;
    void invoke<SavedRemote | null>("saved_remote_profile").then(value => {
      if (!current || !value) return;
      setSaved(value);
      setProvider(value.profile.provider);
      setFormKey(key => key + 1);
    }).catch(cause => {
      if (current) setNotice(`无法读取已保存的远端设置。${errorText(cause)}`);
    });
    return () => { current = false; };
  }, [canRemember]);

  const savedSecret = saved?.hasSecret === true && saved.profile.provider === provider;
  const field = (name: string) => {
    const profile = saved?.profile as Record<string, string> | undefined;
    return saved?.profile.provider === provider ? profile?.[name] ?? "" : "";
  };

  async function forgetSaved() {
    setNotice("");
    try {
      await invoke("forget_remote_profile");
      setSaved(null);
      setFormKey(key => key + 1);
      setNotice("已忘记本机副本的远端设置。");
    } catch (cause) {
      setNotice(`删除失败。${errorText(cause)}`);
    }
  }

  function submitRemote(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (disabled) return;
    const form = event.currentTarget;
    const fields = new FormData(form);
    const value = (name: string) => String(fields.get(name) ?? "");
    const endpoint = value("endpoint").trim();
    const target = provider === "webDav"
      ? { provider, endpoint, username: value("username"), password: value("password") }
      : { provider, endpoint, bucket: value("bucket").trim(), region: value("region").trim(),
          accessId: value("accessId").trim(), secret: value("secret") };
    const remember = fields.get("remember") === "on";
    form.querySelectorAll<HTMLInputElement>("input[type=password]").forEach(input => { input.value = ""; });
    void submit(target, remember).then(() => {
      if (remember) void invoke<SavedRemote | null>("saved_remote_profile").then(setSaved).catch(() => undefined);
    });
  }

  const secretHint = savedSecret ? "沿用已保存的远端设置时可留空" : undefined;
  return <details className="sync-remote" open={saved !== null || undefined}>
    <summary>WebDAV 或 S3</summary>
    <form key={formKey} onSubmit={submitRemote} autoComplete="off">
      <p className="muted">同步会将书目包发送到填写的地址。{canRemember ? "勾选「记住」后，密码或密钥只存入系统钥匙串，并绑定本机副本和此处填写的设置。" : "凭据仅用于本次操作。"}</p>
      <fieldset disabled={disabled}>
        <label>存储方式<select value={provider} onChange={event => setProvider(event.currentTarget.value as RemoteTarget["provider"])}>
          <option value="webDav">WebDAV</option><option value="s3">S3</option>
        </select></label>
        <label className="sync-endpoint">{provider === "webDav" ? "WebDAV 目录地址" : "S3 端点地址"}
          <input name="endpoint" type="url" required defaultValue={field("endpoint")} />
        </label>
        {provider === "webDav" ? <>
          <label>用户名<input name="username" required defaultValue={field("username")} /></label>
          <label>密码<input name="password" type="password" required={!savedSecret} placeholder={secretHint} /></label>
        </> : <>
          <label>存储桶<input name="bucket" required defaultValue={field("bucket")} /></label>
          <label>区域<input name="region" required defaultValue={field("region")} /></label>
          <label>访问密钥 ID<input name="accessId" required defaultValue={field("accessId")} /></label>
          <label>访问密钥<input name="secret" type="password" required={!savedSecret} placeholder={secretHint} /></label>
        </>}
        {canRemember && <label className="sync-remember"><input name="remember" type="checkbox" defaultChecked={saved !== null} />在钥匙串中记住</label>}
      </fieldset>
      <div className="sync-remote-actions">
        {saved && <button type="button" disabled={disabled} onClick={() => void forgetSaved()}>忘记已保存的设置</button>}
        <button type="submit" className="secondary" disabled={disabled}>连接并同步</button>
      </div>
      {notice && <p className="muted" role="status">{notice}</p>}
    </form>
  </details>;
}

function MetadataVersion({ title, value }: { title: string; value: Metadata | null }) {
  return <div>
    <h4>{title}</h4>
    {value ? <dl>
      <dt>标题</dt><dd>{value.title}</dd>
      <dt>作者</dt><dd>{value.authors || "—"}</dd>
      <dt>年份</dt><dd>{value.year ?? "—"}</dd>
      <dt>出版物</dt><dd>{value.publication || "—"}</dd>
      <dt>DOI</dt><dd>{value.doi || "—"}</dd>
      <dt>摘要</dt><dd>{value.abstractText || "—"}</dd>
    </dl> : <p className="muted">本机找不到对应文献。</p>}
  </div>;
}
