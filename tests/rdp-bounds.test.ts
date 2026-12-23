import { test } from "node:test";
import assert from "node:assert/strict";
import { rdpBounds, rdpMenuCutout } from "../ui/rdp-bounds.ts";

test("the right pane at a half-pixel split ends inside the native client", () => {
  const rect = { left: 767.5, top: 483.5, right: 1280, bottom: 820 };
  assert.deepEqual(rdpBounds(rect, 1), [768, 484, 512, 336]);
  for (const scale of [1, 1.25, 1.5, 1.75, 2]) {
    const [x, y, w, h] = rdpBounds(rect, scale);
    assert.equal(x + w, Math.round(1280 * scale));
    assert.equal(y + h, Math.round(820 * scale));
  }
});

test("menus cut out only overlapping physical pixels in each split pane", () => {
  const pane = { left: 100.5, top: 50, right: 500, bottom: 400 };
  const menu = { left: 80, top: 35, right: 192.5, bottom: 127.5 };
  assert.deepEqual(rdpMenuCutout(pane, menu, 1.25), [0, 0, 115, 97]);
  assert.deepEqual(
    rdpMenuCutout(
      pane,
      { left: 480.5, top: 391.5, right: 600, bottom: 700 },
      2,
    ),
    [760, 683, 799, 700],
  );
  assert.equal(rdpMenuCutout(pane, { ...menu, right: pane.left }, 1.5), null);
  assert.equal(rdpMenuCutout(pane, { ...menu, top: menu.bottom }, 1), null);
});
