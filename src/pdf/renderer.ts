import type { PdfQuad } from "./geometry";

export interface PdfByteSource {
  byteLength: number;
  read(offset: number, length: number): Promise<ArrayBuffer>;
}

const ipcRangeLimit = 512 * 1024;

export async function readPdfBytes(source: PdfByteSource, begin: number, end: number, signal: AbortSignal) {
  if (!Number.isSafeInteger(begin) || !Number.isSafeInteger(end) || begin < 0 || end <= begin || end > source.byteLength) {
    throw new Error("PDF 文件字节范围无效。");
  }
  async function readChunk(offset: number, length: number) {
    signal.throwIfAborted();
    const result = await source.read(offset, length);
    signal.throwIfAborted();
    if (result.byteLength !== length) throw new Error("PDF 文件读取不完整。");
    return new Uint8Array(result);
  }
  const length = end - begin;
  if (length <= ipcRangeLimit) return readChunk(begin, length);
  const range = new Uint8Array(length);
  for (let offset = begin; offset < end; offset += ipcRangeLimit) {
    const chunk = await readChunk(offset, Math.min(ipcRangeLimit, end - offset));
    range.set(chunk, offset - begin);
  }
  return range;
}

export type PdfOutlineEntry = {
  title: string;
  children: PdfOutlineEntry[];
  destination: (() => Promise<number>) | null;
};

/** Text geometry in unscaled reader coordinates, in the order used by the text layer. */
export type PdfTextRun = {
  text: string;
  x: number;
  baseline: number;
  width: number;
  height: number;
  horizontal: boolean;
};

export type PdfPageView = {
  canvas: HTMLCanvasElement;
  textLayer: HTMLElement;
  textRuns: readonly HTMLElement[];
  width: number;
  height: number;
  scale: number;
  toQuad(rect: { left: number; top: number; right: number; bottom: number }): PdfQuad | null;
  toViewport(quad: PdfQuad): number[][];
};

export interface PdfDocument {
  pageCount: number;
  render(page: number, options: { width: number; zoom: number | null }, signal: AbortSignal): Promise<PdfPageView>;
  outline(): Promise<PdfOutlineEntry[]>;
  text(page: number, signal: AbortSignal): Promise<string>;
  textLayout(page: number, signal: AbortSignal): Promise<PdfTextRun[]>;
  close(): Promise<void>;
}

export interface PdfRenderer {
  load(source: PdfByteSource, signal: AbortSignal, password?: string): Promise<PdfDocument>;
}
