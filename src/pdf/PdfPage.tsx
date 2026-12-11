import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { FileWarning } from "lucide-react";
import { errorText } from "../library";
import type { PdfDocument, PdfPageView } from "./renderer";
import type { Annotation, HighlightDraft, ReadingOffset } from "./readerState";
import type { PdfQuad } from "./geometry";
import { layoutPages, pageInset, readingAnchor, restoreAnchor, visibleRange } from "./scrollLayout";
import type { PageBox, PageSize } from "./scrollLayout";
import type { FindHit } from "./readerFind";
import { TranslatedCanvas } from "./TranslatedCanvas";
import type { PageTranslation, TranslationMode } from "./translationText";
import { buildTextMatches } from "./searchText";

export type PageSelection = { page: number; draft: HighlightDraft };
export type PageNavigation = { page: number; version: number; position?: ReadingOffset | null; find?: boolean };
type PageFocus = { page: number; quad: PdfQuad };

type DocumentProps = {
  pdf: PdfDocument;
  currentPage: number;
  navigation: PageNavigation;
  zoom: number | null;
  annotations: Annotation[];
  activeAnnotation?: string;
  sourceFocus: { page: number; quads: PdfQuad[] } | null;
  focus: PageFocus | null;
  match: FindHit | null;
  term?: string;
  translationMode?: TranslationMode;
  translations: ReadonlyMap<number, PageTranslation>;
  onSelection: (selection: PageSelection | null) => void;
  onPosition: (page: number, position: ReadingOffset) => void;
  onScale: (scale: number) => void;
};

function readSelection(selection: Selection, view: PdfPageView): HighlightDraft | null {
  if (selection.isCollapsed || selection.rangeCount !== 1) return null;
  const range = selection.getRangeAt(0);
  if (!view.textLayer.contains(range.startContainer) || !view.textLayer.contains(range.endContainer)) return null;
  const text = selection.toString().trim();
  if (!text) return null;
  const quads = rangeQuads(range, view);
  return quads.length ? { text, quads } : null;
}

function rangeQuads(range: Range, view: PdfPageView): PdfQuad[] {
  const doc = view.textLayer.ownerDocument;
  const nodes = doc.createTreeWalker(range.commonAncestorContainer, NodeFilter.SHOW_TEXT);
  const sameNode = range.startContainer === range.endContainer && range.startContainer.nodeType === Node.TEXT_NODE;
  const bounds = view.canvas.getBoundingClientRect();
  const scaleX = view.width / bounds.width;
  const scaleY = view.height / bounds.height;
  if (!Number.isFinite(scaleX) || !Number.isFinite(scaleY)) return [];
  const quads: HighlightDraft["quads"] = [];
  const portion = doc.createRange();
  let node = sameNode ? range.startContainer : nodes.nextNode();
  while (node) {
    if (range.intersectsNode(node)) {
      portion.setStart(node, node === range.startContainer ? range.startOffset : 0);
      portion.setEnd(node, node === range.endContainer ? range.endOffset : node.textContent?.length ?? 0);
      for (const rect of portion.getClientRects()) {
        const quad = view.toQuad({
          left: (rect.left - bounds.left) * scaleX,
          top: (rect.top - bounds.top) * scaleY,
          right: (rect.right - bounds.left) * scaleX,
          bottom: (rect.bottom - bounds.top) * scaleY,
        });
        if (quad) quads.push(quad);
      }
      // Keep enough geometry to detect an oversized selection in the toolbar.
      if (quads.length > 256) break;
    }
    node = nodes.nextNode();
  }
  return quads;
}

function searchQuads(view: PdfPageView, term: string, occurrence: number) {
  const doc = view.textLayer.ownerDocument;
  const walker = doc.createTreeWalker(view.textLayer, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
  const parts: string[] = [];
  const segments: { node: Node; start: number; end: number }[] = [];
  let length = 0;
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (node.nodeType === Node.TEXT_NODE) {
      const value = node.textContent ?? "";
      if (!value) continue;
      segments.push({ node, start: length, end: length + value.length });
      parts.push(value);
      length += value.length;
    } else if (node.nodeName === "BR") {
      parts.push("\n");
      length++;
    }
  }
  let index = 0;
  for (const { start, end } of buildTextMatches(term)(parts.join(""))) {
    if (index++ !== occurrence) continue;
    const first = segments.find(segment => start >= segment.start && start < segment.end);
    const last = segments.find(segment => end > segment.start && end <= segment.end);
    if (!first || !last) break;
    const range = doc.createRange();
    range.setStart(first.node, start - first.start);
    range.setEnd(last.node, end - last.start);
    return rangeQuads(range, view);
  }
  return [];
}

export function PdfPage({ pdf, currentPage, navigation, zoom, annotations, activeAnnotation, sourceFocus, focus, match, term, translationMode, translations, onSelection, onPosition, onScale }: DocumentProps) {
  const scroll = useRef<HTMLDivElement>(null);
  const rendered = useRef(new Map<number, PdfPageView>());
  const position = useRef({ top: 0, left: 0 });
  const scrollFrame = useRef(0);
  const focused = useRef(-1);
  const [top, setTop] = useState(0);
  const [viewport, setViewport] = useState({ width: 0, height: 0 });
  const [sizes, setSizes] = useState<ReadonlyMap<number, PageSize>>(() => new Map());
  const copies = translationMode === "parallel" ? 2 : 1;
  const layout = useMemo(() => layoutPages(pdf.pageCount, sizes, viewport.width, zoom, copies), [pdf, sizes, viewport.width, zoom, copies]);
  const previous = useRef<{ layout: typeof layout; viewport: typeof viewport; navigation: number } | null>(null);
  const scale = layout.pages[currentPage - 1].scale;
  const availableWidth = Math.max(1, (viewport.width - pageInset * 2) / copies);

  useLayoutEffect(() => {
    const scroller = scroll.current;
    if (!scroller) return;
    const measure = () => {
      const { clientWidth: width, clientHeight: height } = scroller;
      setViewport(old => old.width === width && old.height === height ? old : { width, height });
    };
    const observer = new ResizeObserver(measure);
    measure();
    observer.observe(scroller);
    return () => {
      observer.disconnect();
      cancelAnimationFrame(scrollFrame.current);
    };
  }, []);

  const move = useCallback((top: number, left: number) => {
    const scroller = scroll.current;
    if (!scroller) return;
    scroller.scrollTo({ top, left, behavior: "instant" });
    position.current = { top: scroller.scrollTop, left: scroller.scrollLeft };
    setTop(position.current.top);
  }, []);

  useLayoutEffect(() => {
    const { width, height } = viewport;
    if (!width || !height) return;
    const before = previous.current;
    previous.current = { layout, viewport, navigation: navigation.version };
    if (!before || before.navigation !== navigation.version) {
      const box = layout.pages[navigation.page - 1];
      const next = navigation.position ? restoreAnchor(layout, { page: navigation.page, ...navigation.position }, width, height) : {
        top: navigation.page === 1 ? 0 : box.top - pageInset / 2,
        left: (layout.width - width) / 2,
      };
      move(next.top, next.left);
    } else {
      const anchor = readingAnchor(before.layout, position.current.top, position.current.left, before.viewport.width, before.viewport.height);
      const next = restoreAnchor(layout, anchor, width, height);
      move(next.top, next.left);
    }
  }, [layout, viewport, navigation, move]);

  useEffect(() => { if (viewport.width) onScale(scale); }, [scale, viewport.width, onScale]);

  useEffect(() => {
    const scroller = scroll.current;
    if (!scroller) return;
    const doc = scroller.ownerDocument;
    let frame = 0;
    function updateSelection() {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const selection = doc.getSelection();
        const origin = selection?.anchorNode;
        const leaf = origin instanceof Element ? origin : origin?.parentElement;
        const page = Number(leaf?.closest<HTMLElement>("[data-pdf-page]")?.dataset.pdfPage);
        const view = rendered.current.get(page);
        const draft = selection && view ? readSelection(selection, view) : null;
        onSelection(draft ? { page, draft } : null);
      });
    }
    doc.addEventListener("selectionchange", updateSelection);
    return () => {
      doc.removeEventListener("selectionchange", updateSelection);
      cancelAnimationFrame(frame);
    };
  }, [onSelection]);

  const remember = useCallback((page: number, view: PdfPageView | null) => {
    if (!view) {
      rendered.current.delete(page);
      return;
    }
    rendered.current.set(page, view);
    const size = { width: view.width / view.scale, height: view.height / view.scale };
    setSizes(old => {
      const known = old.get(page);
      if (known && Math.abs(known.width - size.width) < 0.01 && Math.abs(known.height - size.height) < 0.01) return old;
      const next = new Map(old);
      next.set(page, size);
      return next;
    });
  }, []);

  const focusOn = useCallback((view: PdfPageView, box: PageBox, quad: PdfQuad, page: number) => {
    if (focused.current === navigation.version) return;
    focused.current = navigation.version;
    const [point] = view.toViewport(quad);
    move(box.top + point[1] * box.height / view.height - viewport.height / 4,
      (layout.width - box.width) / 2 + point[0] * box.width / (copies * view.width) - viewport.width / 2);
    const offset = readingAnchor(layout, position.current.top, position.current.left, viewport.width, viewport.height, page);
    onPosition(page, { x: unit(offset.x), y: unit(offset.y) });
  }, [navigation.version, layout, viewport, move, onPosition, copies]);

  const [start, end] = visibleRange(layout, top, viewport.height);
  return <div className="reader-scroll" ref={scroll} role="region" aria-label="文档页面" tabIndex={0} onScroll={() => {
    cancelAnimationFrame(scrollFrame.current);
    scrollFrame.current = requestAnimationFrame(() => {
      const scroller = scroll.current;
      if (!scroller) return;
      const { scrollTop, scrollLeft, clientWidth, clientHeight, scrollHeight } = scroller;
      if (scrollTop === position.current.top && scrollLeft === position.current.left) return;
      position.current = { top: scrollTop, left: scrollLeft };
      setTop(scrollTop);
      const atEnd = scrollTop > 0 && scrollTop + clientHeight >= scrollHeight - 1;
      const anchor = readingAnchor(layout, scrollTop, scrollLeft, clientWidth, clientHeight, atEnd ? pdf.pageCount : undefined);
      onPosition(anchor.page, { x: unit(anchor.x), y: unit(anchor.y) });
    });
  }}>
    <div className="reader-desk" style={{ width: layout.width, height: layout.height }} onMouseDown={event => {
      if (event.button !== 0 || !(event.target instanceof Element) ||
        event.target.closest(".reader-text-layer span[role='presentation'], button")) return;
      // WebKit may start a range in another column when the drag starts on paper.
      event.preventDefault();
      const selection = event.currentTarget.ownerDocument.getSelection();
      if (selection && event.currentTarget.contains(selection.anchorNode)) selection.removeAllRanges();
      scroll.current?.focus({ preventScroll: true });
    }}>
      {viewport.width > 0 && layout.pages.slice(start - 1, end).map((box, index) => {
        const page = start + index;
        return <PageSurface key={page} pdf={pdf} page={page} box={box} width={availableWidth} zoom={zoom}
          annotations={annotations.filter(entry => entry.page === page)} activeAnnotation={activeAnnotation}
          sourceQuads={sourceFocus?.page === page ? sourceFocus.quads : null}
          match={match?.page === page ? match : null} term={term}
          translationMode={translationMode} entries={translations.get(page)}
          jumpToMatch={navigation.find === true && navigation.page === page}
          focusQuad={focus?.page === page ? focus.quad : null} remember={remember} focusOn={focusOn} />;
      })}
    </div>
  </div>;
}

function unit(value: number) {
  return Math.round(Math.min(1, Math.max(0, value)) * 10_000) / 10_000;
}

type SurfaceProps = {
  pdf: PdfDocument;
  page: number;
  box: PageBox;
  width: number;
  zoom: number | null;
  annotations: Annotation[];
  activeAnnotation?: string;
  sourceQuads: PdfQuad[] | null;
  match: FindHit | null;
  term?: string;
  translationMode?: TranslationMode;
  entries?: PageTranslation;
  jumpToMatch: boolean;
  focusQuad: PdfQuad | null;
  remember: (page: number, view: PdfPageView | null) => void;
  focusOn: (view: PdfPageView, box: PageBox, quad: PdfQuad, page: number) => void;
};

function PageSurface({ pdf, page, box, width, zoom, annotations, activeAnnotation, sourceQuads, match, term, translationMode, entries, jumpToMatch, focusQuad, remember, focusOn }: SurfaceProps) {
  const [view, setView] = useState<PdfPageView | null>(null);
  const [matchGeometry, setMatchGeometry] = useState<{ view: PdfPageView; match: FindHit; term: string; quads: PdfQuad[] } | null>(null);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const surface = useRef<HTMLDivElement>(null);
  const hasPainted = useRef(false);
  const renderWidth = zoom === null ? width : 1;

  useEffect(() => {
    const controller = new AbortController();
    setError("");
    // Keep the last canvas and its text layer visible while zoom input settles.
    const timer = window.setTimeout(() => {
      void pdf.render(page, { width: renderWidth, zoom }, controller.signal).then(next => {
        if (!controller.signal.aborted) setView(next);
      }).catch(cause => {
        if (!controller.signal.aborted) setError(errorText(cause));
      });
    }, hasPainted.current ? 100 : 0);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [pdf, page, renderWidth, zoom, attempt]);

  useLayoutEffect(() => {
    if (!view) return;
    surface.current?.replaceChildren(view.canvas, view.textLayer);
    hasPainted.current = true;
    remember(page, view);
    return () => {
      remember(page, null);
      view.canvas.width = 0;
      view.canvas.height = 0;
    };
  }, [view, page, remember]);

  useLayoutEffect(() => {
    setMatchGeometry(view && term && match ? { view, match, term, quads: searchQuads(view, term, match.occurrence) } : null);
  }, [view, term, match]);

  const matchQuads = matchGeometry && matchGeometry.view === view && matchGeometry.match === match && matchGeometry.term === term
    ? matchGeometry.quads : null;
  useEffect(() => {
    const quad = jumpToMatch ? matchQuads?.[0] : focusQuad;
    if (view && quad) focusOn(view, box, quad, page);
  }, [view, focusOn, box, focusQuad, jumpToMatch, matchQuads, page]);

  const parallel = translationMode === "parallel";
  const widthPerPage = parallel ? box.width / 2 : box.width;
  const mark = (quad: PdfQuad) => `polygon(${view?.toViewport(quad).map(([x, y]) => `${x}px ${y}px`).join(", ")})`;
  return <article className="reader-page" data-pdf-page={page} aria-label={`文档第 ${page} 页`}
    style={{ top: box.top, width: box.width, height: box.height }}>
    <div className="reader-page-contents" hidden={!view}
      style={view ? { width: view.width, height: view.height, transform: `scale(${widthPerPage / view.width}, ${box.height / view.height})` } : undefined}>
      <div className="reader-page-surface" ref={surface} />
      {view && translationMode === "translated" && <TranslatedCanvas view={view} entries={entries} />}
      {view && <div className="reader-highlights" aria-hidden="true">
        {annotations.flatMap(entry => entry.quads.map((quad, index) =>
          <span key={`${entry.id}/${index}`} className={entry.id === activeAnnotation ? "is-current" : undefined}
            style={{ clipPath: mark(quad) }} />))}
        {sourceQuads?.map((quad, index) => <span key={index} className="is-source" style={{ clipPath: mark(quad) }} />)}
        {matchQuads?.map((quad, index) => <span key={`match/${index}`} className="is-search-match" style={{ clipPath: mark(quad) }} />)}
      </div>}
    </div>
    {view && parallel && <div className="reader-page-contents reader-parallel-translation"
      style={{ left: widthPerPage, width: view.width, height: view.height,
        transform: `scale(${widthPerPage / view.width}, ${box.height / view.height})` }}>
      <TranslatedCanvas view={view} entries={entries} />
    </div>}
    {error ? <div className={view ? "reader-render-error" : "reader-message"} role="alert">
      <FileWarning size={18} /><strong>第 {page} 页渲染失败</strong>{!view && <p>{error}</p>}
      <button className="secondary" type="button" onClick={() => setAttempt(old => old + 1)}>重试</button>
    </div> : !view && <div className="reader-message" role="status"><span className="spinner small" aria-hidden="true" />正在渲染第 {page} 页…</div>}
  </article>;
}
