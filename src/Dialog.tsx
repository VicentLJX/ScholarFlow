import { useEffect, useRef, useState } from "react";
import type { FormEvent, ReactNode } from "react";
import { X } from "lucide-react";
import { errorText } from "./library";

export function Dialog({ title, children, onClose, className = "" }: {
  title: string;
  children: ReactNode;
  onClose: () => void;
  className?: string;
}) {
  const node = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = node.current;
    dialog?.showModal();
    const field = dialog?.querySelector<HTMLInputElement>("[data-dialog-focus]");
    field?.focus();
    field?.select();
    return () => dialog?.close();
  }, []);
  return <dialog
    className={`dialog ${className}`}
    aria-label={title}
    ref={node}
    onCancel={event => { event.preventDefault(); onClose(); }}
  >
    <div className="dialog-header">
      <h2>{title}</h2>
      <button type="button" className="icon-button" onClick={onClose} aria-label="关闭"><X size={17} /></button>
    </div>
    {children}
  </dialog>;
}

export function ActionDialog({ title, children, onClose, onSubmit, submitLabel, destructive = false }: {
  title: string;
  children: ReactNode;
  onClose: () => void;
  onSubmit: (data: FormData) => Promise<void>;
  submitLabel: string;
  destructive?: boolean;
}) {
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState("");
  const close = () => { if (!submitting) onClose(); };

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitting) return;
    const data = new FormData(event.currentTarget);
    setSubmitting(true);
    setError("");
    try {
      await onSubmit(data);
      onClose();
    } catch (cause) {
      setError(errorText(cause));
      setSubmitting(false);
    }
  }

  return <Dialog title={title} onClose={close}>
    <form onSubmit={submit}>
      <div className="dialog-body">{children}{error && <p className="form-error" role="alert">{error}</p>}</div>
      <div className="dialog-footer">
        <button className="secondary" type="button" onClick={close} disabled={submitting}>取消</button>
        <button className={destructive ? "danger-button" : "primary"} disabled={submitting}>
          {submitting ? "正在处理…" : submitLabel}
        </button>
      </div>
    </form>
  </Dialog>;
}
