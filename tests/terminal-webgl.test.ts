import assert from "node:assert/strict";
import { test } from "node:test";
import { TerminalWebglAddon } from "../ui/terminal-webgl.ts";

test("WebGL teardown releases the blink manager even with a shell cursor override", () => {
  const addon = new TerminalWebglAddon();
  let stopped = false;
  Object.assign(addon, {
    _renderer: {
      _cursorBlinkStateManager: { dispose: () => (stopped = true) },
    },
  });
  addon.dispose();
  assert.equal(stopped, true);
});

test("an unavailable WebGL context needs no blink manager", () => {
  const addon = new TerminalWebglAddon();
  assert.doesNotThrow(() => addon.dispose());
});
