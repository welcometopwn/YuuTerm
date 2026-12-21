import { useCallback, useEffect, useRef, useState } from "react";
import { attentionRank, type Attention } from "./command-watch";
import type { Behavior } from "./types";

export function useTabAttention(
  activeId: number | null,
  open: number[],
  behavior: Behavior,
) {
  const activeRef = useRef(activeId);
  activeRef.current = activeId;
  const { notify_bell, notify_input, notify_done, command_notice_secs } =
    behavior;
  const enabled = useCallback(
    (kind: Attention) =>
      kind === "input"
        ? notify_input
        : kind === "bell"
          ? notify_bell
          : notify_done && command_notice_secs > 0,
    [notify_bell, notify_input, notify_done, command_notice_secs],
  );
  const [attention, setAttention] = useState<
    Record<number, { kind: Attention; pulse: number }>
  >({});
  const attend = (profileId: number, kind: Attention) => {
    if (profileId === activeRef.current || !enabled(kind)) return;
    setAttention((a) => {
      const previous = a[profileId];
      const next =
        previous && attentionRank[previous.kind] > attentionRank[kind]
          ? previous.kind
          : kind;
      if (previous?.kind === "input") return a;
      return {
        ...a,
        [profileId]: { kind: next, pulse: (previous?.pulse ?? 0) + 1 },
      };
    });
  };
  useEffect(() => {
    setAttention((a) => {
      const keep = Object.entries(a).filter(
        ([id, item]) =>
          enabled(item.kind) &&
          Number(id) !== activeId &&
          open.includes(Number(id)),
      );
      return keep.length === Object.keys(a).length
        ? a
        : Object.fromEntries(keep);
    });
  }, [activeId, open, enabled]);
  const clearAttention = (profileId: number) =>
    setAttention((current) => {
      if (!(profileId in current)) return current;
      const next = { ...current };
      delete next[profileId];
      return next;
    });
  return { attention, attend, clearAttention };
}
