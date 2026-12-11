import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Dialog } from "./Dialog";
import { errorText } from "./library";
import { defaultFields } from "./pdf/evidence";
import { BatchExtractPanel } from "./BatchExtractPanel";

export type MatrixEntry = {
  id: number; itemId: number; title: string; attachmentId: number; filename: string;
  page: number; quote: string; fields: Record<string, string>;
  evidence: { field: string; page: number; quote: string }[];
};

export function MatrixDialog({ close, openSource }: { close: () => void; openSource: (entry: MatrixEntry) => Promise<void> }) {
  const [entries, setEntries] = useState<MatrixEntry[] | null>(null);
  const [query, setQuery] = useState("");
  const [hidden, setHidden] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [batch, setBatch] = useState(false);
  const [extracting, setExtracting] = useState(false);
  const [version, setVersion] = useState(0);

  useEffect(() => {
    let current = true;
    void invoke<MatrixEntry[]>("list_matrix_entries").then(value => {
      if (current) setEntries(value);
    }).catch(cause => { if (current) setError(errorText(cause)); });
    return () => { current = false; };
  }, [version]);

  const names = new Set(entries?.flatMap(entry => Object.keys(entry.fields)));
  const columns = [...defaultFields.filter(field => names.delete(field)), ...Array.from(names).sort()];
  const visible = columns.filter(name => !hidden.includes(name));
  const filter = query.toLocaleLowerCase().trim();
  const rows = entries?.filter(entry => [entry.title, entry.filename, entry.quote, ...Object.values(entry.fields), ...entry.evidence.map(item => item.quote)]
    .some(value => value.toLocaleLowerCase().includes(filter))) ?? [];

  async function perform(action: () => Promise<void>) {
    setBusy(true); setError(""); setNotice("");
    try { await action(); }
    catch (cause) { setError(errorText(cause)); }
    finally { setBusy(false); }
  }

  return <Dialog title="科研矩阵" onClose={() => { if (!busy && !extracting) close(); }} className="matrix-dialog">
    <div className="dialog-body">
      <div className="matrix-tools">
        <label>筛选记录<input type="search" value={query} onChange={event => setQuery(event.target.value)} /></label>
        <button type="button" className="secondary" disabled={!rows.length || busy} onClick={() => void perform(async () => {
          if (await invoke<boolean>("export_matrix", { ids: rows.map(row => row.id), columns: visible })) {
            setNotice(`已导出 ${rows.length} 条记录。`);
          }
        })}>导出当前 CSV</button>
        <button type="button" className={batch ? "primary" : "secondary"} disabled={extracting} aria-expanded={batch}
          onClick={() => setBatch(value => !value)}>批量提取</button>
      </div>
      {batch && <BatchExtractPanel onBusy={setExtracting} onSaved={() => setVersion(value => value + 1)} />}
      {error && <p className="form-error" role="alert">{error}</p>}
      {notice && <p className="muted" role="status">{notice}</p>}
      {!entries && !error && <p className="muted" role="status">正在读取矩阵…</p>}
      {entries?.length === 0 && <p className="muted">还没有提取记录。打开文档，对选区或整篇文献运行结构化提取后，可将结果保存到这里。</p>}
      {!!columns.length && <details className="matrix-columns">
        <summary>显示字段</summary>
        <div>{columns.map(name => <label key={name}><input type="checkbox" checked={!hidden.includes(name)} onChange={event => {
          const checked = event.target.checked;
          setHidden(previous => checked ? previous.filter(field => field !== name) : [...previous, name]);
        }} />{name}</label>)}</div>
      </details>}
      {!!entries?.length && !rows.length && <p className="muted">没有匹配的记录。</p>}
      {!!rows.length && <div className="matrix-scroll" tabIndex={0} role="region" aria-label="科研数据表">
        <table><thead><tr><th scope="col">文献与来源</th>{visible.map(name => <th scope="col" key={name}>{name}</th>)}
          <th scope="col">原文引文</th></tr></thead>
          <tbody>{rows.map(row => <tr key={row.id}>
            <th scope="row"><strong>{row.title}</strong><button type="button" className="secondary"
              aria-label={`打开 ${row.filename} 第 ${row.page} 页`} disabled={busy || extracting} onClick={() => void perform(() => openSource(row))}>第 {row.page} 页</button></th>
            {visible.map(name => {
              const cited = row.evidence.find(item => item.field === name);
              return <td key={name}>{row.fields[name] ?? "—"}{cited && <button type="button" className="matrix-evidence" disabled={busy || extracting}
                title={cited.quote} aria-label={`打开 ${name} 的来源：第 ${cited.page} 页`}
                onClick={() => void perform(() => openSource({ ...row, page: cited.page }))}>第 {cited.page} 页</button>}</td>;
            })}<td>{row.evidence.length ? "各字段引文见单元格页码提示" : row.quote}</td>
          </tr>)}</tbody>
        </table>
      </div>}
    </div>
  </Dialog>;
}
