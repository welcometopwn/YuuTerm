import assert from "node:assert/strict";
import test from "node:test";
import { aiTools, terminalTail } from "../ui/ai-access.ts";

const buffer = (rows: [string, boolean?][]) => ({
  length: rows.length,
  getLine: (i: number) =>
    rows[i] && {
      isWrapped: rows[i][1] ?? false,
      translateToString: (trim?: boolean) =>
        trim ? rows[i][0].trimEnd() : rows[i][0],
    },
});

test("the terminal tail joins wrapped rows and skips the empty end", () => {
  const screen = buffer([
    ["first  "],
    ["long "],
    ["line ", true],
    [""],
    ["$ "],
    [""],
    ["  "],
  ]);
  assert.equal(terminalTail(screen, 10), "first\nlong line\n\n$");
  assert.equal(terminalTail(screen, 3), "long line\n\n$");
  assert.equal(terminalTail(buffer([]), 10), "");
  assert.equal(
    terminalTail(buffer([["cut off", true], ["end"]]), 5),
    "cut off\nend",
  );
});

test("setup texts name the helper exactly once and stay valid", () => {
  const helper = "C:\\Users\\A B\\YuuTerm\\mcp\\yuuterm-mcp.exe";
  assert.equal(new Set(aiTools.map((t) => t.id)).size, aiTools.length);
  for (const tool of aiTools) {
    const text = tool.setup(helper);
    if (text.startsWith("{"))
      assert.ok(JSON.stringify(JSON.parse(text)).includes("yuuterm-mcp.exe"));
    else assert.ok(text.endsWith(`-- "${helper}"`));
  }
});
