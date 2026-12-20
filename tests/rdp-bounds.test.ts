import { test } from "node:test";
import assert from "node:assert/strict";
import { rdpBounds } from "../ui/rdp-bounds.ts";

test("the right pane at a half-pixel split ends inside the native client", () => {
  const rect = { left: 767.5, top: 483.5, right: 1280, bottom: 820 };
  assert.deepEqual(rdpBounds(rect, 1), [768, 484, 512, 336]);
  for (const scale of [1, 1.25, 1.5, 1.75, 2]) {
    const [x, y, w, h] = rdpBounds(rect, scale);
    assert.equal(x + w, Math.round(1280 * scale));
    assert.equal(y + h, Math.round(820 * scale));
  }
});
