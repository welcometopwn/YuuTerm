import {
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent,
  type ReactNode,
} from "react";
import { clampSplit, splitBounds, type SplitRatios } from "./workspace-layout";
import { updateSplit } from "./use-workspace-layout";

type Divider = keyof SplitRatios;
const labels = {
  two: "Resize columns",
  four: "Resize columns",
  left: "Resize left panes",
  right: "Resize right panes",
};
const gap = 7;
const axis = (key: Divider) => (key === "two" || key === "four" ? "x" : "y");
type Drag = {
  handle: HTMLElement;
  pointer: number;
  x: number;
  y: number;
} & (
  | { kind: "resize"; key: Divider; start: number }
  | { kind: "move"; source: number; moved: boolean }
);

export function SplitWorkspace({
  layout,
  panes,
  splits,
  onMove,
  onError,
  children,
}: {
  layout: number;
  panes: (number | null)[];
  splits: SplitRatios;
  onMove: (source: number, destination: number) => void;
  onError: (message: string) => void;
  children: ReactNode;
}) {
  const root = useRef<HTMLDivElement>(null);
  const drag = useRef<Drag | null>(null);
  const frame = useRef(0);
  const suppressClick = useRef(false);
  const [size, setSize] = useState({ x: 0, y: 0 });
  const [preview, setPreview] = useState<{
    key: Divider;
    value: number;
  } | null>(null);
  const [target, setTarget] = useState<number | null>(null);
  const columns = layout === 4 ? "four" : "two";
  const positions = panes.join(",");
  const ratio = (key: Divider) =>
    clampSplit(
      preview?.key === key ? preview.value : splits[key],
      size[axis(key)],
      axis(key),
    );
  const save = (
    key: Divider,
    value: number | ((previous: number) => number),
  ) => {
    try {
      updateSplit(key, value);
    } catch (error) {
      onError(`Could not save pane sizes: ${error}`);
    }
  };
  const cancel = () => {
    const active = drag.current;
    if (!active) return;
    drag.current = null;
    cancelAnimationFrame(frame.current);
    if (active.handle.hasPointerCapture(active.pointer))
      active.handle.releasePointerCapture(active.pointer);
    setPreview(null);
    setTarget(null);
  };
  useLayoutEffect(() => {
    const el = root.current!;
    const measure = () =>
      setSize({
        x: Math.max(0, el.clientWidth - gap),
        y: Math.max(0, el.clientHeight - gap),
      });
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    const escape = (event: KeyboardEvent) => {
      if (drag.current && event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        cancel();
      }
    };
    window.addEventListener("keydown", escape, true);
    window.addEventListener("blur", cancel);
    return () => {
      observer.disconnect();
      window.removeEventListener("keydown", escape, true);
      window.removeEventListener("blur", cancel);
      cancel();
    };
  }, []);
  useLayoutEffect(() => {
    cancel();
  }, [layout, positions]);

  const begin = (e: PointerEvent<HTMLDivElement>) => {
    suppressClick.current = false;
    if (layout === 1 || drag.current || e.button !== 0 || !e.isPrimary) return;
    const handle = (e.target as Element).closest<HTMLElement>(
      "[data-split], .pane-bar .pane-title, .pane-bar .endpoint",
    );
    if (!handle) return;
    const key = handle.dataset.split as Divider | undefined;
    const base = { handle, pointer: e.pointerId, x: e.clientX, y: e.clientY };
    e.preventDefault();
    if (e.isTrusted) handle.setPointerCapture(e.pointerId);
    drag.current = key
      ? { ...base, kind: "resize", key, start: ratio(key) }
      : {
          ...base,
          kind: "move",
          source: Number(
            handle.closest<HTMLElement>(".pane")!.dataset.paneIndex,
          ),
          moved: false,
        };
  };
  const track = (e: PointerEvent<HTMLDivElement>, finish: boolean) => {
    const active = drag.current;
    if (!active || active.pointer !== e.pointerId) return;
    const dx = e.clientX - active.x,
      dy = e.clientY - active.y;
    if (active.kind === "resize") {
      const { key, start } = active;
      const direction = axis(key),
        length = size[direction];
      const delta = direction === "x" ? dx : dy;
      const value = clampSplit(start + delta / length, length, direction);
      cancelAnimationFrame(frame.current);
      if (finish) {
        cancel();
        if (value !== start) save(key, value);
      } else {
        frame.current = requestAnimationFrame(() => setPreview({ key, value }));
      }
      return;
    }
    if (!active.moved && Math.hypot(dx, dy) < 5) {
      if (finish) cancel();
      return;
    }
    active.moved = true;
    suppressClick.current = true;
    const pane = document
      .elementFromPoint(e.clientX, e.clientY)
      ?.closest<HTMLElement>("[data-pane-index]");
    const index =
      pane && root.current?.contains(pane)
        ? Number(pane.dataset.paneIndex)
        : null;
    const destination = index === active.source ? null : index;
    if (finish) {
      cancel();
      if (destination !== null) onMove(active.source, destination);
    } else setTarget(destination);
  };

  const divider = (key: Divider) => {
    const direction = axis(key),
      vertical = direction === "x";
    const length = size[direction],
      [min, max] = splitBounds(length, direction);
    const value = ratio(key);
    return (
      <div
        key={key}
        className="split-divider"
        data-split={key}
        role="separator"
        tabIndex={0}
        aria-label={labels[key]}
        aria-orientation={vertical ? "vertical" : "horizontal"}
        aria-valuemin={Math.round(100 * min)}
        aria-valuemax={Math.round(100 * max)}
        aria-valuenow={Math.round(100 * value)}
        title={`${labels[key]} · Drag or use arrow keys · Double-click to reset`}
        onDoubleClick={() => save(key, 0.5)}
        onKeyDown={(e) => {
          const step = e.shiftKey ? 0.1 : 0.02;
          if (drag.current) return;
          const smaller = vertical ? "ArrowLeft" : "ArrowUp";
          const larger = vertical ? "ArrowRight" : "ArrowDown";
          if (!["Home", "End", smaller, larger].includes(e.key)) return;
          e.preventDefault();
          e.stopPropagation();
          save(key, (previous) => {
            if (e.key === "Home") return min;
            if (e.key === "End") return max;
            const current = clampSplit(previous, length, direction);
            return clampSplit(
              current + (e.key === larger ? step : -step),
              length,
              direction,
            );
          });
        }}
      />
    );
  };
  return (
    <div
      ref={root}
      className={`workspace layout-${layout}`}
      data-panes={positions}
      data-drop-pane={target ?? undefined}
      data-resizing={preview?.key}
      style={
        {
          "--split-gap": `${gap}px`,
          "--split-x": `${size.x * ratio(columns)}px`,
          "--split-left": `${size.y * ratio("left")}px`,
          "--split-right": `${size.y * ratio("right")}px`,
        } as CSSProperties
      }
      onPointerDown={begin}
      onPointerMove={(e) => track(e, false)}
      onPointerUp={(e) => track(e, true)}
      onPointerCancel={(e) => {
        if (drag.current?.pointer === e.pointerId) cancel();
      }}
      onLostPointerCapture={(e) => {
        if (drag.current?.handle === e.target) cancel();
      }}
      onClickCapture={(e) => {
        if (suppressClick.current && e.detail) {
          suppressClick.current = false;
          e.stopPropagation();
          e.preventDefault();
        }
      }}
    >
      {children}
      {layout > 1 && divider(columns)}
      {layout === 4 && divider("left")}
      {layout === 4 && divider("right")}
    </div>
  );
}
