import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { Dialog } from "./Dialog";
import { errorText } from "./library";

type Selection = {
  token: number;
  preview: {
    itemCount: number;
    pdfCount: number;
    skippedCount: number;
    titles: string[];
  };
};

type MigrationReport = {
  runId: number;
  importedItems: number;
  existingItems: number;
  importedAttachments: number;
  existingAttachments: number;
  skipped: number;
  failed: number;
  issues: { sourceItemId: number; status: string; message: string }[];
};

type Step = "choose" | "import" | "rollback";

export function ZoteroMigration({ onClose, onChanged }: {
  onClose: () => void;
  onChanged: () => void;
}) {
  const [selection, setSelection] = useState<Selection>();
  const [report, setReport] = useState<MigrationReport>();
  const [busy, setBusy] = useState<Step>();
  const [confirmRollback, setConfirmRollback] = useState(false);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");

  useEffect(() => {
    let mounted = true;
    invoke<MigrationReport | null>("latest_zotero_report").then(last => {
      if (mounted && last) setReport(current => current ?? last);
    }).catch(cause => {
      if (mounted) setError(errorText(cause));
    });
    return () => { mounted = false; };
  }, []);

  function close() {
    if (busy) return;
    if (selection) void invoke("discard_zotero", { token: selection.token }).catch(() => {});
    onClose();
  }

  async function choose() {
    setBusy("choose");
    setError("");
    setNotice("");
    setSelection(undefined);
    setConfirmRollback(false);
    try {
      const picked = await invoke<Selection | null>("preview_zotero");
      if (picked) setSelection(picked);
    } catch (cause) {
      setError(errorText(cause));
    } finally {
      setBusy(undefined);
    }
  }

  async function execute() {
    if (!selection) return;
    setBusy("import");
    setError("");
    setNotice("");
    setSelection(undefined);
    try {
      const migrated = await invoke<MigrationReport>("execute_zotero", { token: selection.token });
      setReport(migrated);
      onChanged();
    } catch (cause) {
      setError(errorText(cause));
    } finally {
      setBusy(undefined);
    }
  }

  async function rollback() {
    if (!report) return;
    setBusy("rollback");
    setError("");
    setNotice("");
    try {
      await invoke<number>("rollback_zotero", { runId: report.runId });
      setReport(undefined);
      setConfirmRollback(false);
      onChanged();
      setNotice("已撤销本次迁移。");
      const previous = await invoke<MigrationReport | null>("latest_zotero_report");
      if (previous) setReport(previous);
    } catch (cause) {
      setError(errorText(cause));
    } finally {
      setBusy(undefined);
    }
  }

  const preview = selection?.preview;
  const formatted = new Intl.NumberFormat("zh-CN");
  return <Dialog title="从 Zotero 迁移" onClose={close} className="backup-dialog">
    <div className="dialog-body">
      <p>退出 Zotero 后，选择数据目录中的 <code>zotero.sqlite</code>。阅笺会以只读方式打开源库，迁移个人库的文献、标签、收藏和本地存储的 PDF。</p>
      {preview ? <section aria-label="迁移预览">
        <p><strong>{formatted.format(preview.itemCount)}</strong> 篇可迁移文献 · <strong>{formatted.format(preview.pdfCount)}</strong> 份可读取 PDF</p>
        {preview.skippedCount > 0 && <p>{formatted.format(preview.skippedCount)} 条预计跳过或读取失败</p>}
        {preview.titles.length > 0 && <ul>
          {preview.titles.map((title, index) => <li key={index}>{title}</li>)}
        </ul>}
      </section> : report && <section aria-label="最近的迁移">
        <p><strong>{formatted.format(report.importedItems)}</strong> 篇新文献 · <strong>{formatted.format(report.importedAttachments)}</strong> 份新 PDF</p>
        <p>已存在 {formatted.format(report.existingItems)} 篇文献、{formatted.format(report.existingAttachments)} 份文档 · 跳过 {formatted.format(report.skipped)} 条 · 失败 {formatted.format(report.failed)} 条</p>
        {report.issues.length > 0 && <details>
          <summary>查看跳过和失败的条目</summary>
          <ul>{report.issues.map((issue, index) => <li key={index}>
            Zotero 条目 {issue.sourceItemId} · {issue.status === "failed" ? "失败" : "跳过"} · {issue.message}
          </li>)}</ul>
          {report.skipped + report.failed > report.issues.length && <p>显示前 {report.issues.length} 条。完整记录已保存在本地库。</p>}
        </details>}
      </section>}
      {confirmRollback && <p role="status">撤销会移除本次加入的文献和附件。您编辑过的文献和已经保存的阅读记录会受到保护。</p>}
      {notice && <p role="status">{notice}</p>}
      {error && <p className="form-error" role="alert">{error}</p>}
    </div>
    <div className="dialog-footer">
      {confirmRollback ? <>
        <button className="secondary" disabled={Boolean(busy)} onClick={() => setConfirmRollback(false)}>取消</button>
        <button className="danger-button" disabled={Boolean(busy)} onClick={() => void rollback()}>
          {busy === "rollback" ? "正在撤销…" : "确认撤销"}
        </button>
      </> : <>
        {report && !preview && <button className="secondary" disabled={Boolean(busy)} onClick={() => setConfirmRollback(true)}>撤销上次迁移</button>}
        <button className={preview ? "secondary" : "primary"} disabled={Boolean(busy)} onClick={() => void choose()}>
          {busy === "choose" ? "正在读取…" : preview ? "重新选择" : "选择数据库"}
        </button>
        {(preview || busy === "import") && <button className="primary" disabled={Boolean(busy) || !preview?.itemCount} onClick={() => void execute()}>
          {busy === "import" ? "正在迁移…" : "开始迁移"}
        </button>}
      </>}
    </div>
  </Dialog>;
}
