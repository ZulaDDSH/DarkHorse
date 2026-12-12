import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { ArrowDown, ArrowUp } from "lucide-react";

interface VirtualMessageListProps<T> {
  items: readonly T[];
  getKey: (item: T) => string;
  estimateHeight: (item: T) => number;
  renderItem: (item: T, index: number) => ReactNode;
  virtualizeThreshold?: number;
  showJumpPills?: boolean;
  isStreaming?: boolean;
  threadKey: string;
}

const GAP_PX = 14;
const OVERSCAN_COUNT = 6;
const TOP_PILL_SCROLL_PX = 600;
const BOTTOM_STICKY_THRESHOLD_PX = 80;

export function VirtualMessageList<T>({
  items,
  getKey,
  estimateHeight,
  renderItem,
  virtualizeThreshold = 40,
  showJumpPills = true,
  isStreaming = false,
  threadKey,
}: VirtualMessageListProps<T>) {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const heightsRef = useRef<Map<string, number>>(new Map());
  const isAtBottomRef = useRef(true);

  const [measureVersion, setMeasureVersion] = useState(0);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportHeight, setViewportHeight] = useState(600);
  const [distanceFromBottom, setDistanceFromBottom] = useState(0);

  const shouldVirtualize = items.length >= virtualizeThreshold;

  // Reset scroll state when switching threads
  useEffect(() => {
    heightsRef.current.clear();
    isAtBottomRef.current = true;
    const el = scrollRef.current;
    if (el) {
      el.scrollTop = el.scrollHeight;
      setScrollTop(el.scrollTop);
      setDistanceFromBottom(0);
    }
  }, [threadKey]);

  // Observe viewport resize
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    setViewportHeight(el.clientHeight || 600);
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver((entries) => {
      for (const entry of entries) {
        setViewportHeight(entry.contentRect.height || 600);
      }
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const layout = useMemo(() => {
    const offsets: number[] = new Array(items.length);
    const heights: number[] = new Array(items.length);
    let y = 0;
    for (let i = 0; i < items.length; i++) {
      const item = items[i];
      const key = getKey(item);
      const h = heightsRef.current.get(key) ?? estimateHeight(item);
      offsets[i] = y;
      heights[i] = h;
      y += h + GAP_PX;
    }
    const totalHeight = items.length > 0 ? Math.max(0, y - GAP_PX) : 0;
    return { offsets, heights, totalHeight };
    // measureVersion forces recomputation when measured heights update
  }, [items, getKey, estimateHeight, measureVersion]);

  const handleScroll = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    const top = el.scrollTop;
    const dist = Math.max(0, el.scrollHeight - el.clientHeight - top);
    setScrollTop(top);
    setDistanceFromBottom(dist);
    isAtBottomRef.current = dist <= BOTTOM_STICKY_THRESHOLD_PX;
  }, []);

  // Only auto-scroll on new items / streaming deltas if user is already at the bottom.
  // Never fight manual user scrolling!
  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (!el || !isAtBottomRef.current) return;
    el.scrollTop = el.scrollHeight;
    setScrollTop(el.scrollTop);
    setDistanceFromBottom(0);
  }, [items.length, layout.totalHeight, isStreaming]);

  const measureRow = useCallback((key: string, node: HTMLDivElement | null) => {
    if (!node) return;
    const measured = Math.ceil(node.getBoundingClientRect().height);
    if (measured > 0 && heightsRef.current.get(key) !== measured) {
      heightsRef.current.set(key, measured);
      setMeasureVersion((v) => v + 1);
    }
  }, []);

  // Binary search visible window when virtualized
  const { startIndex, endIndex } = useMemo(() => {
    if (!shouldVirtualize || items.length === 0) {
      return { startIndex: 0, endIndex: Math.max(0, items.length - 1) };
    }
    let lo = 0;
    let hi = items.length - 1;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (layout.offsets[mid] + layout.heights[mid] < scrollTop) {
        lo = mid + 1;
      } else {
        hi = mid;
      }
    }
    const start = Math.max(0, lo - OVERSCAN_COUNT);
    const maxBottom = scrollTop + viewportHeight;
    let end = lo;
    while (end < items.length - 1 && layout.offsets[end] < maxBottom) {
      end++;
    }
    end = Math.min(items.length - 1, end + OVERSCAN_COUNT);
    return { startIndex: start, endIndex: end };
  }, [shouldVirtualize, items.length, layout, scrollTop, viewportHeight]);

  const scrollToTop = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    isAtBottomRef.current = false;
    el.scrollTo({ top: 0, behavior: "smooth" });
  }, []);

  const scrollToLatest = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    isAtBottomRef.current = true;
    el.scrollTo({ top: el.scrollHeight, behavior: "smooth" });
  }, []);

  const showTopPill = showJumpPills && scrollTop > TOP_PILL_SCROLL_PX;
  const showLatestPill =
    showJumpPills && distanceFromBottom > BOTTOM_STICKY_THRESHOLD_PX;

  return (
    <div className="relative min-h-0 w-full flex-1 overflow-hidden">
      <div
        ref={scrollRef}
        onScroll={handleScroll}
        className="h-full w-full overflow-y-auto px-6 py-5"
      >
        {shouldVirtualize ? (
          <div
            className="relative w-full"
            style={{ height: `${layout.totalHeight}px` }}
          >
            {items.slice(startIndex, endIndex + 1).map((item, offset) => {
              const index = startIndex + offset;
              const key = getKey(item);
              const top = layout.offsets[index] ?? 0;
              return (
                <div
                  key={key}
                  ref={(node) => measureRow(key, node)}
                  style={{
                    position: "absolute",
                    top: `${top}px`,
                    left: 0,
                    right: 0,
                  }}
                >
                  {renderItem(item, index)}
                </div>
              );
            })}
          </div>
        ) : (
          <div className="w-full space-y-3.5">
            {items.map((item, index) => (
              <div key={getKey(item)}>{renderItem(item, index)}</div>
            ))}
          </div>
        )}
      </div>

      {(showTopPill || showLatestPill) && (
        <div
          aria-label="Transcript scroll controls"
          className="absolute right-6 bottom-4 z-20 flex items-center overflow-hidden rounded-full border border-white/[0.12] bg-[#141720]/95 text-xs font-medium text-slate-200 shadow-xl backdrop-blur-md"
        >
          {showTopPill && (
            <button
              type="button"
              onClick={scrollToTop}
              className="inline-flex items-center gap-1 px-3 py-1.5 transition hover:bg-[#22252d] hover:text-white"
            >
              <ArrowUp className="h-3.5 w-3.5 text-indigo-300" />
              <span>Top</span>
            </button>
          )}
          {showTopPill && showLatestPill && (
            <span className="h-4 w-px bg-white/[0.1]" aria-hidden="true" />
          )}
          {showLatestPill && (
            <button
              type="button"
              onClick={scrollToLatest}
              className="inline-flex items-center gap-1 px-3 py-1.5 transition hover:bg-[#22252d] hover:text-white"
            >
              <ArrowDown className="h-3.5 w-3.5 text-emerald-300" />
              <span>Latest</span>
            </button>
          )}
        </div>
      )}
    </div>
  );
}
