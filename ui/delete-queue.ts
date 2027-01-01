import { invoke } from "@tauri-apps/api/core";

export interface DeleteItem {
  key: number;
  liveId: number;
  batch: number;
  name: string;
  path: string;
  state: "queued" | "asking" | "confirmed" | "running" | "failed";
  error: string;
}

export interface DeleteView {
  items: DeleteItem[];
  done: number;
  total: number;
}

export interface DeleteResult {
  deleted: number;
  kept: number;
  problem: string;
}

interface Batch extends DeleteResult {
  liveId: number;
  total: number;
  resolve: (result: DeleteResult) => void;
}

type Invoke = (
  command: string,
  args: Record<string, unknown>,
) => Promise<unknown>;

export class DeleteQueue {
  private items: DeleteItem[] = [];
  private batches = new Map<number, Batch>();
  private views = new Map<number, DeleteView>();
  private listeners = new Set<() => void>();
  private pumping = new Set<number>();
  private cancelling = new Set<number>();
  private nextKey = 1;
  private call: Invoke;

  constructor(call: Invoke = invoke) {
    this.call = call;
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  forLive(liveId: number): DeleteView {
    let view = this.views.get(liveId);
    if (!view) {
      const batches = [...this.batches.values()].filter(
        (b) => b.liveId === liveId,
      );
      view = {
        items: this.items.filter((i) => i.liveId === liveId),
        done: batches.reduce((sum, b) => sum + b.deleted, 0),
        total: batches.reduce((sum, b) => sum + b.total, 0),
      };
      this.views.set(liveId, view);
    }
    return view;
  }

  enqueue(
    liveId: number,
    entries: { name: string; path: string }[],
  ): Promise<DeleteResult> {
    const known = this.items.filter((i) => i.liveId === liveId);
    const fresh = entries.filter(
      (e) => !known.some((i) => i.path === e.path && i.state !== "failed"),
    );
    this.items = this.items.filter(
      (i) =>
        i.state !== "failed" ||
        i.liveId !== liveId ||
        !fresh.some((e) => e.path === i.path),
    );
    return new Promise((resolve) => {
      const batch = this.nextKey++;
      this.batches.set(batch, {
        liveId,
        total: fresh.length,
        deleted: 0,
        kept: 0,
        problem: "",
        resolve,
      });
      for (const { name, path } of fresh)
        this.items.push({
          key: this.nextKey++,
          liveId,
          batch,
          name,
          path,
          state: "queued",
          error: "",
        });
      this.settle();
      void this.pump(liveId);
    });
  }

  answer(key: number, yes: boolean) {
    const item = this.find(key);
    if (item?.state !== "asking") return;
    if (yes) this.update(item, { state: "confirmed" });
    else
      this.keep(
        (i) => i === item || (i.batch === item.batch && i.state === "queued"),
      );
    this.settle();
    void this.pump(item.liveId);
  }

  cancel(liveId: number) {
    this.keep(
      (i) =>
        i.liveId === liveId && i.state !== "running" && i.state !== "failed",
    );
    const running = this.items.find(
      (i) => i.liveId === liveId && i.state === "running",
    );
    if (running) {
      this.cancelling.add(running.key);
      void this.call("file_cancel", { id: liveId, deleting: true }).catch(
        () => {},
      );
    }
    this.settle();
  }

  dismiss(key: number) {
    this.items = this.items.filter(
      (i) => i.key !== key || i.state !== "failed",
    );
    this.settle();
  }

  retainConnections(ids: ReadonlySet<number>) {
    if (this.items.every((i) => ids.has(i.liveId))) return;
    this.keep((i) => !ids.has(i.liveId));
    this.settle();
  }

  private find(key: number) {
    return this.items.find((i) => i.key === key);
  }

  private update(item: DeleteItem, patch: Partial<DeleteItem>) {
    this.items = this.items.map((i) =>
      i.key === item.key ? { ...i, ...patch } : i,
    );
  }

  private keep(match: (item: DeleteItem) => boolean) {
    this.items = this.items.filter((item) => {
      if (!match(item)) return true;
      const batch = this.batches.get(item.batch);
      if (batch) batch.kept++;
      return false;
    });
  }

  private settle() {
    for (const [key, batch] of this.batches)
      if (!this.items.some((i) => i.batch === key && i.state !== "failed")) {
        this.batches.delete(key);
        const { deleted, kept, problem } = batch;
        batch.resolve({ deleted, kept, problem });
      }
    this.views.clear();
    for (const listener of this.listeners) listener();
  }

  private next(liveId: number) {
    const mine = this.items.filter((i) => i.liveId === liveId);
    return (
      mine.find(
        (i) =>
          i.state === "queued" &&
          !mine.some((o) => o.batch === i.batch && o.state === "asking"),
      ) ?? mine.find((i) => i.state === "confirmed")
    );
  }

  private async pump(liveId: number) {
    if (this.pumping.has(liveId)) return;
    this.pumping.add(liveId);
    try {
      for (let item; (item = this.next(liveId));)
        await this.remove(item.key, item.state === "confirmed");
    } finally {
      this.pumping.delete(liveId);
    }
  }

  private async remove(key: number, recursive: boolean) {
    const { liveId, path } = this.find(key)!;
    this.update(this.find(key)!, { state: "running" });
    this.settle();
    let problem: string | null = null;
    try {
      await this.call("file_action", {
        id: liveId,
        action: { kind: "delete", path, recursive },
      });
    } catch (e) {
      problem = String(e);
    }
    const cancelled = this.cancelling.delete(key);
    const item = this.find(key);
    const batch = item && this.batches.get(item.batch);
    if (!item || !batch) return;
    if (problem === null) {
      batch.deleted++;
      this.items = this.items.filter((i) => i.key !== key);
    } else if (cancelled) {
      if (recursive) batch.problem = `${path}: ${problem}`;
      this.keep((i) => i.key === key);
    } else if (!recursive && problem.includes("Directory is not empty"))
      this.update(item, { state: "asking" });
    else {
      batch.problem = `${path}: ${problem}`;
      this.update(item, { state: "failed", error: problem });
      this.keep((i) => i.batch === item.batch && i.state === "queued");
    }
    this.settle();
  }
}

export const deletions = new DeleteQueue();
