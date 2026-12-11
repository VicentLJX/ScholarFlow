import { invoke } from "@tauri-apps/api/core";
import type { PdfQuad } from "./geometry";

export type ReadingOffset = { x: number; y: number };
export type ReadingProgress = { page: number; zoom: number | null; position?: ReadingOffset | null };
export type HighlightDraft = { text: string; quads: PdfQuad[] };
export type Annotation = HighlightDraft & { id: string; page: number; note: string };
export type AnnotationTarget = { id: string };
type ReaderState = ReadingProgress & { annotations: Annotation[] };

const pending = new Map<number, Promise<unknown>>();

function write<T>(id: number, operation: () => Promise<T>) {
  const previous = pending.get(id);
  const result = (previous?.catch(() => undefined) ?? Promise.resolve()).then(operation);
  pending.set(id, result);
  const release = () => { if (pending.get(id) === result) pending.delete(id); };
  void result.then(release, release);
  return result;
}

export const readerState = {
  async load(id: number) {
    await pending.get(id)?.catch(() => undefined);
    return invoke<ReaderState>("reader_state", { id });
  },
  writeProgress: (id: number, progress: ReadingProgress) =>
    write(id, () => invoke<void>("save_reading_progress", { id, ...progress })),
  create: (id: number, page: number, draft: HighlightDraft) =>
    write(id, () => invoke<Annotation>("create_annotation", { id, page, ...draft, note: "" })),
  update: (id: number, annotationId: string, note: string) =>
    write(id, () => invoke<void>("update_annotation", { id, annotationId, note })),
  delete: (id: number, annotationId: string) =>
    write(id, () => invoke<void>("delete_annotation", { id, annotationId })),
};
