import { getDocument, GlobalWorkerOptions, PDFDataRangeTransport, TextLayer } from "pdfjs-dist";
import type { PDFDocumentProxy } from "pdfjs-dist";
import worker from "pdfjs-dist/build/pdf.worker.min.mjs?url";
import { canvasScale, normalizedQuad, projectQuad } from "./geometry";
import type { PdfByteSource, PdfOutlineEntry, PdfRenderer } from "./renderer";
import { layoutTextRuns } from "./pdfTextLayout";
import { readPdfBytes } from "./renderer";

GlobalWorkerOptions.workerSrc = worker;

const pdfChunkSize = 64 * 1024;
const maxCachedTextPages = 256;
const maxCachedTextCharacters = 512 * 1024;

class RangeTransport extends PDFDataRangeTransport {
  private readonly controller = new AbortController();
  get signal() { return this.controller.signal; }
  failure: unknown;
  onFailure: () => void = () => undefined;

  constructor(private readonly source: PdfByteSource, initial: Uint8Array) {
    super(source.byteLength, initial, true);
  }

  override requestDataRange(begin: number, end: number) {
    const { signal } = this;
    void readPdfBytes(this.source, begin, end, signal).then(bytes => {
      if (!signal.aborted) this.onDataRange(begin, bytes);
    }).catch(cause => {
      if (signal.aborted) return;
      this.failure = cause;
      this.abort();
      this.onFailure();
    });
  }

  override abort() {
    this.controller.abort();
  }
}

type UpstreamOutline = NonNullable<Awaited<ReturnType<PDFDocumentProxy["getOutline"]>>>;

function localOutline(pdf: PDFDocumentProxy, entries: UpstreamOutline): PdfOutlineEntry[] {
  return entries.map(({ title, dest, items }) => ({
    title,
    children: localOutline(pdf, items),
    destination: dest == null ? null : async () => {
      const target = typeof dest === "string" ? await pdf.getDestination(dest) : dest;
      const ref = target?.[0];
      if (Number.isInteger(ref) && ref >= 0 && ref < pdf.numPages) return ref + 1;
      if (ref && typeof ref === "object" && Number.isInteger(ref.num) && Number.isInteger(ref.gen)) {
        return (await pdf.getPageIndex(ref)) + 1;
      }
      throw new Error("目录项没有有效的页码。");
    },
  }));
}

export const pdfjsRenderer: PdfRenderer = {
  async load(source, signal, password) {
    const first = await readPdfBytes(source, 0, Math.min(source.byteLength, pdfChunkSize), signal);
    const resources = new URL("pdfjs/", document.baseURI).href;
    const transport = new RangeTransport(source, first);
    const loading = getDocument({
      password,
      range: transport,
      rangeChunkSize: pdfChunkSize,
      disableAutoFetch: true,
      disableStream: true,
      cMapUrl: `${resources}cmaps/`,
      cMapPacked: true,
      standardFontDataUrl: `${resources}standard_fonts/`,
      iccUrl: `${resources}iccs/`,
      wasmUrl: `${resources}wasm/`,
    });
    let closing: Promise<void> | undefined;
    const close = () => {
      transport.abort();
      closing ??= loading.destroy();
      return closing;
    };
    const abort = () => { void close().catch(() => undefined); };
    transport.onFailure = abort;
    signal.addEventListener("abort", abort, { once: true });

    async function read<T>(operation: () => Promise<T>, operationSignal?: AbortSignal): Promise<T> {
      const signals = operationSignal ? [transport.signal, operationSignal] : [transport.signal];
      let rejectOnAbort: (reason: unknown) => void = () => undefined;
      const aborted = new Promise<never>((_, reject) => { rejectOnAbort = reject; });
      const handleAbort = () => rejectOnAbort(signals.find(signal => signal.aborted)?.reason);
      try {
        for (const signal of signals) {
          signal.throwIfAborted();
          signal.addEventListener("abort", handleAbort, { once: true });
        }
        return await Promise.race([operation(), aborted]);
      } catch (cause) {
        throw transport.failure ?? cause;
      } finally {
        for (const signal of signals) signal.removeEventListener("abort", handleAbort);
      }
    }

    try {
      signal.throwIfAborted();
      const pdf = await read(() => loading.promise);
      signal.throwIfAborted();
      const textCache = new Map<number, string>();
      let cachedCharacters = 0;
      return {
        pageCount: pdf.numPages,
        render: (number, { width, zoom }, renderSignal) => read(async () => {
          renderSignal.throwIfAborted();
          const page = await pdf.getPage(number);
          renderSignal.throwIfAborted();
          const base = page.getViewport({ scale: 1 });
          const fit = Math.min(width / base.width, 4);
          const { screen, bitmap } = canvasScale(base.width, base.width * (zoom ?? fit), window.devicePixelRatio, base.height);
          const viewport = page.getViewport({ scale: screen });
          const canvas = document.createElement("canvas");
          canvas.width = Math.max(1, Math.floor(base.width * bitmap));
          canvas.height = Math.max(1, Math.floor(base.height * bitmap));
          canvas.setAttribute("aria-hidden", "true");
          const textLayer = document.createElement("div");
          textLayer.className = "reader-text-layer";
          textLayer.style.setProperty("--total-scale-factor", String(screen * page.userUnit));
          // Match the locale PDF.js uses when measuring text in its canvas.
          // An unspecified PDF language must not inherit the app's Chinese locale.
          textLayer.lang = "";
          let textLanguage: string | null = null;
          const textContentSource = page.streamTextContent().pipeThrough(new TransformStream({
            transform(chunk, output) {
              const language: string | null = chunk.lang ?? null;
              if (textLanguage === null && language !== null) {
                textLanguage = language;
                textLayer.lang = language;
              }
              output.enqueue(chunk);
            },
          }));
          const text = new TextLayer({ container: textLayer, viewport, textContentSource });
          const sideways = viewport.rotation % 180 !== 0;
          textLayer.style.width = `${sideways ? viewport.height : viewport.width}px`;
          textLayer.style.height = `${sideways ? viewport.width : viewport.height}px`;
          const factorX = canvas.width / viewport.width;
          const factorY = canvas.height / viewport.height;
          const render = page.render({ canvas, viewport, transform: [factorX, 0, 0, factorY, 0, 0] });
          const cancel = () => { render.cancel(); text.cancel(); };
          renderSignal.addEventListener("abort", cancel, { once: true });
          let done = false;
          try {
            await Promise.all([render.promise, text.render()]);
            renderSignal.throwIfAborted();
            done = true;
            return {
              width: viewport.width,
              height: viewport.height,
              scale: screen,
              canvas,
              textLayer,
              textRuns: text.textDivs,
              toQuad: rect => normalizedQuad(rect, viewport),
              toViewport: quad => projectQuad(quad, viewport),
            };
          } finally {
            renderSignal.removeEventListener("abort", cancel);
            if (!done) cancel();
            page.cleanup();
          }
        }, renderSignal),
        outline: () => read(async () => localOutline(pdf, (await pdf.getOutline()) ?? [])),
        text: (number, textSignal) => read(async () => {
          textSignal.throwIfAborted();
          const cached = textCache.get(number);
          if (cached !== undefined) return cached;
          const page = await pdf.getPage(number);
          textSignal.throwIfAborted();
          const reader = page.streamTextContent().getReader();
          const cancel = () => { void reader.cancel().catch(() => undefined); };
          textSignal.addEventListener("abort", cancel, { once: true });
          try {
            const parts: string[] = [];
            while (true) {
              const entry = await reader.read();
              textSignal.throwIfAborted();
              if (entry.done) {
                const text = parts.join("");
                if (!textCache.has(number) && textCache.size < maxCachedTextPages && cachedCharacters + text.length <= maxCachedTextCharacters) {
                  textCache.set(number, text);
                  cachedCharacters += text.length;
                }
                return text;
              }
              for (const item of entry.value.items) {
                if ("str" in item) parts.push(item.hasEOL ? `${item.str}\n` : item.str);
              }
            }
          } finally {
            textSignal.removeEventListener("abort", cancel);
            reader.releaseLock();
            page.cleanup();
          }
        }, textSignal),
        textLayout: (number, textSignal) => read(async () => {
          const page = await pdf.getPage(number);
          const viewport = page.getViewport({ scale: 1 });
          try {
            textSignal.throwIfAborted();
            const content = await page.getTextContent();
            textSignal.throwIfAborted();
            return layoutTextRuns(content, viewport, page.userUnit);
          } finally { page.cleanup(); }
        }, textSignal),
        close,
      };
    } catch (cause) {
      void close().catch(() => undefined);
      throw cause;
    } finally {
      signal.removeEventListener("abort", abort);
    }
  },
};
