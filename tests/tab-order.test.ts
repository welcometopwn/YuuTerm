import { test } from "node:test";
import assert from "node:assert/strict";
import { moveTab, tabDropSlot, pinnedFirst } from "../ui/tab-order.ts";

test("Dropping a tab inserts it at the slot between neighbours", () => {
  const order = [1, 2, 3, 4];
  assert.deepEqual(moveTab(order, 1, 3), [2, 3, 1, 4]);
  assert.deepEqual(moveTab(order, 4, 1), [1, 4, 2, 3]);
  assert.deepEqual(moveTab(order, 2, 4), [1, 3, 4, 2]);
  assert.deepEqual(moveTab(order, 3, 0), [3, 1, 2, 4]);
});

test("Drops beside the dragged tab or for unknown tabs keep the order", () => {
  const order = [1, 2, 3];
  assert.equal(moveTab(order, 2, 1), order);
  assert.equal(moveTab(order, 2, 2), order);
  assert.equal(moveTab(order, 9, 0), order);
  assert.deepEqual(moveTab(order, 1, 99), [2, 3, 1]);
  assert.deepEqual(moveTab(order, 3, -5), [3, 1, 2]);
});

test("The drop slot counts tab centres left of the pointer", () => {
  const centers = [50, 150, 250];
  assert.equal(tabDropSlot(centers, 10), 0);
  assert.equal(tabDropSlot(centers, 120), 1);
  assert.equal(tabDropSlot(centers, 260), 3);
});

test("pins keep both groups in order and never open missing sessions", () => {
  const pins = new Set([4, 2, 9]);
  const order = [1, 2, 3, 4];
  assert.deepEqual(pinnedFirst(order, pins), [2, 4, 1, 3]);
  assert.deepEqual(
    pinnedFirst(moveTab([2, 4, 1, 3], 3, 0), pins),
    [2, 4, 3, 1],
  );
  assert.deepEqual(order, [1, 2, 3, 4]);
});
