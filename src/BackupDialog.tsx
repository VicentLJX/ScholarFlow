import { useEffect, useState } from "react";
import { ArchiveRestore, Check, Download, HardDrive } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { Dialog } from "./Dialog";
import { errorText } from "./library";

type CopyInfo = { id: string; path: string; restoredAt: number | null };
type BackupStatus = {
  copies: CopyInfo[];
  activeId: string | null;
  nextId: string | null;
  selectionWarning: string | null;
};
type BackupReceipt = { path: string; itemCount: number; attachmentCount: number; bytes: number };
const date = new Intl.DateTimeFormat("zh-CN", { dateStyle: "short", timeStyle: "short" });

export function BackupDialog({ close }: { close: () => void }) {
  const [status, setStatus] = useState<BackupStatus | null>(null);
  const [running, setRunning] = useState("");
  const [error, setError] = useState("");
  const [message, setMessage] = useState<{ text: string; path?: string } | null>(null);

  useEffect(() => {
    let current = true;
    void invoke<BackupStatus>("backup_status").then(value => {
      if (current) setStatus(value);
    }).catch(cause => {
      if (current) setError(errorText(cause));
    });
    return () => { current = false; };
  }, []);

  async function perform(description: string, action: () => Promise<void>) {
    if (running) return;
    setRunning(description);
    setError("");
    setMessage(null);
    try {
      await action();
    } catch (cause) {
      setError(errorText(cause));
    } finally {
      setRunning("");
    }
  }

  const exportLibrary = () => perform("正在创建 SQLite 快照并校验附件…", async () => {
    const result = await invoke<BackupReceipt | null>("create_local_backup");
    if (result) {
      setMessage({
        text: `已备份 ${result.itemCount} 篇文献、${result.attachmentCount} 份文档`,
        path: result.path,
      });
    }
  });

  const recoverLibrary = () => perform("正在校验备份并恢复为独立副本…", async () => {
    const result = await invoke<CopyInfo | null>("restore_local_backup");
    if (result) {
      setMessage({ text: "已恢复为独立副本。可在下方设为下次启动的文献库。", path: result.path });
      setStatus(await invoke<BackupStatus>("backup_status"));
    }
  });

  const selectForStartup = (id: string) => perform("正在保存启动文献库…", async () => {
    await invoke<void>("set_next_library", { id });
    setStatus(await invoke<BackupStatus>("backup_status"));
    setMessage({ text: "已保存。退出并重新打开阅笺后生效。" });
  });

  return <Dialog title="备份与恢复" onClose={() => { if (!running) close(); }} className="backup-dialog">
    <div className="dialog-body">
      <div className="backup-actions">
        <button type="button" className="primary" disabled={!!running || !status?.activeId}
          onClick={() => void exportLibrary()}><Download size={17} />备份当前文献库</button>
        <button type="button" className="secondary" disabled={!!running}
          onClick={() => void recoverLibrary()}><ArchiveRestore size={17} />从备份恢复</button>
      </div>
      <p className="muted">备份包含书目、受管 PDF、阅读位置和批注。恢复会创建独立的本机副本。</p>
      {running && <p className="backup-message" role="status"><span className="spinner small" />{running}</p>}
      {error && <p className="form-error" role="alert">{error}</p>}
      {message && <div className="backup-message backup-success" role="status"><Check size={17} />
        <div>{message.text}{message.path && <div className="backup-path">{message.path}</div>}</div>
      </div>}
      {status && <section className="backup-copies" aria-label="本机文献库">
        <h3>本机文献库</h3>
        {status.selectionWarning && <p className="form-error" role="alert">{status.selectionWarning}</p>}
        <ul>
          {status.copies.map(copy => <li key={copy.id}>
            <HardDrive size={17} />
            <div className="backup-copy-name">
              <strong>{copy.restoredAt === null ? "原文献库" : `恢复副本 ${date.format(copy.restoredAt * 1000)}`}</strong>
              <small>{[
                copy.id === status.activeId && "当前打开",
                copy.id === status.nextId && "下次启动",
              ].filter(Boolean).join(" · ") || copy.id}</small>
            </div>
            {copy.id !== status.nextId && <button type="button" className="secondary" disabled={!!running}
              onClick={() => void selectForStartup(copy.id)}>下次打开</button>}
          </li>)}
        </ul>
      </section>}
    </div>
  </Dialog>;
}
