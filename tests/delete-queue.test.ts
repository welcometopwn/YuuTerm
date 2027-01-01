import { test } from "node:test";
import assert from "node:assert/strict";
import { setImmediate } from "node:timers/promises";
import { DeleteQueue } from "../ui/delete-queue.ts";

function harness(folders: string[] = [], broken: string[] = []) {
  const removed: string[] = [];
  const cancels: unknown[] = [];
  const running = new Map<
    string,
    { resolve: () => void; reject: (e: Error) => void }
  >();
  const queue = new DeleteQueue((command, args) => {
    if (command === "file_cancel") {
      cancels.push(args);
      for (const job of running.values())
        job.reject(new Error("Cancelled after 3 deleted entries"));
      return Promise.resolve();
    }
    const { path, recursive } = args.action as {
      path: string;
      recursive: boolean;
    };
    if (broken.includes(path)) return Promise.reject("Permission denied");
    if (folders.includes(path)) {
      if (!recursive) return Promise.reject("Directory is not empty");
      return new Promise<void>((resolve, reject) =>
        running.set(path, {
          resolve: () => {
            running.delete(path);
            removed.push(path);
            resolve();
          },
          reject,
        }),
      );
    }
    removed.push(path);
    return Promise.resolve();
  });
  const add = (...paths: string[]) =>
    queue.enqueue(
      7,
      paths.map((path) => ({ path, name: path.slice(1) })),
    );
  const states = () =>
    queue
      .forLive(7)
      .items.map((i) => `${i.name}:${i.state}`)
      .join(",");
  const ask = () => queue.forLive(7).items.find((i) => i.state === "asking")!;
  return { queue, add, states, ask, removed, cancels, running };
}

test("asks for full folders first and deletes them after the other items", async () => {
  const h = harness(["/a", "/c"]);
  const done = h.add("/a", "/b", "/c");
  await setImmediate();
  assert.equal(h.states(), "a:asking,b:queued,c:queued");
  h.queue.answer(h.ask().key, true);
  await setImmediate();
  assert.deepEqual(h.removed, ["/b"]);
  assert.equal(h.ask().name, "c");
  h.queue.answer(h.ask().key, true);
  await setImmediate();
  h.running.get("/a")!.resolve();
  await setImmediate();
  assert.equal(h.states(), "c:running");
  assert.equal(h.queue.forLive(7).done, 2);
  h.running.get("/c")!.resolve();
  assert.deepEqual(await done, { deleted: 3, kept: 0, problem: "" });
  assert.equal(h.queue.forLive(7).items.length, 0);
});

test("declining keeps the folder and the untouched rest of its batch", async () => {
  const h = harness(["/b"]);
  const done = h.add("/a", "/b", "/c");
  await setImmediate();
  h.queue.answer(h.ask().key, false);
  assert.deepEqual(await done, { deleted: 1, kept: 2, problem: "" });
  assert.deepEqual(h.removed, ["/a"]);
});

test("cancelling stops the running folder and keeps everything waiting", async () => {
  const h = harness(["/a"]);
  const first = h.add("/a");
  await setImmediate();
  h.queue.answer(h.ask().key, true);
  const second = h.add("/b");
  await setImmediate();
  h.queue.cancel(7);
  const result = await first;
  assert.equal(result.kept, 1);
  assert.match(result.problem, /\/a: .*3 deleted entries/);
  assert.equal((await second).kept, 1);
  assert.deepEqual(h.cancels, [{ id: 7, deleting: true }]);
  assert.deepEqual(h.removed, []);
});

test("a failure stops its batch and stays listed until dismissed or retried", async () => {
  const h = harness([], ["/a"]);
  const result = await h.add("/a", "/b");
  assert.deepEqual(result, {
    deleted: 0,
    kept: 1,
    problem: "/a: Permission denied",
  });
  assert.equal(h.states(), "a:failed");
  await h.add("/a");
  assert.equal(h.states(), "a:failed");
  h.queue.dismiss(h.queue.forLive(7).items[0].key);
  assert.equal(h.states(), "");
});

test("active paths are not queued twice and closed connections are dropped", async () => {
  const h = harness(["/a"]);
  const first = h.add("/a");
  await setImmediate();
  assert.deepEqual(await h.add("/a"), { deleted: 0, kept: 0, problem: "" });
  h.queue.retainConnections(new Set([8]));
  assert.equal((await first).kept, 1);
  assert.equal(h.states(), "");
});
