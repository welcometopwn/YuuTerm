import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type Dispatch,
  type MouseEvent,
  type SetStateAction,
} from "react";
import { Bot, Pin, X } from "lucide-react";
import { SessionIcon } from "./SessionIcon";
import { attentionLabel, type Attention } from "./command-watch";
import { moveTab, pinnedFirst, tabDropSlot } from "./tab-order";
import { tabColors, type Behavior, type Profile } from "./types";
import "./tabs.css";

type Props = {
  flash: Behavior["tab_flash"];
  open: number[];
  pinned: ReadonlySet<number>;
  shared: ReadonlySet<number>;
  profiles: ReadonlyMap<number, Profile>;
  activeId: number | null;
  attention: Record<number, { kind: Attention; pulse: number }>;
  setOpen: Dispatch<SetStateAction<number[]>>;
  sessionMenu: (event: MouseEvent, profile: Profile) => void;
  select: (id: number) => void;
  requestClose: (id: number) => void;
};

export function TabStrip({
  flash,
  open,
  pinned,
  shared,
  profiles,
  activeId,
  attention,
  setOpen,
  sessionMenu,
  select,
  requestClose,
}: Props) {
  const tabStrip = useRef<HTMLElement>(null);
  const tabDrag = useRef<{
    id: number;
    pointer: number;
    x: number;
    active: boolean;
    slot: number | null;
  } | null>(null);
  const suppressTabClick = useRef(false);
  const [tabDrop, setTabDrop] = useState<{ id: number; slot: number } | null>(
    null,
  );
  useEffect(() => {
    if (!tabDrop) return;
    const cancel = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      tabDrag.current = null;
      setTabDrop(null);
    };
    window.addEventListener("keydown", cancel, true);
    return () => window.removeEventListener("keydown", cancel, true);
  }, [tabDrop !== null]);
  const tabSlotAt = (x: number) => {
    const strip = tabStrip.current;
    if (!strip) return null;
    const bounds = strip.getBoundingClientRect();
    if (x < bounds.left + 24) strip.scrollLeft -= 16;
    else if (x > bounds.right - 24) strip.scrollLeft += 16;
    const centers = [
      ...strip.querySelectorAll<HTMLElement>(".tab[data-tab-id]"),
    ].map((tab) => {
      const rect = tab.getBoundingClientRect();
      return rect.left + rect.width / 2;
    });
    const slot = tabDropSlot(centers, x);
    const boundary = open.filter((id) => pinned.has(id)).length;
    return pinned.has(tabDrag.current?.id ?? -1)
      ? Math.min(slot, boundary)
      : Math.max(slot, boundary);
  };
  const finishTabDrag = (event: React.PointerEvent, cancel = false) => {
    const drag = tabDrag.current;
    if (!drag || drag.pointer !== event.pointerId) return;
    tabDrag.current = null;
    setTabDrop(null);
    if (!drag.active) return;
    suppressTabClick.current = true;
    setTimeout(() => (suppressTabClick.current = false));
    if (!cancel && drag.slot !== null) {
      const slot = drag.slot;
      setOpen((order) => moveTab(pinnedFirst(order, pinned), drag.id, slot));
    }
  };

  useLayoutEffect(() => {
    const strip = tabStrip.current;
    if (!strip || activeId === null) return;
    const reveal = () => {
      if (tabDrag.current?.active) return;
      const tab = strip.querySelector<HTMLElement>(".tab.active");
      if (!tab) return;
      const bounds = strip.getBoundingClientRect();
      const { left, right } = tab.getBoundingClientRect();
      if (left < bounds.left || right - left > bounds.width)
        strip.scrollLeft += left - bounds.left;
      else if (right > bounds.right) strip.scrollLeft += right - bounds.right;
    };
    reveal();
    const observer = new ResizeObserver(reveal);
    observer.observe(strip);
    return () => observer.disconnect();
  }, [activeId, open]);

  useEffect(() => {
    const strip = tabStrip.current!;
    const wheel = (event: WheelEvent) => {
      if (
        event.ctrlKey ||
        event.shiftKey ||
        event.metaKey ||
        event.altKey ||
        event.deltaX ||
        !event.deltaY ||
        strip.scrollWidth <= strip.clientWidth
      )
        return;
      const unit =
        event.deltaMode === WheelEvent.DOM_DELTA_LINE
          ? 16
          : event.deltaMode === WheelEvent.DOM_DELTA_PAGE
            ? strip.clientWidth
            : 1;
      strip.scrollLeft += event.deltaY * unit;
      event.preventDefault();
    };
    strip.addEventListener("wheel", wheel, { passive: false });
    return () => strip.removeEventListener("wheel", wheel);
  }, []);

  return (
    <nav className="tabs" data-flash={flash} ref={tabStrip}>
      {open.map((id, index) => {
        const p = profiles.get(id);
        return (
          p && (
            <div
              className={`tab ${activeId === id ? "active" : ""} ${tabDrop?.id === id ? "dragging" : ""} ${tabDrop?.slot === index ? "drop-before" : ""} ${tabDrop?.slot === open.length && index === open.length - 1 ? "drop-after" : ""}`}
              key={id}
              data-tab-id={id}
              data-pinned={p.tab?.pinned || undefined}
              data-attention={attention[id]?.kind}
              style={
                p.tab?.color
                  ? ({
                      "--tab-color": tabColors[p.tab.color],
                    } as CSSProperties)
                  : undefined
              }
              onContextMenu={(event) => sessionMenu(event, p)}
              onMouseDown={(event) => {
                if (event.button === 1) event.preventDefault();
              }}
              onPointerDown={(event) => {
                if (
                  event.button !== 0 ||
                  (event.target as HTMLElement).closest(".tab-close")
                )
                  return;
                tabDrag.current = {
                  id,
                  pointer: event.pointerId,
                  x: event.clientX,
                  active: false,
                  slot: null,
                };
              }}
              onPointerMove={(event) => {
                const drag = tabDrag.current;
                if (!drag || drag.pointer !== event.pointerId) return;
                if (!drag.active) {
                  if (Math.abs(event.clientX - drag.x) < 6) return;
                  drag.active = true;
                  if (event.isTrusted)
                    event.currentTarget.setPointerCapture(event.pointerId);
                }
                event.preventDefault();
                drag.slot = tabSlotAt(event.clientX);
                if (drag.slot !== null)
                  setTabDrop({ id: drag.id, slot: drag.slot });
              }}
              onPointerUp={(event) => finishTabDrag(event)}
              onPointerCancel={(event) => finishTabDrag(event, true)}
              onLostPointerCapture={(event) => finishTabDrag(event, true)}
              onAuxClick={(event) => {
                if (event.button !== 1) return;
                event.preventDefault();
                if (!p.tab?.pinned) requestClose(id);
              }}
            >
              <button
                title={`${p.name}. Drag to reorder.`}
                onClick={() => {
                  if (!suppressTabClick.current) select(id);
                }}
              >
                {p.tab?.pinned && <Pin size={12} aria-label="Pinned" />}
                <SessionIcon icon={p.icon} size={13} />
                {p.name}
                {shared.has(id) && (
                  <Bot
                    className="tab-ai"
                    size={13}
                    role="img"
                    aria-label="Shared with AI tools"
                  />
                )}
                {attention[id] && (
                  <span
                    key={attention[id].pulse}
                    className="tab-attention"
                    role="img"
                    aria-label={attentionLabel[attention[id].kind]}
                    title={attentionLabel[attention[id].kind]}
                  />
                )}
              </button>
              {!p.tab?.pinned && (
                <button
                  className="tab-close"
                  title={`Close ${p.name}`}
                  aria-label={`Close ${p.name}`}
                  onClick={() => requestClose(id)}
                >
                  <X size={12} />
                </button>
              )}
            </div>
          )
        );
      })}
    </nav>
  );
}
