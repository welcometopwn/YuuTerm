import { test } from "node:test";
import assert from "node:assert/strict";
import {
  changedDragFile,
  dragProblem,
  type TransferItem,
} from "../ui/transfer-queue.ts";

test("a stale Explorer size is detected even if progress reports a newer total", () => {
  const listing = [{ name: "server.log", size: 1_000_000 }];
  for (const bytes of [400_000, 1_700_000]) {
    const done = [{ bytes, total: bytes } as TransferItem];
    assert.equal(changedDragFile(done, listing), "server.log");
    assert.equal(
      changedDragFile(done, [{ name: "folder", size: null }]),
      undefined,
    );
  }
});

const item = (state: TransferItem["state"], error = "") =>
  ({ state, error }) as TransferItem;

test("only a complete download is handed to Windows", () => {
  assert.equal(dragProblem([item("done"), item("done")], 2), null);
  assert.match(
    dragProblem([item("done"), item("failed", "No space")], 2)!,
    /not everything was copied\. No space/,
  );
  assert.match(dragProblem([item("cancelled")], 1)!, /cancelled/);
  assert.match(dragProblem([], 1)!, /cancelled/);
});
