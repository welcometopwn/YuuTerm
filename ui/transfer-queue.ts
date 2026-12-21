import { invoke } from "@tauri-apps/api/core";

export type TransferState =
  "queued" | "running" | "done" | "failed" | "cancelled";

export type TransferJob =
  | { kind: "upload"; token: number; directory: string }
  | { kind: "download"; path: string; folder: number };

export interface TransferItem {
  key: number;
  liveId: number;
  name: string;
  job: TransferJob;
  state: TransferState;
  bytes: number;
  total: number | null;
  speed: number;
  error: string;
  skipped: number;
}

type Progress = { upload: boolean; bytes: number; total: number | null };
type Invoke = <T>(
  command: string,
  args?: Record<string, unknown>,
) => Promise<T>;

const MAX_ITEMS = 500;
const POLL_MS = 250;

export class TransferQueue {
  private items: TransferItem[] = [];
  private listeners = new Set<() => void>();
  private running = new Set<number>();
  private cancelling = new Set<number>();
  private nextKey = 1;
  private views = new Map<number, TransferItem[]>();
  private call: Invoke;
  private now: () => number;
  private sleep: (ms: number) => Promise<void>;

  constructor(
    call: Invoke = invoke,
    now: () => number = () => performance.now(),
    sleep: (ms: number) => Promise<void> = (ms) =>
      new Promise((r) => setTimeout(r, ms)),
  ) {
    this.call = call;
    this.now = now;
    this.sleep = sleep;
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  forLive(liveId: number): TransferItem[] {
    let view = this.views.get(liveId);
    if (!view) {
      view = this.items.filter((i) => i.liveId === liveId);
      this.views.set(liveId, view);
    }
    return view;
  }

  enqueue(
    liveId: number,
    entries: { name: string; job: TransferJob; total?: number | null }[],
  ): number[] {
    const pending = this.items.filter(
      (i) => i.state === "running" || i.state === "queued",
    ).length;
    if (pending + entries.length > MAX_ITEMS) {
      this.release(entries.map((e) => e.job));
      throw new Error("Transfer queue full. Wait for transfers to finish.");
    }
    const keys: number[] = [];
    for (const entry of entries) {
      const key = this.nextKey++;
      keys.push(key);
      this.items.push({
        key,
        liveId,
        name: entry.name,
        job: entry.job,
        state: "queued",
        bytes: 0,
        total: entry.total ?? null,
        speed: 0,
        error: "",
        skipped: 0,
      });
    }
    this.trim();
    this.changed();
    void this.pump(liveId);
    return keys;
  }

  /** Resolves once every listed item has stopped running or was removed. */
  settled(keys: number[]): Promise<TransferItem[]> {
    return new Promise((resolve) => {
      const check = () => {
        const items = keys.flatMap((k) => this.find(k) ?? []);
        if (items.some((i) => i.state === "queued" || i.state === "running"))
          return;
        stop();
        resolve(items);
      };
      const stop = this.subscribe(check);
      check();
    });
  }

  cancel(key: number) {
    const item = this.find(key);
    if (!item) return;
    if (item.state === "queued") this.update(item, { state: "cancelled" });
    else if (item.state === "running") {
      this.cancelling.add(key);
      void this.call("file_cancel", { id: item.liveId, key }).catch(() => {});
    }
  }

  cancelAll(liveId: number) {
    for (const item of this.items)
      if (item.liveId === liveId && item.state === "queued")
        this.update(item, { state: "cancelled" }, false);
    const running = this.items.find(
      (i) => i.liveId === liveId && i.state === "running",
    );
    if (running) this.cancel(running.key);
    this.changed();
  }

  retry(key: number) {
    const item = this.find(key);
    if (!item || (item.state !== "failed" && item.state !== "cancelled"))
      return;
    this.update(item, {
      state: "queued",
      bytes: 0,
      speed: 0,
      error: "",
    });
    void this.pump(item.liveId);
  }

  remove(key: number) {
    const item = this.find(key);
    if (!item || item.state === "running") return;
    this.items = this.items.filter((i) => i !== item);
    this.forget([item]);
    this.changed();
  }

  clearFinished(liveId: number) {
    const finished = this.items.filter(
      (i) => i.liveId === liveId && i.state === "done",
    );
    this.items = this.items.filter((i) => !finished.includes(i));
    this.forget(finished);
    this.changed();
  }

  retainConnections(ids: ReadonlySet<number>) {
    const stale = this.items.filter((i) => !ids.has(i.liveId));
    if (!stale.length) return;
    this.items = this.items.filter((i) => ids.has(i.liveId));
    this.forget(stale);
    this.changed();
  }

  private trim() {
    while (this.items.length > MAX_ITEMS) {
      const index = this.items.findIndex(
        (i) => i.state !== "running" && i.state !== "queued",
      );
      if (index < 0) break;
      this.forget(this.items.splice(index, 1));
    }
  }

  private forget(items: TransferItem[]) {
    this.release(items.map((item) => item.job));
  }

  private release(jobs: TransferJob[]) {
    const token = (job: TransferJob) =>
      job.kind === "upload" ? job.token : job.folder;
    const tokens = [...new Set(jobs.map(token))].filter(
      (t) => !this.items.some((i) => token(i.job) === t),
    );
    if (tokens.length)
      void this.call("transfer_forget", { tokens }).catch(() => {});
  }

  private find(key: number) {
    return this.items.find((i) => i.key === key);
  }

  private update(
    item: TransferItem,
    patch: Partial<TransferItem>,
    notify = true,
  ) {
    const index = this.items.indexOf(item);
    if (index < 0) return;
    this.items[index] = { ...item, ...patch };
    if (notify) this.changed();
  }

  private changed() {
    this.views.clear();
    for (const listener of this.listeners) listener();
  }

  private async pump(liveId: number) {
    if (this.running.has(liveId)) return;
    this.running.add(liveId);
    try {
      for (;;) {
        const next = this.items.find(
          (i) => i.liveId === liveId && i.state === "queued",
        );
        if (!next) return;
        await this.runOne(next.key);
      }
    } finally {
      this.running.delete(liveId);
    }
  }

  private async runOne(key: number) {
    const start = this.find(key)!;
    this.cancelling.delete(key);
    this.update(start, { state: "running", bytes: 0, speed: 0, error: "" });
    const started = this.now();
    let finished = false;
    const poll = async () => {
      let last = { bytes: 0, at: started };
      while (!finished) {
        await this.sleep(POLL_MS);
        if (finished) return;
        const progress = await this.call<Progress | null>("transfer_progress", {
          id: start.liveId,
          key,
        }).catch(() => null);
        const item = this.find(key);
        if (finished || !item || !progress) continue;
        const at = this.now();
        let speed = item.speed;
        if (at > last.at && progress.bytes >= last.bytes) {
          const sample =
            ((progress.bytes - last.bytes) * 1000) / (at - last.at);
          speed = speed ? speed * 0.7 + sample * 0.3 : sample;
        }
        last = { bytes: progress.bytes, at };
        this.update(item, {
          bytes: progress.bytes,
          total: progress.total ?? item.total,
          speed,
        });
      }
    };
    void poll();
    try {
      const result = await this.call<{ bytes: number; skipped: number }>(
        "transfer_run",
        { id: start.liveId, key, job: start.job },
      );
      finished = true;
      const item = this.find(key);
      if (item) {
        this.update(item, {
          state: "done",
          bytes: result.bytes,
          total: item.total ?? result.bytes,
          skipped: result.skipped,
          speed: (result.bytes * 1000) / Math.max(1, this.now() - started),
        });
      }
    } catch (e) {
      finished = true;
      const item = this.find(key);
      if (item)
        this.update(item, {
          state: this.cancelling.has(key) ? "cancelled" : "failed",
          error: String(e),
          speed: 0,
        });
    } finally {
      finished = true;
      this.cancelling.delete(key);
    }
  }
}

export const transfers = new TransferQueue();

export function formatBytes(bytes: number): string {
  const units = ["B", "KiB", "MiB", "GiB"];
  let value = bytes,
    unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${unit ? value.toFixed(1) : Math.round(value)} ${units[unit]}`;
}
