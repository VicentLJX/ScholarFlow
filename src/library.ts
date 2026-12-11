import { invoke } from "@tauri-apps/api/core";

export type GroupKind = "collection" | "tag";
export type Area = { kind: "all" } | { kind: "favorites" } | { kind: GroupKind; id: number };
export type Group = { id: number; name: string; count: number };
export type Metadata = {
  title: string;
  authors: string;
  year: number | null;
  publication: string;
  doi: string;
  abstractText: string;
};
export type Item = Pick<Metadata, "title" | "authors" | "year" | "publication"> & {
  id: number;
  favorite: boolean;
  addedAt: number;
  attachmentCount: number;
};
export type Attachment = { id: number; filename: string; sha256: string; byteSize: number; available: boolean };
export type Detail = {
  id: number;
  metadata: Metadata;
  favorite: boolean;
  addedAt: number;
  attachments: Attachment[];
  collections: Group[];
  tags: Group[];
};
export type Snapshot = {
  items: Item[];
  total: number;
  favorites: number;
  collections: Group[];
  tags: Group[];
};
type ImportReport = {
  items: { itemId: number; attachmentId: number; status: "imported" | "duplicate" }[];
  errors: string[];
};

export const library = {
  snapshot: (area: Area, query: string) => invoke<Snapshot>("library_snapshot", { area, query }),
  detail: (id: number) => invoke<Detail>("item_detail", { id }),
  update: (id: number, metadata: Metadata) => invoke<void>("update_metadata", { id, metadata }),
  favorite: (id: number, value: boolean) => invoke<void>("set_favorite", { id, value }),
  addGroup: (kind: GroupKind, name: string) => invoke<number>("create_group", { kind, name }),
  renameGroup: (kind: GroupKind, id: number, name: string) => invoke<void>("rename_group", { kind, id, name }),
  removeGroup: (kind: GroupKind, id: number) => invoke<void>("remove_group", { kind, id }),
  setGroup: (kind: GroupKind, groupId: number, id: number, assigned: boolean) =>
    invoke<void>("set_group", { kind, groupId, id, assigned }),
  import: (itemId: number | null) => invoke<ImportReport>("import_pdfs", { itemId }),
  openPdf: (id: number) => invoke<void>("open_pdf", { id }),
  exportPdf: (attachment: Attachment) => invoke<boolean>("export_pdf", { id: attachment.id, filename: attachment.filename }),
  removeAttachment: (id: number) => invoke<void>("remove_attachment", { id }),
  deleteItem: (id: number) => invoke<void>("delete_item", { id }),
};

export function attachmentForReading(attachments: Attachment[], attachmentId?: number) {
  const candidates = attachmentId === undefined ? attachments : attachments.filter(file => file.id === attachmentId);
  const file = candidates.find(file => file.available);
  if (file) return file;
  if (candidates.length) throw new Error("PDF 附件尚未下载，请先同步再打开。");
  throw new Error(attachmentId === undefined ? "这篇文献没有 PDF 附件。" : "此 PDF 附件已移除。");
}

export function errorText(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

export function groupLabel(kind: GroupKind) {
  return kind === "collection" ? "收藏夹" : "标签";
}

export function areaTitle(area: Area, snapshot: Snapshot | null) {
  if (area.kind === "all") return "所有文献";
  if (area.kind === "favorites") return "星标文献";
  const groups = area.kind === "collection" ? snapshot?.collections : snapshot?.tags;
  return groups?.find(group => group.id === area.id)?.name ?? groupLabel(area.kind);
}
