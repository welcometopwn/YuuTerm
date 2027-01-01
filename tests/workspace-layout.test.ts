import { test } from "node:test";
import assert from "node:assert/strict";
import {
  defaultWorkspaceLayout,
  normalizeWorkspaceLayout,
  readWorkspaceLayout,
  moveFileColumn,
  layoutStorageKey,
  toggleSidebarWidth,
  defaultSplitRatios,
  normalizeSplitRatios,
  splitBounds,
  clampSplit,
} from "../ui/workspace-layout.ts";

test("sidebar and customized column arrangement survive a serialized restart", () => {
  const saved = {
    ...defaultWorkspaceLayout(),
    sidebarWidth: 760,
    sidebarOpen: false,
    toolsWidth: 520,
    columns: ["owner", "name", "size", "modified"],
    widths: { name: 196, size: 106, modified: 186, owner: 216 },
    sort: { column: "size", direction: "desc" },
    splits: { two: 0.3, four: 0.65, left: 0.2, right: 0.8 },
  };
  const storage = {
    getItem(key: string) {
      assert.equal(key, layoutStorageKey);
      return JSON.stringify(saved);
    },
  };
  assert.deepEqual(readWorkspaceLayout(storage), saved);
});
test("damaged, future and oversized layout storage safely fall back without writing", () => {
  for (const text of [
    "{",
    "null",
    "[]",
    JSON.stringify({ version: 2, sidebarWidth: 900 }),
    " ".repeat(4097),
  ])
    assert.deepEqual(
      readWorkspaceLayout({ getItem: () => text }),
      defaultWorkspaceLayout(),
    );
  assert.deepEqual(
    readWorkspaceLayout({
      getItem() {
        throw Error("storage unavailable");
      },
    }),
    defaultWorkspaceLayout(),
  );
});
test("partial layout validation bounds sizes and refuses duplicate/unknown columns and invalid sort", () => {
  const result = normalizeWorkspaceLayout({
    version: 1,
    sidebarWidth: 1e8,
    sidebarOpen: "yes",
    toolsWidth: 5,
    widths: { name: 1e8, size: -5, owner: NaN, modified: Infinity },
    columns: ["name", "name", "size", "other"],
    sort: { column: "unknown", direction: "desc" },
  });
  assert.equal(result.sidebarWidth, 3000);
  assert.equal(result.sidebarOpen, true);
  assert.equal(result.toolsWidth, 240);
  assert.deepEqual(result.widths, {
    name: 1200,
    size: 64,
    modified: 170,
    owner: 200,
  });
  assert.deepEqual(result.columns, defaultWorkspaceLayout().columns);
  assert.deepEqual(result.sort, defaultWorkspaceLayout().sort);
});
test("moving columns preserves identities and leaves the source order unchanged", () => {
  const columns = defaultWorkspaceLayout().columns;
  const moved = moveFileColumn(columns, "owner", "name");
  assert.deepEqual(moved, ["owner", "name", "size", "modified"]);
  assert.deepEqual(columns, ["name", "size", "modified", "owner"]);
  assert.deepEqual(moveFileColumn(moved, "owner", "modified"), [
    "name",
    "size",
    "modified",
    "owner",
  ]);
  assert.deepEqual(moveFileColumn(columns, "name", "name"), columns);
});
test("split ratios default to halves and old layouts without splits keep their other fields", () => {
  assert.deepEqual(defaultWorkspaceLayout().splits, {
    two: 0.5,
    four: 0.5,
    left: 0.5,
    right: 0.5,
  });
  const old = { ...defaultWorkspaceLayout(), sidebarWidth: 600 } as Record<
    string,
    unknown
  >;
  delete old.splits;
  const result = readWorkspaceLayout({ getItem: () => JSON.stringify(old) });
  assert.equal(result.sidebarWidth, 600);
  assert.deepEqual(result.splits, defaultSplitRatios());
});
test("persisted split ratios are bounded and invalid fields fall back individually", () => {
  assert.deepEqual(
    normalizeWorkspaceLayout({
      version: 1,
      splits: { two: 0, four: 1.5, left: "0.3", right: NaN },
    }).splits,
    { two: 0.1, four: 0.9, left: 0.5, right: 0.5 },
  );
  assert.deepEqual(
    normalizeSplitRatios({ two: -Infinity, four: Infinity, left: null }),
    defaultSplitRatios(),
  );
  for (const raw of [null, [], "x", 3, [0.2, 0.3]])
    assert.deepEqual(normalizeSplitRatios(raw), defaultSplitRatios());
  assert.deepEqual(
    normalizeSplitRatios({ two: 0.1, four: 0.9, left: 0.25, right: 0.75 }),
    { two: 0.1, four: 0.9, left: 0.25, right: 0.75 },
  );
  const parsed = readWorkspaceLayout({
    getItem: () =>
      '{"version":1,"splits":{"two":1e308,"four":-1e308,"left":0.42,"extra":1}}',
  });
  assert.deepEqual(parsed.splits, {
    two: 0.9,
    four: 0.1,
    left: 0.42,
    right: 0.5,
  });
  assert.ok(!("extra" in parsed.splits));
});
test("split bounds keep minimum column width and row height", () => {
  assert.deepEqual(splitBounds(1200, "x"), [0.2, 0.8]);
  assert.deepEqual(splitBounds(600, "y"), [0.2, 0.8]);
  assert.deepEqual(splitBounds(4800, "x"), [0.1, 0.9]);
  assert.deepEqual(splitBounds(4800, "y"), [0.1, 0.9]);
  assert.deepEqual(splitBounds(2400, "x"), [0.1, 0.9]);
  const [low, high] = splitBounds(1000, "x");
  assert.equal(low, 0.24);
  assert.ok(Math.abs(high - 0.76) < 1e-12);
  assert.equal(splitBounds(480, "x")[0], 0.5);
  assert.equal(splitBounds(240, "y")[0], 0.5);
});
test("split bounds relax to equal halves for small and degenerate sizes", () => {
  for (const size of [479, 300, 1, 0, -10, NaN, Infinity, -Infinity])
    assert.deepEqual(splitBounds(size, "x"), [0.5, 0.5]);
  for (const size of [239, 120, 0, NaN])
    assert.deepEqual(splitBounds(size, "y"), [0.5, 0.5]);
  assert.deepEqual(
    splitBounds(481, "x").map((v) => v < 0.5),
    [true, false],
  );
});
test("clampSplit bounds rendering and input values for the given size", () => {
  assert.equal(clampSplit(0.05, 1200, "x"), 0.2);
  assert.equal(clampSplit(0.95, 1200, "x"), 0.8);
  assert.equal(clampSplit(0.35, 1200, "x"), 0.35);
  assert.equal(clampSplit(0.1, 600, "y"), 0.2);
  assert.equal(clampSplit(0.12, 4800, "y"), 0.12);
  assert.equal(clampSplit(0.05, 4800, "y"), 0.1);
  assert.equal(clampSplit(0.97, 4800, "x"), 0.9);
  assert.equal(clampSplit(0.3, 300, "x"), 0.5);
  assert.equal(clampSplit(0.8, 0, "y"), 0.5);
  assert.equal(clampSplit(0.8, NaN, "x"), 0.5);
  assert.equal(clampSplit(NaN, 1200, "x"), 0.5);
  assert.equal(clampSplit(Infinity, 1200, "x"), 0.5);
  assert.equal(clampSplit(-Infinity, 1200, "y"), 0.5);
  for (let size = 0; size <= 3000; size += 37)
    for (const value of [-1, 0, 0.1, 0.33, 0.5, 0.77, 0.9, 1, 2]) {
      const clamped = clampSplit(value, size, "x");
      assert.ok(clamped >= 0.1 && clamped <= 0.9);
      if (size > 0 && clamped !== 0.5) {
        assert.ok(clamped * size >= 240 - 1e-9);
        assert.ok((1 - clamped) * size >= 240 - 1e-9);
      }
    }
});

test("the widen button returns to the width the sidebar had before", () => {
  const start = { ...defaultWorkspaceLayout(), sidebarWidth: 430 };
  const wide = { ...start, ...toggleSidebarWidth(start) };
  assert.equal(wide.sidebarWidth, 740);
  const dragged = normalizeWorkspaceLayout({ ...wide, sidebarWidth: 900 });
  const narrow = { ...dragged, ...toggleSidebarWidth(dragged) };
  assert.equal(narrow.sidebarWidth, 430);
  assert.equal(toggleSidebarWidth(narrow).sidebarWidth, 900);
  const invalid = normalizeWorkspaceLayout({
    ...start,
    sidebarNarrowWidth: 900,
    sidebarWideWidth: 10,
  });
  assert.equal(invalid.sidebarNarrowWidth, 248);
  assert.equal(invalid.sidebarWideWidth, 740);
});
