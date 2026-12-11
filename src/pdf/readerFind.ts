import { useEffect, useLayoutEffect, useState } from "react";
import { errorText } from "../library";
import type { PdfDocument } from "./renderer";
import type { TranslationMode } from "./translationText";
import type { PaperTurn } from "./PaperChat";
import { buildTextMatches, matchExcerpt } from "./searchText";

export type ReaderPanelKind = "outline" | "find" | "annotations" | "ai";
export type FindHit = { page: number; occurrence: number; excerpt: string };

type FindState = {
  request: { term: string } | null;
  hits: FindHit[];
  active: number | null;
  nextPage: number;
  status: "idle" | "scanning" | "done" | "limited" | "stopped" | "error";
  error?: string;
};

const emptyFind: FindState = { request: null, hits: [], active: null, nextPage: 1, status: "idle" };
const hitLimit = 1000;

export type ReaderViewState = { panel?: ReaderPanelKind | null; draft?: string; find?: FindState; chat?: PaperTurn[]; chatDraft?: string; translationMode?: TranslationMode };

export function useReaderFind(pdf: PdfDocument | null, view: ReaderViewState) {
  const [draft, setDraft] = useState(view.draft ?? "");
  const [find, setFind] = useState(view.find ?? emptyFind);
  const { request, status } = find;
  useLayoutEffect(() => {
    view.draft = draft;
    view.find = find;
  }, [view, draft, find]);

  useEffect(() => {
    if (!pdf || !request || status !== "scanning") return;
    const initial = view.find ?? emptyFind;
    const { pageCount } = pdf;
    const controller = new AbortController();
    const { signal } = controller;
    const matches = buildTextMatches(request.term);
    const hits = [...initial.hits];
    let page = initial.nextPage;
    function publish(nextPage: number, status: FindState["status"], error?: string) {
      const snapshot = hits.slice();
      setFind(current => current.request === request && current.status === "scanning"
        ? { ...current, nextPage, status, hits: snapshot, error } : current);
    }
    async function scan(document: PdfDocument) {
      try {
        for (; page <= pageCount; page++) {
          const text = await document.text(page, signal);
          signal.throwIfAborted();
          const firstHit = hits.length === 0;
          let occurrence = 0;
          for (const match of matches(text)) {
            if (hits.length === hitLimit) {
              publish(page, "limited");
              return;
            }
            hits.push({ page, occurrence: occurrence++, excerpt: matchExcerpt(text, match) });
          }
          if (page % 8 === 0 || (firstHit && hits.length > 0)) publish(page + 1, "scanning");
        }
        publish(page, "done");
      } catch (cause) {
        if (!signal.aborted) publish(page, "error", errorText(cause));
      }
    }
    void scan(pdf);
    return () => controller.abort();
  }, [pdf, request, status, view]);

  return {
    draft, setDraft, find,
    start(term: string) { setFind({ ...emptyFind, request: { term }, status: "scanning" }); },
    stop() { setFind(current => ({ ...current, status: "stopped" })); },
    select(index: number) { setFind(current => ({ ...current, active: index })); },
  };
}
