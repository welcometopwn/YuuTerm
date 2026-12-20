import { test, type TestContext } from "node:test";
import assert from "node:assert/strict";
import { RdpFocus } from "../ui/rdp-focus.ts";

function setup(t: TestContext, result: boolean | undefined = true) {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let allowed = true;
  const send = t.mock.fn(async () => result);
  const focus = new RdpFocus(() => allowed, send);
  return {
    focus,
    block: () => (allowed = false),
    calls: async (count: number, ms = 0) => {
      t.mock.timers.tick(ms);
      await Promise.resolve();
      await Promise.resolve();
      assert.equal(send.mock.callCount(), count);
    },
  };
}

test("first connection waits for the desktop and ignores subsequent polls and resizes", async (t) => {
  const { focus, calls } = setup(t);
  focus.select(true);
  focus.placementComplete();
  focus.status(1, false, true);
  await calls(0);
  focus.status(2, true, true);
  await calls(1);
  focus.status(3, true, true);
  focus.placementComplete();
  await calls(1, 1000);
  focus.select(true);
  await calls(2);
});

test("tab return and overlay dismissal wait for placement", async (t) => {
  const { focus, calls } = setup(t);
  focus.status(1, true, true);
  focus.select(true);
  await calls(0);
  focus.placementComplete();
  await calls(1);
  focus.hide();
  focus.status(2, true, true);
  await calls(1);
  focus.placementComplete();
  await calls(2);
  focus.select(false);
  focus.hide();
  focus.placementComplete();
  await calls(2);
});

test("tools and text input win over delayed focus, including a retry", async (t) => {
  const { focus, calls, block } = setup(t, false);
  focus.select(true);
  focus.placementComplete();
  focus.cancel();
  focus.status(1, true, true);
  await calls(0);
  focus.select(true);
  await calls(1);
  block();
  await calls(1, 100);
  focus.select(true);
  await calls(1);
});

test("retry only once, cancel on tab switch or disconnect", async (t) => {
  const { focus, calls } = setup(t, false);
  focus.status(1, true, true);
  focus.placementComplete();
  focus.select(true);
  await calls(1);
  await calls(2, 80);
  await calls(2, 1000);
  focus.select(true);
  await calls(3);
  focus.select(false);
  await calls(3, 100);
  focus.select(true);
  focus.status(2, false, true);
  await calls(3);
});

test("a skipped native request never retries", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const send = t.mock.fn(async () => undefined);
  const focus = new RdpFocus(() => true, send);
  focus.select(true);
  focus.status(1, true, true);
  focus.placementComplete();
  t.mock.timers.tick(0);
  await Promise.resolve();
  await Promise.resolve();
  t.mock.timers.tick(1000);
  assert.equal(send.mock.callCount(), 1);
});

test("a late result cannot refocus an old session after reconnect", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const pending = Promise.withResolvers<boolean>();
  const send = t.mock.fn(() => pending.promise);
  const focus = new RdpFocus(() => true, send);
  focus.select(true);
  focus.placementComplete();
  focus.status(1, true, true);
  t.mock.timers.tick(0);
  focus.cancel();
  pending.resolve(false);
  await Promise.resolve();
  await Promise.resolve();
  t.mock.timers.tick(1000);
  assert.equal(send.mock.callCount(), 1);
});

test("placement can complete before the native child becomes visible", async (t) => {
  const { focus, calls } = setup(t);
  focus.select(true);
  focus.status(1, false, false);
  focus.placementComplete();
  focus.status(2, true, false);
  await calls(0);
  focus.status(3, true, true);
  await calls(1);
  focus.status(4, true, true);
  await calls(1);
});

test("late and duplicate snapshots cannot undo a connection or cancel a focus request", async (t) => {
  const { focus, calls } = setup(t);
  focus.select(true);
  focus.placementComplete();
  assert.equal(focus.status(3, true, true), true);
  assert.equal(focus.status(2, false, false), false);
  assert.equal(focus.status(3, false, false), false);
  await calls(1);
  focus.select(true);
  await calls(2);
  assert.equal(focus.status(4, false, false), true);
  assert.equal(focus.status(3, true, true), false);
  focus.select(true);
  await calls(2);
});
