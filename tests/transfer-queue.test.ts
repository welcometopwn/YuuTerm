import { test } from "node:test";
import assert from "node:assert/strict";
import { TransferQueue, formatBytes } from "../ui/transfer-queue.ts";

type Call = { command: string; args?: Record<string, unknown> };

function harness(
  run: (args: Record<string, unknown>, attempt: number) => Promise<unknown>,
) {
  const calls: Call[] = [];
  const attempts = new Map<string, number>();
  let clock = 0;
  const queue = new TransferQueue(
    async <T>(command: string, args?: Record<string, unknown>) => {
      calls.push({ command, args });
      if (command === "transfer_run") {
        const job = JSON.stringify(args!.job);
        const attempt = (attempts.get(job) ?? 0) + 1;
        attempts.set(job, attempt);
        return (await run(args!, attempt)) as T;
      }
      if (command === "transfer_progress") {
        clock += 1000;
        return { upload: true, bytes: clock, total: 10_000 } as T;
      }
      return undefined as T;
    },
    () => clock,
    () => new Promise((r) => setTimeout(r, 1)),
  );
  return { queue, calls };
}

const upload = (token: number) => ({
  name: `f${token}`,
  job: { kind: "upload" as const, token, directory: "/srv" },
});

test("runs one transfer at a time per connection in order", async () => {
  let active = 0,
    peak = 0;
  const order: number[] = [];
  const { queue } = harness(async (args) => {
    active++;
    peak = Math.max(peak, active);
    order.push((args.job as { token: number }).token);
    await new Promise((r) => setTimeout(r, 5));
    active--;
    return { bytes: 3, skipped: 0 };
  });
  const keys = queue.enqueue(7, [upload(1), upload(2), upload(3)]);
  const done = await queue.settled(keys);
  assert.equal(peak, 1);
  assert.deepEqual(order, [1, 2, 3]);
  assert.ok(done.every((i) => i.state === "done" && i.bytes === 3));
});

test("keeps items per live id and reports byte progress and speed", async () => {
  const releases: (() => void)[] = [];
  const { queue } = harness(
    () =>
      new Promise((r) => {
        releases.push(() => r({ bytes: 10_000, skipped: 0 }));
      }),
  );
  const [key] = queue.enqueue(1, [upload(1)]);
  const [other] = queue.enqueue(2, [upload(2)]);
  await new Promise((r) => setTimeout(r, 30));
  const running = queue.forLive(1)[0];
  assert.equal(queue.forLive(1).length, 1);
  assert.equal(queue.forLive(2).length, 1);
  assert.equal(running.state, "running");
  assert.ok(running.bytes > 0);
  assert.equal(running.total, 10_000);
  assert.ok(running.speed > 0);
  assert.equal(queue.forLive(1), queue.forLive(1));
  releases.forEach((release) => release());
  await queue.settled([key, other]);
});

test("a batch keeps its results when one connection clears completed rows", async () => {
  let release!: () => void;
  const { queue } = harness(async ({ id }) => {
    if (id === 2) await new Promise<void>((resolve) => (release = resolve));
    return { bytes: 1, skipped: 0 };
  });
  const first = queue.enqueue(1, [upload(1)]);
  const second = queue.enqueue(2, [upload(2)]);
  const batch = queue.settled([...first, ...second]);
  await queue.settled(first);
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(queue.forLive(1).length, 0);
  release();
  assert.deepEqual(
    (await batch).map((item) => item.key),
    [...first, ...second],
  );
});

test("failures stay failed until retried manually", async () => {
  const { queue, calls } = harness(async (_args, attempt) => {
    if (attempt === 1) throw "SFTP closed";
    return { bytes: 1, skipped: 0 };
  });
  const [key] = queue.enqueue(1, [upload(1)]);
  const [failed] = await queue.settled([key]);
  assert.equal(failed.state, "failed");
  assert.equal(failed.error, "SFTP closed");
  await new Promise((r) => setTimeout(r, 10));
  assert.equal(calls.filter((c) => c.command === "transfer_run").length, 1);
  queue.retry(key);
  const [retried] = await queue.settled([key]);
  assert.equal(retried.state, "done");
});

test("cancel marks running work cancelled and skips queued work", async () => {
  const { queue, calls } = harness(
    () =>
      new Promise((_, reject) => {
        setTimeout(() => reject("Cancelled"), 20);
      }),
  );
  const keys = queue.enqueue(4, [upload(1), upload(2)]);
  await new Promise((r) => setTimeout(r, 5));
  queue.cancelAll(4);
  const done = await queue.settled(keys);
  assert.deepEqual(
    done.map((i) => i.state),
    ["cancelled", "cancelled"],
  );
  assert.ok(calls.some((c) => c.command === "file_cancel" && c.args?.id === 4));
  assert.equal(calls.filter((c) => c.command === "transfer_run").length, 1);
});

test("finished transfers leave the list and release their staged token", async () => {
  const { queue, calls } = harness(async () => ({ bytes: 1, skipped: 0 }));
  const [key] = queue.enqueue(1, [upload(9)]);
  await queue.settled([key]);
  await new Promise((r) => setTimeout(r, 5));
  assert.equal(queue.forLive(1).length, 0);
  assert.deepEqual(calls.find((c) => c.command === "transfer_forget")?.args, {
    tokens: [9],
  });
});

test("formats byte counts", () => {
  assert.equal(formatBytes(512), "512 B");
  assert.equal(formatBytes(1536), "1.5 KiB");
  assert.equal(formatBytes(5 * 1024 ** 3), "5.0 GiB");
});

test("closing a connection discards pending jobs and never replays them on a new id", async () => {
  const { queue, calls } = harness(async () => ({ bytes: 1, skipped: 0 }));
  const keys = queue.enqueue(7, [upload(3), upload(4)]);
  queue.retainConnections(new Set([8]));
  assert.deepEqual(await queue.settled(keys), []);
  assert.deepEqual(queue.forLive(8), []);
  assert.equal(calls.filter((c) => c.command === "transfer_run").length, 1);
});
test("finished transfers with skipped entries stay until they are removed", async () => {
  const { queue } = harness(async (args) => ({
    bytes: 1,
    skipped: (args.job as { token: number }).token === 1 ? 2 : 0,
  }));
  const keys = queue.enqueue(1, [upload(1), upload(2)]);
  const done = await queue.settled(keys);
  assert.equal(done.length, 2);
  await new Promise((r) => setTimeout(r, 5));
  assert.deepEqual(
    queue.forLive(1).map((i) => i.key),
    [keys[0]],
  );
  queue.remove(keys[0]);
  assert.equal(queue.forLive(1).length, 0);
});
test("shared download destination stays valid until the last retry is removed", async () => {
  const { queue, calls } = harness(() => Promise.reject("SFTP closed"));
  const keys = queue.enqueue(
    1,
    ["a", "b"].map((name) => ({
      name,
      job: { kind: "download" as const, path: "/" + name, folder: 123 },
    })),
  );
  await queue.settled(keys);
  queue.remove(keys[0]);
  assert.ok(!calls.some((c) => c.command === "transfer_forget"));
  queue.remove(keys[1]);
  assert.deepEqual(calls.find((c) => c.command === "transfer_forget")?.args, {
    tokens: [123],
  });
});
test("oversized queue admission is atomic", () => {
  const { queue } = harness(async () => ({ bytes: 1, skipped: 0 }));
  assert.throws(
    () =>
      queue.enqueue(
        1,
        Array.from({ length: 501 }, (_, i) => upload(i)),
      ),
    /full/,
  );
  assert.equal(queue.forLive(1).length, 0);
});
