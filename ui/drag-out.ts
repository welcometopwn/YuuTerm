import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { changedDragFile, dragProblem, transfers } from "./transfer-queue";

export interface DragItem {
  name: string;
  path: string;
  size: number | null;
}

interface Drag {
  liveId: number;
  items: DragItem[];
  error: (message: unknown) => void;
  keys: number[];
  cancelled: boolean;
}

const drags = new Map<number, Drag>();
let nextDrag = Date.now();
let listening: Promise<unknown> | null = null;

async function deliver(drag: number, folders: number[]) {
  const active = drags.get(drag);
  if (!active) return;
  let problem: string | null;
  let sizeChanged = false;
  try {
    const keys = transfers.enqueue(
      active.liveId,
      active.items.map(({ name, path, size }, index) => ({
        name,
        total: size,
        job: {
          kind: "download" as const,
          path,
          folder: folders[index] ?? folders[0],
        },
      })),
    );
    active.keys = keys;
    const all = transfers.settled(keys);
    for (const key of keys) {
      const [item] = await transfers.settled([key]);
      if (item?.state === "done") continue;
      for (const other of keys) transfers.cancel(other);
      break;
    }
    const items = await all;
    problem = dragProblem(items, keys.length);
    if (!problem && folders.length === items.length) {
      const changed = changedDragFile(items, active.items);
      if (changed) {
        sizeChanged = true;
        problem = `The size of ${changed} changed. Refresh the folder and drag again.`;
      }
    }
    if (problem) for (const key of keys) transfers.remove(key);
  } catch (e) {
    problem = String(e);
  }
  try {
    await invoke("drag_out_ready", { drag, complete: problem === null });
  } catch (e) {
    problem ??= String(e);
  }
  drags.delete(drag);
  if (problem && (!active.cancelled || sizeChanged)) active.error(problem);
}

export async function dragOut(
  liveId: number,
  items: DragItem[],
  error: (message: unknown) => void,
) {
  const drag = nextDrag++;
  drags.set(drag, { liveId, items, error, keys: [], cancelled: false });
  try {
    listening ??= Promise.all([
      listen<{ drag: number; folders: number[] }>(
        "drag-out-requested",
        ({ payload }) => void deliver(payload.drag, payload.folders),
      ),
      listen<number>("drag-out-cancelled", ({ payload }) => {
        const active = drags.get(payload);
        if (!active) return;
        active.cancelled = true;
        drags.delete(payload);
        for (const key of active.keys) transfers.cancel(key);
      }),
    ]);
    await listening;
    await invoke("drag_out", {
      id: liveId,
      drag,
      files: items.map(({ path, size }) => ({ path, size })),
    });
  } catch (e) {
    drags.delete(drag);
    error(e);
  }
}
