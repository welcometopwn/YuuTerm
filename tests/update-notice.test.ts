import { test } from "node:test";
import assert from "node:assert/strict";
import { startupNotice, seenKey, skippedKey } from "../ui/update-notice.ts";

const release = {
  current: "0.4.0",
  latest: "0.5.0",
  available: true,
  installable: true,
  notes: "### Added\n- Update",
  current_notes: "### Fixed\n- Tabs",
};

test("skipping a release preserves unread changes and future reminders", (t) => {
  const values = new Map([[skippedKey, release.latest]]);
  const original = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    value: { getItem: (key: string) => values.get(key) ?? null },
  });
  t.after(() => {
    if (original) Object.defineProperty(globalThis, "localStorage", original);
    else Reflect.deleteProperty(globalThis, "localStorage");
  });
  assert.deepEqual(startupNotice(release), {
    ...release,
    available: false,
    showCurrent: true,
  });
  values.set(seenKey, release.current);
  assert.equal(startupNotice(release), null);
  assert.equal(release.available, true);
  const next = { ...release, latest: "0.5.1" };
  assert.deepEqual(startupNotice(next), next);
  values.delete(skippedKey);
  assert.deepEqual(startupNotice(release), release);
});
