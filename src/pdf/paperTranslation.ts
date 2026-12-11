import { useEffect, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { profileFor } from "../aiTasks";
import { errorText } from "../library";
import type { ModelSettings } from "../ModelHubDialog";
import type { PdfDocument, PdfTextRun } from "./renderer";
import { referenceBoundary, translationRegions, translationPrompt, verifyTranslations } from "./translationText";
import type { PageTranslation, ReferenceBoundary, TranslationEntries, TranslationMode } from "./translationText";

export function usePaperTranslation(pdf: PdfDocument | null, page: number, mode?: TranslationMode) {
  const [pages, setPages] = useState(new Map<number, PageTranslation>());
  const [status, setStatus] = useState("");
  const [failure, setFailure] = useState<{ page: number; text: string } | null>(null);
  const [attempt, retry] = useState<{ page: number } | null>(null);
  const finished = pages.has(page);
  const enabled = Boolean(mode);
  const reference = useRef<{ pdf: PdfDocument; checked: number; page: number; boundary: ReferenceBoundary | null } | null>(null);
  useEffect(() => {
    if (!pdf || !enabled || finished) return;
    const controller = new AbortController();
    const { signal } = controller;
    let requestId: string | null = null;
    const complete = (translation: PageTranslation) => {
      if (signal.aborted) return;
      setPages(old => {
        const next = new Map(old);
        if (next.size >= 32) next.delete(next.keys().next().value!);
        next.set(page, translation);
        return next;
      });
      setStatus(Object.keys(translation.entries).length ? "" : "这页保留原文。");
    };
    setFailure(null);
    setStatus("正在识别参考文献…");
    async function translate(document: PdfDocument) {
      try {
        if (reference.current?.pdf !== document) reference.current = { pdf: document, checked: 0, page: Infinity, boundary: null };
        const scan = reference.current;
        // A bibliography can continue without another heading.
        let runs: PdfTextRun[] | undefined;
        while (scan.checked < page && scan.page === Infinity) {
          const next = scan.checked + 1;
          const candidate = await document.textLayout(next, signal);
          signal.throwIfAborted();
          scan.checked = next;
          if (next === page) runs = candidate;
          const heading = referenceBoundary(candidate);
          if (heading) { scan.page = next; scan.boundary = heading; }
        }
        if (scan.page < page) { complete({ regions: [], entries: {} }); return; }
        runs ??= await document.textLayout(page, signal);
        signal.throwIfAborted();
        const lines = translationRegions(runs, scan.page === page ? scan.boundary : null);
        if (!lines.length) { complete({ regions: [], entries: {} }); return; }
        const configuration = await invoke<ModelSettings>("list_models");
        signal.throwIfAborted();
        const profile = profileFor(configuration.hub, "translate");
        if (!profile) throw new Error("请先在模型设置中保存翻译模型。");
        const entries: TranslationEntries = {};
        const limit = Math.max(1, Math.min(14, Math.floor(profile.maxOutputTokens / 48)));
        for (let offset = 0; offset < lines.length; offset += limit) {
          signal.throwIfAborted();
          const batch = lines.slice(offset, offset + limit);
          setStatus(`正在翻译第 ${page} 页（${offset}/${lines.length} 行）…`);
          requestId = crypto.randomUUID();
          const output = new Channel<string>();
          output.onmessage = () => undefined;
          const response = await invoke<{ text: string }>("run_model", {
            requestId, profile, key: "", prompt: translationPrompt(batch), probe: false, fresh: attempt?.page === page, output,
          });
          requestId = null;
          signal.throwIfAborted();
          const result = verifyTranslations(response.text, batch);
          if (!result) throw new Error("模型返回的译文没有正确对应原行，请重试或更换模型。");
          Object.assign(entries, result);
        }
        complete({ regions: lines, entries });
      } catch (cause) {
        if (!signal.aborted) {
          setFailure({ page, text: errorText(cause) });
          setStatus("");
        }
      }
    }
    void translate(pdf);
    return () => {
      controller.abort();
      if (requestId) void invoke("cancel_model", { requestId }).catch(() => undefined);
    };
  }, [pdf, page, enabled, attempt, finished]);
  return { pages, status: finished ? (Object.keys(pages.get(page)!.entries).length ? "" : "这页保留原文。") : status,
    error: failure?.page === page ? failure.text : "", retry: () => retry({ page }) };
}
