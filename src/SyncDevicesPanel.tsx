import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { errorText } from "./library";

type Peer = { id: string; paused: boolean };
type Devices = { localId: string; peers: Peer[] };

export function SyncDevicesPanel({ revision, syncRunning }: { revision: number; syncRunning: boolean }) {
  const [devices, setDevices] = useState<Devices | null>(null);
  const [changing, setChanging] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    let current = true;
    setError("");
    void invoke<Devices>("list_sync_devices").then(value => {
      if (current) setDevices(value);
    }).catch(cause => {
      if (current) setError(errorText(cause));
    });
    return () => { current = false; };
  }, [revision]);

  async function toggle(peer: Peer) {
    setChanging(true);
    setError("");
    try {
      setDevices(await invoke<Devices>("set_sync_device_paused", { id: peer.id, paused: !peer.paused }));
    } catch (cause) {
      setError(errorText(cause));
    } finally {
      setChanging(false);
    }
  }

  return <details className="sync-devices">
    <summary>同步副本{devices && `（${devices.peers.length}）`}</summary>
    {error && <p className="form-error" role="alert">{error}</p>}
    {!devices && !error && <p className="muted" role="status">正在读取副本…</p>}
    {devices && <>
      <p className="muted">本机副本 <code>{devices.localId}</code></p>
      {devices.peers.length ? <>
        <p className="muted">暂停接收只影响本机。恢复后可继续接收该副本保留在传输目录或服务上的同步包。</p>
        <ul>{devices.peers.map(peer => <li key={peer.id}>
          <div><code>{peer.id}</code><small>{peer.paused ? "接收已暂停" : "接收已开启"}</small></div>
          <button type="button" className="secondary" disabled={changing || syncRunning}
            aria-label={`${peer.paused ? "恢复" : "暂停"}接收副本 ${peer.id}`}
            onClick={() => void toggle(peer)}>{peer.paused ? "恢复接收" : "暂停接收"}</button>
        </li>)}</ul>
      </> : <p className="muted">暂无其他副本。收到同步包后会在这里显示。</p>}
    </>}
  </details>;
}
