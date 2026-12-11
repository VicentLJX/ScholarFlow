export type PageSize = { width: number; height: number };
export type PageBox = PageSize & { top: number; scale: number };

export const pageInset = 24;
const pageGap = 18;
const estimatedSize: PageSize = { width: 612, height: 792 };

type Layout = { pages: PageBox[]; width: number; height: number };

export function layoutPages(count: number, sizes: ReadonlyMap<number, PageSize>, viewportWidth: number, zoom: number | null, copies = 1): Layout {
  const available = Math.max(1, viewportWidth - pageInset * 2);
  const fallback = sizes.get(1) ?? estimatedSize;
  let top = pageInset;
  let width = viewportWidth;
  const pages = Array.from({ length: count }, (_, index) => {
    const size = sizes.get(index + 1) ?? fallback;
    const scale = zoom ?? Math.min(available / (copies * size.width), 4);
    const box = { top, width: size.width * scale * copies, height: size.height * scale, scale };
    top += box.height + pageGap;
    width = Math.max(width, box.width + pageInset * 2);
    return box;
  });
  return { pages, width, height: top - pageGap + pageInset };
}

export function pageAt({ pages }: Layout, offset: number) {
  let first = 0;
  let last = pages.length - 1;
  while (first < last) {
    const middle = Math.floor((first + last) / 2);
    if (offset < pages[middle].top + pages[middle].height + pageGap / 2) last = middle;
    else first = middle + 1;
  }
  return first + 1;
}

export function visibleRange(layout: Layout, top: number, height: number): [number, number] {
  return [Math.max(1, pageAt(layout, top) - 1), Math.min(layout.pages.length, pageAt(layout, top + height) + 1)];
}

export function readingAnchor(layout: Layout, top: number, left: number, width: number, height: number, preferredPage?: number) {
  const line = top + height / 4;
  const page = preferredPage ?? pageAt(layout, line);
  const box = layout.pages[page - 1];
  return {
    page,
    x: (left + width / 2 - (layout.width - box.width) / 2) / box.width,
    y: (line - box.top) / box.height,
  };
}

export function restoreAnchor(layout: Layout, anchor: ReturnType<typeof readingAnchor>, width: number, height: number) {
  const box = layout.pages[anchor.page - 1];
  return {
    top: box.top + anchor.y * box.height - height / 4,
    left: (layout.width - box.width) / 2 + anchor.x * box.width - width / 2,
  };
}
