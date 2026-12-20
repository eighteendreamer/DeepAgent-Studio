import { memo, useCallback, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { flushSync } from "react-dom";
import { virtualListOffsets, virtualListRange } from "./virtualListLayout";

export interface VirtualListPosition {
  filter: string;
  top: number;
  width: number;
  heights: Map<string, number>;
}

interface Props<T> {
  items: readonly T[];
  itemKey: (item: T) => string;
  renderItem: (item: T) => ReactNode;
  estimatedHeight: number;
  /** Fixed rows skip DOM measurement and per-row resize observers. */
  itemHeight?: number;
  position: VirtualListPosition;
  label: string;
  className?: string;
  empty: ReactNode;
  /** External scroll owner for grouped sidebar lists, avoiding nested scrolling. */
  scrollContainer?: HTMLElement | null;
}

/** Variable-height windowing, following ChatTimeline's measured rows and rAF scroll updates.
 * The owner retains geometry only; item data continues to come from its existing store.
 */
function VirtualListInner<T>({ items, itemKey, renderItem, estimatedHeight, itemHeight, position, label, className, empty, scrollContainer }: Props<T>) {
  const containerRef = useRef<HTMLDivElement>(null);
  const [viewport, setViewport] = useState({ position, top: position.top, height: 0 });
  const [measurement, setMeasurement] = useState(0);
  const [focusedKey, setFocusedKey] = useState<string | null>(null);
  const keys = useMemo(() => items.map(itemKey), [items, itemKey]);
  const offsets = useMemo(() => {
    void measurement;
    if (itemHeight !== undefined) return Array.from({ length: keys.length + 1 }, (_, index) => index * itemHeight);
    return virtualListOffsets(keys, position.heights, estimatedHeight);
  }, [keys, position, estimatedHeight, itemHeight, measurement]);
  // A filter/provider change has a new saved position. Do not let the old
  // viewport's clamp effect overwrite its reset before the scroll read commits.
  const viewportTop = viewport.position === position ? viewport.top : position.top;
  const externalScroll = scrollContainer !== undefined;
  const overscan = externalScroll ? Math.max(estimatedHeight * 3, viewport.height / 2) : estimatedHeight * 3;
  const range = virtualListRange(offsets, viewportTop, viewport.height, overscan);
  const outsideViewport = externalScroll && (viewportTop + viewport.height < -overscan || viewportTop > offsets[keys.length] + overscan);

  useLayoutEffect(() => {
    const live = new Set(keys);
    for (const key of position.heights.keys()) if (!live.has(key)) position.heights.delete(key);
  }, [keys, position]);

  useLayoutEffect(() => {
    const root = containerRef.current;
    const container = externalScroll ? scrollContainer : root;
    if (!container || !root) return;
    let frame = 0;
    const read = () => {
      frame = 0;
      const top = externalScroll ? container.getBoundingClientRect().top - root.getBoundingClientRect().top : container.scrollTop;
      position.top = top;
      setViewport(previous => previous.position === position && previous.top === top && previous.height === container.clientHeight ? previous : { position, top, height: container.clientHeight });
    };
    const schedule = () => { if (!frame) frame = requestAnimationFrame(read); };
    // A scrollbar jump can skip the entire mounted window. Commit the new
    // sidebar rows before paint, keeping small scrolls batched as usual.
    const scroll = () => {
      if (externalScroll && Math.abs(container.getBoundingClientRect().top - root.getBoundingClientRect().top - position.top) >= container.clientHeight / 2) {
        if (frame) cancelAnimationFrame(frame);
        flushSync(read);
      } else {
        schedule();
      }
    };
    const resize = () => {
      if (position.width !== container.clientWidth) {
        position.width = container.clientWidth;
        if (itemHeight === undefined) {
          position.heights.clear();
          setMeasurement(value => value + 1);
        }
      }
      schedule();
    };
    if (!externalScroll) container.scrollTop = position.top;
    read();
    resize();
    container.addEventListener("scroll", scroll, { passive: true });
    const observer = new ResizeObserver(resize);
    observer.observe(container);
    if (externalScroll) observer.observe(root);
    return () => {
      if (!externalScroll) position.top = container.scrollTop;
      container.removeEventListener("scroll", scroll);
      observer.disconnect();
      if (frame) cancelAnimationFrame(frame);
    };
  }, [position, itemHeight, externalScroll, scrollContainer]);

  // A preceding group can expand without resizing this group or its owner.
  useLayoutEffect(() => {
    const root = containerRef.current;
    if (!externalScroll || !scrollContainer || !root) return;
    const top = scrollContainer.getBoundingClientRect().top - root.getBoundingClientRect().top;
    setViewport(previous => previous.position === position && previous.top === top && previous.height === scrollContainer.clientHeight ? previous : { position, top, height: scrollContainer.clientHeight });
  });

  // Clamp after filtering/deletion or viewport resize rather than showing a blank window.
  useLayoutEffect(() => {
    const container = containerRef.current;
    if (!externalScroll && container && container.scrollTop !== range.scrollTop) {
      container.scrollTop = range.scrollTop;
      position.top = range.scrollTop;
      setViewport(value => ({ ...value, position, top: range.scrollTop }));
    }
  }, [range.scrollTop, position, externalScroll]);

  const measure = useCallback((key: string, height: number) => {
    const next = Math.ceil(height);
    if (next > 0 && position.heights.get(key) !== next) {
      position.heights.set(key, next);
      setMeasurement(value => value + 1);
    }
  }, [position]);

  const indexes = outsideViewport ? [] : Array.from({ length: range.end - range.start }, (_, index) => range.start + index);
  // Keep a focused control mounted when the user scrolls with the mouse.
  const focusedIndex = focusedKey ? keys.indexOf(focusedKey) : -1;
  if (focusedIndex >= 0 && (outsideViewport || focusedIndex < range.start || focusedIndex >= range.end)) {
    indexes.push(focusedIndex);
    indexes.sort((left, right) => left - right);
  }

  return (
    <div ref={containerRef} role="list" aria-label={label} className={className}
      style={{ overflowAnchor: "none", scrollbarGutter: "stable" }}>
      {items.length === 0 ? empty : (
        <div className="relative" style={{ height: offsets[keys.length] }}>
          {indexes.map(index => (
            <MeasuredRow key={keys[index]} itemKey={keys[index]} index={index} count={items.length}
              top={offsets[index]} itemHeight={itemHeight} onMeasure={measure}
              onFocus={setFocusedKey}>
              {renderItem(items[index])}
            </MeasuredRow>
          ))}
        </div>
      )}
    </div>
  );
}

const MeasuredRow = memo(function MeasuredRow({ itemKey, index, count, top, itemHeight, onMeasure, onFocus, children }: {
  itemKey: string; index: number; count: number; top: number; itemHeight?: number;
  onMeasure: (key: string, height: number) => void;
  onFocus: (key: string | null) => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (itemHeight !== undefined) return;
    const element = ref.current;
    if (!element) return;
    const measure = () => onMeasure(itemKey, element.getBoundingClientRect().height);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [itemKey, itemHeight, onMeasure]);
  return (
    <div ref={ref} role="listitem" aria-posinset={index + 1} aria-setsize={count}
      className="absolute left-0 right-0" style={{ top, height: itemHeight }}
      onFocusCapture={() => onFocus(itemKey)}
      onBlurCapture={event => { if (!event.currentTarget.contains(event.relatedTarget)) onFocus(null); }}>
      {children}
    </div>
  );
});

export const VirtualList = memo(VirtualListInner) as typeof VirtualListInner;
