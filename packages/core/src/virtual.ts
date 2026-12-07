import * as React from "react";
import type { CSSProperties, KeyboardEvent, ReactNode } from "react";

export interface VirtualListProps<T> {
  data: readonly T[];
  renderItem: (item: T, index: number) => ReactNode;
  keyExtractor?: (item: T, index: number) => string;
  estimatedItemHeight?: number;
  estimatedItemSize?: number;
  overscan?: number;
  horizontal?: boolean;
  gap?: number;
  height?: number | string;
  width?: number | string;
  className?: string;
  style?: CSSProperties;
  onEndReached?: () => void;
  onEndReachedThreshold?: number;
  "aria-label"?: string;
}

export interface VirtualGridProps<T> {
  data: readonly T[];
  renderItem: (item: T, index: number) => ReactNode;
  keyExtractor?: (item: T, index: number) => string;
  columns?: number;
  numColumns?: number;
  estimatedItemHeight?: number;
  overscan?: number;
  gap?: number;
  height?: number | string;
  width?: number | string;
  className?: string;
  style?: CSSProperties;
  onEndReached?: () => void;
  onEndReachedThreshold?: number;
  "aria-label"?: string;
}

export interface VirtualSection<T> {
  title: string;
  key?: string;
  data: readonly T[];
}

export interface SectionListProps<T> {
  sections: readonly VirtualSection<T>[];
  renderItem: (item: T, index: number, section: VirtualSection<T>) => ReactNode;
  renderSectionHeader?: (section: VirtualSection<T>, sectionIndex: number) => ReactNode;
  keyExtractor?: (item: T, index: number) => string;
  estimatedItemHeight?: number;
  sectionHeaderHeight?: number;
  overscan?: number;
  gap?: number;
  height?: number | string;
  width?: number | string;
  className?: string;
  style?: CSSProperties;
  onEndReached?: () => void;
  onEndReachedThreshold?: number;
  "aria-label"?: string;
}

export interface VirtualWindowSlice {
  startRow: number;
  endRow: number;
  totalRows: number;
  startOffset: number;
  totalExtent: number;
}

/**
 * Pure O(#measuredDeltas) visible viewport window computation shared with Web VirtualList/Grid.
 * Handles fixed or variable measured sizes keyed cleanly by row index without scanning 100k items.
 */
export function computeVirtualWindow(opts: {
  totalItems: number;
  columns?: number;
  estimatedItemSize?: number;
  gap?: number;
  overscan?: number;
  scrollOffset: number;
  viewportExtent: number;
  measuredDeltaByRow?: ReadonlyMap<number, number>;
}): VirtualWindowSlice {
  const cols = Math.max(1, Math.floor(opts.columns ?? 1));
  const totalRows = opts.totalItems <= 0 ? 0 : Math.ceil(opts.totalItems / cols);
  const est = Math.max(8, opts.estimatedItemSize ?? 64);
  const gap = Math.max(0, opts.gap ?? 0);
  const overscan = Math.max(0, Math.floor(opts.overscan ?? 5));
  if (totalRows === 0) {
    return { startRow: 0, endRow: 0, totalRows: 0, startOffset: 0, totalExtent: 0 };
  }

  const deltas = opts.measuredDeltaByRow;
  const stride = Math.max(8, est + gap);
  const vp = Math.max(est, opts.viewportExtent);
  const scroll = Math.max(0, opts.scrollOffset);

  const rowOffset = (r: number): number => {
    if (r <= 0) return 0;
    let sum = r * stride;
    if (deltas && deltas.size > 0) {
      for (const [k, d] of deltas) {
        if (k < r) sum += d;
      }
    }
    return Math.max(0, sum);
  };

  let totalDelta = 0;
  if (deltas && deltas.size > 0) {
    for (const d of deltas.values()) totalDelta += d;
  }
  const totalExtent = Math.max(0, totalRows * est + (totalRows - 1) * gap + totalDelta);

  let rawStart = 0;
  if (!deltas || deltas.size === 0) {
    rawStart = Math.min(totalRows - 1, Math.floor(scroll / stride));
  } else {
    let lo = 0;
    let hi = totalRows - 1;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      const midSize = est + (deltas.get(mid) ?? 0);
      if (rowOffset(mid) + midSize <= scroll) {
        lo = mid + 1;
      } else {
        hi = mid;
      }
    }
    rawStart = lo;
  }

  let rawEnd = rawStart;
  if (!deltas || deltas.size === 0) {
    const visibleCount = Math.max(1, Math.ceil(vp / stride)) + 1;
    rawEnd = Math.min(totalRows, rawStart + visibleCount);
  } else {
    const limit = scroll + vp;
    while (rawEnd < totalRows && rowOffset(rawEnd) < limit) {
      rawEnd += 1;
    }
  }

  const startRow = Math.max(0, rawStart - overscan);
  const endRow = Math.min(totalRows, Math.max(startRow, rawEnd + overscan));
  return {
    startRow,
    endRow,
    totalRows,
    startOffset: rowOffset(startRow),
    totalExtent,
  };
}

function useVirtualContainerController(opts: {
  totalItems: number;
  columns: number;
  est: number;
  gap: number;
  overscan: number;
  horizontal: boolean;
  onEndReached?: () => void;
  onEndReachedThreshold?: number;
  getKey: (index: number) => string;
}) {
  const containerRef = React.useRef<HTMLDivElement | null>(null);
  const [scrollOffset, setScrollOffset] = React.useState(0);
  const [viewportExtent, setViewportExtent] = React.useState(opts.horizontal ? 640 : 480);
  const [focusedIndex, setFocusedIndex] = React.useState<number | null>(null);
  const keySizesRef = React.useRef<Map<string, number>>(new Map());
  const deltaByRowRef = React.useRef<Map<number, number>>(new Map());
  const [, setMeasureTick] = React.useState(0);
  const endTriggeredForCountRef = React.useRef<number | null>(null);

  React.useEffect(() => {
    const el = containerRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const updateSize = () => {
      const next = opts.horizontal ? el.clientWidth : el.clientHeight;
      if (next > 0) setViewportExtent(next);
    };
    updateSize();
    const ro = new ResizeObserver(updateSize);
    ro.observe(el);
    return () => ro.disconnect();
  }, [opts.horizontal]);

  // Keep key -> row deltas synchronized across dynamic insertions & removals
  const rowCount = opts.totalItems <= 0 ? 0 : Math.ceil(opts.totalItems / Math.max(1, opts.columns));
  const slice = computeVirtualWindow({
    totalItems: opts.totalItems,
    columns: opts.columns,
    estimatedItemSize: opts.est,
    gap: opts.gap,
    overscan: opts.overscan,
    scrollOffset,
    viewportExtent,
    measuredDeltaByRow: deltaByRowRef.current,
  });

  // Seed deltas for visible keys from persisted keySizes
  for (let r = slice.startRow; r < slice.endRow; r++) {
    const idx = r * opts.columns;
    if (idx < opts.totalItems) {
      const k = opts.getKey(idx);
      const measured = keySizesRef.current.get(k);
      if (measured !== undefined) {
        const delta = measured - opts.est;
        if (Math.abs(delta) > 0.5) deltaByRowRef.current.set(r, delta);
      }
    }
  }

  const measureItemRef = React.useCallback(
    (rowIdx: number, key: string) => (el: HTMLDivElement | null) => {
      if (!el) return;
      const measured = opts.horizontal ? el.offsetWidth : el.offsetHeight;
      if (measured > 1 && Math.abs(measured - (keySizesRef.current.get(key) ?? opts.est)) > 0.5) {
        if (keySizesRef.current.size >= 512) {
          const oldest = keySizesRef.current.keys().next().value;
          if (oldest !== undefined) keySizesRef.current.delete(oldest);
        }
        keySizesRef.current.set(key, measured);
        const delta = measured - opts.est;
        if (Math.abs(delta) > 0.5) {
          if (deltaByRowRef.current.size >= 256) {
            const first = deltaByRowRef.current.keys().next().value;
            if (first !== undefined) deltaByRowRef.current.delete(first);
          }
          deltaByRowRef.current.set(rowIdx, delta);
        } else {
          deltaByRowRef.current.delete(rowIdx);
        }
        setMeasureTick((t) => (t + 1) % 100000);
      }
    },
    [opts.est, opts.horizontal],
  );

  const onScroll = React.useCallback(
    (e: React.UIEvent<HTMLDivElement>) => {
      const target = e.currentTarget;
      const next = opts.horizontal ? target.scrollLeft : target.scrollTop;
      const vp = opts.horizontal ? target.clientWidth : target.clientHeight;
      if (vp > 0 && Math.abs(vp - viewportExtent) > 1) setViewportExtent(vp);
      setScrollOffset(next);
      if (opts.onEndReached && opts.totalItems > 0 && slice.totalExtent > vp) {
        const thresh = Math.max(0.05, Math.min(0.95, opts.onEndReachedThreshold ?? 0.2)) * vp;
        if (next + vp >= slice.totalExtent - thresh && endTriggeredForCountRef.current !== opts.totalItems) {
          endTriggeredForCountRef.current = opts.totalItems;
          opts.onEndReached();
        }
      }
    },
    [opts, slice.totalExtent, viewportExtent],
  );

  const onKeyDown = React.useCallback(
    (e: KeyboardEvent<HTMLDivElement>) => {
      if (opts.totalItems <= 0) return;
      const cur = focusedIndex ?? slice.startRow * opts.columns;
      const stride = opts.est + opts.gap;
      const pageStep = Math.max(1, Math.floor(viewportExtent / stride)) * opts.columns;
      let nextIdx: number | null = null;
      if (e.key === "ArrowDown" && !opts.horizontal) nextIdx = Math.min(opts.totalItems - 1, cur + opts.columns);
      else if (e.key === "ArrowUp" && !opts.horizontal) nextIdx = Math.max(0, cur - opts.columns);
      else if (e.key === "ArrowRight") nextIdx = Math.min(opts.totalItems - 1, cur + 1);
      else if (e.key === "ArrowLeft") nextIdx = Math.max(0, cur - 1);
      else if (e.key === "PageDown") nextIdx = Math.min(opts.totalItems - 1, cur + pageStep);
      else if (e.key === "PageUp") nextIdx = Math.max(0, cur - pageStep);
      else if (e.key === "Home") nextIdx = 0;
      else if (e.key === "End") nextIdx = opts.totalItems - 1;
      if (nextIdx !== null) {
        e.preventDefault();
        setFocusedIndex(nextIdx);
        const row = Math.floor(nextIdx / opts.columns);
        const top = row * stride;
        const bottom = top + opts.est;
        const el = containerRef.current;
        if (el) {
          if (top < scrollOffset) {
            if (opts.horizontal) el.scrollLeft = top;
            else el.scrollTop = top;
          } else if (bottom > scrollOffset + viewportExtent) {
            const targetPos = Math.max(0, bottom - viewportExtent);
            if (opts.horizontal) el.scrollLeft = targetPos;
            else el.scrollTop = targetPos;
          }
        }
      }
    },
    [focusedIndex, opts.columns, opts.est, opts.gap, opts.horizontal, opts.totalItems, scrollOffset, slice.startRow, viewportExtent],
  );

  return { containerRef, rowCount, slice, focusedIndex, setFocusedIndex, measureItemRef, onScroll, onKeyDown };
}

export function VirtualList<T>(props: VirtualListProps<T>): ReactNode {
  const est = Math.max(8, props.estimatedItemHeight ?? props.estimatedItemSize ?? 64);
  const gap = Math.max(0, props.gap ?? 0);
  const horizontal = Boolean(props.horizontal);
  const getKey = React.useCallback(
    (idx: number) => (props.keyExtractor ? props.keyExtractor(props.data[idx], idx) : String(idx)),
    [props],
  );

  const ctrl = useVirtualContainerController({
    totalItems: props.data.length,
    columns: 1,
    est,
    gap,
    overscan: props.overscan ?? 5,
    horizontal,
    onEndReached: props.onEndReached,
    onEndReachedThreshold: props.onEndReachedThreshold,
    getKey,
  });

  const children: ReactNode[] = [];
  for (let i = ctrl.slice.startRow; i < ctrl.slice.endRow; i++) {
    const key = getKey(i);
    const isFocused = ctrl.focusedIndex === i;
    children.push(
      React.createElement(
        "div",
        {
          key,
          role: "listitem",
          "aria-posinset": i + 1,
          "aria-setsize": props.data.length,
          ref: ctrl.measureItemRef(i, key),
          onClick: () => ctrl.setFocusedIndex(i),
          style: {
            outline: isFocused ? "2px solid #2563eb" : undefined,
            flexShrink: 0,
          },
        },
        props.renderItem(props.data[i], i),
      ),
    );
  }

  const innerStyle: CSSProperties = horizontal
    ? {
        position: "relative",
        width: ctrl.slice.totalExtent,
        height: "100%",
      }
    : {
        position: "relative",
        height: ctrl.slice.totalExtent,
        width: "100%",
      };

  const windowStyle: CSSProperties = horizontal
    ? {
        position: "absolute",
        top: 0,
        left: 0,
        height: "100%",
        display: "flex",
        flexDirection: "row",
        gap,
        transform: `translateX(${ctrl.slice.startOffset}px)`,
      }
    : {
        position: "absolute",
        top: 0,
        left: 0,
        right: 0,
        display: "flex",
        flexDirection: "column",
        gap,
        transform: `translateY(${ctrl.slice.startOffset}px)`,
      };

  return React.createElement(
    "div",
    {
      ref: ctrl.containerRef,
      role: "list",
      "aria-label": props["aria-label"],
      "aria-rowcount": props.data.length,
      tabIndex: 0,
      className: props.className,
      onScroll: ctrl.onScroll,
      onKeyDown: ctrl.onKeyDown,
      style: {
        overflowX: horizontal ? "auto" : "hidden",
        overflowY: horizontal ? "hidden" : "auto",
        position: "relative",
        height: props.height ?? (horizontal ? undefined : 480),
        width: props.width ?? "100%",
        ...props.style,
      },
    },
    React.createElement(
      "div",
      { style: innerStyle },
      React.createElement("div", { style: windowStyle }, ...children),
    ),
  );
}

export function VirtualGrid<T>(props: VirtualGridProps<T>): ReactNode {
  const columns = Math.max(1, Math.floor(props.columns ?? props.numColumns ?? 2));
  const est = Math.max(8, props.estimatedItemHeight ?? 100);
  const gap = Math.max(0, props.gap ?? 8);
  const getKey = React.useCallback(
    (idx: number) => (props.keyExtractor ? props.keyExtractor(props.data[idx], idx) : String(idx)),
    [props],
  );

  const ctrl = useVirtualContainerController({
    totalItems: props.data.length,
    columns,
    est,
    gap,
    overscan: props.overscan ?? 3,
    horizontal: false,
    onEndReached: props.onEndReached,
    onEndReachedThreshold: props.onEndReachedThreshold,
    getKey,
  });

  const rowNodes: ReactNode[] = [];
  for (let r = ctrl.slice.startRow; r < ctrl.slice.endRow; r++) {
    const cells: ReactNode[] = [];
    for (let c = 0; c < columns; c++) {
      const idx = r * columns + c;
      if (idx >= props.data.length) break;
      const key = getKey(idx);
      const isFocused = ctrl.focusedIndex === idx;
      cells.push(
        React.createElement(
          "div",
          {
            key,
            role: "gridcell",
            "aria-rowindex": r + 1,
            "aria-colindex": c + 1,
            onClick: () => ctrl.setFocusedIndex(idx),
            style: { outline: isFocused ? "2px solid #2563eb" : undefined },
          },
          props.renderItem(props.data[idx], idx),
        ),
      );
    }
    rowNodes.push(
      React.createElement(
        "div",
        {
          key: `vgrid-row-${r}`,
          role: "row",
          ref: ctrl.measureItemRef(r, `vgrid-row-${r}`),
          style: {
            display: "grid",
            gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`,
            gap,
          },
        },
        ...cells,
      ),
    );
  }

  return React.createElement(
    "div",
    {
      ref: ctrl.containerRef,
      role: "grid",
      "aria-label": props["aria-label"],
      "aria-rowcount": ctrl.rowCount,
      "aria-colcount": columns,
      tabIndex: 0,
      className: props.className,
      onScroll: ctrl.onScroll,
      onKeyDown: ctrl.onKeyDown,
      style: {
        overflowY: "auto",
        position: "relative",
        height: props.height ?? 480,
        width: props.width ?? "100%",
        ...props.style,
      },
    },
    React.createElement(
      "div",
      { style: { position: "relative", height: ctrl.slice.totalExtent, width: "100%" } },
      React.createElement(
        "div",
        {
          style: {
            position: "absolute",
            top: 0,
            left: 0,
            right: 0,
            display: "flex",
            flexDirection: "column",
            gap,
            transform: `translateY(${ctrl.slice.startOffset}px)`,
          },
        },
        ...rowNodes,
      ),
    ),
  );
}

export function SectionList<T>(props: SectionListProps<T>): ReactNode {
  type FlatRow =
    | { kind: "header"; section: VirtualSection<T>; sectionIndex: number; key: string }
    | { kind: "item"; item: T; itemIndex: number; section: VirtualSection<T>; key: string };

  const flat = React.useMemo<FlatRow[]>(() => {
    const out: FlatRow[] = [];
    let runningIdx = 0;
    for (let s = 0; s < props.sections.length; s++) {
      const sec = props.sections[s];
      out.push({
        kind: "header",
        section: sec,
        sectionIndex: s,
        key: sec.key ?? `sec-${s}-${sec.title}`,
      });
      for (let i = 0; i < sec.data.length; i++) {
        const it = sec.data[i];
        const key = props.keyExtractor ? props.keyExtractor(it, runningIdx) : `${s}-${i}`;
        out.push({ kind: "item", item: it, itemIndex: runningIdx, section: sec, key });
        runningIdx += 1;
      }
    }
    return out;
  }, [props.sections, props.keyExtractor]);

  const est = Math.max(8, props.estimatedItemHeight ?? 56);
  const gap = Math.max(0, props.gap ?? 0);
  const ctrl = useVirtualContainerController({
    totalItems: flat.length,
    columns: 1,
    est,
    gap,
    overscan: props.overscan ?? 5,
    horizontal: false,
    onEndReached: props.onEndReached,
    onEndReachedThreshold: props.onEndReachedThreshold,
    getKey: (idx) => flat[idx]?.key ?? String(idx),
  });

  const nodes: ReactNode[] = [];
  for (let i = ctrl.slice.startRow; i < ctrl.slice.endRow; i++) {
    const entry = flat[i];
    if (!entry) continue;
    if (entry.kind === "header") {
      nodes.push(
        React.createElement(
          "div",
          {
            key: entry.key,
            role: "heading",
            "aria-level": 3,
            ref: ctrl.measureItemRef(i, entry.key),
          },
          props.renderSectionHeader
            ? props.renderSectionHeader(entry.section, entry.sectionIndex)
            : React.createElement("div", { style: { fontWeight: 600, padding: "8px 12px" } }, entry.section.title),
        ),
      );
    } else {
      nodes.push(
        React.createElement(
          "div",
          {
            key: entry.key,
            role: "listitem",
            ref: ctrl.measureItemRef(i, entry.key),
          },
          props.renderItem(entry.item, entry.itemIndex, entry.section),
        ),
      );
    }
  }

  return React.createElement(
    "div",
    {
      ref: ctrl.containerRef,
      role: "list",
      "aria-label": props["aria-label"],
      "aria-rowcount": flat.length,
      tabIndex: 0,
      className: props.className,
      onScroll: ctrl.onScroll,
      onKeyDown: ctrl.onKeyDown,
      style: {
        overflowY: "auto",
        position: "relative",
        height: props.height ?? 480,
        width: props.width ?? "100%",
        ...props.style,
      },
    },
    React.createElement(
      "div",
      { style: { position: "relative", height: ctrl.slice.totalExtent, width: "100%" } },
      React.createElement(
        "div",
        {
          style: {
            position: "absolute",
            top: 0,
            left: 0,
            right: 0,
            display: "flex",
            flexDirection: "column",
            gap,
            transform: `translateY(${ctrl.slice.startOffset}px)`,
          },
        },
        ...nodes,
      ),
    ),
  );
}
