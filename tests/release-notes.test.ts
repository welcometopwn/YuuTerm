import { test } from "node:test";
import assert from "node:assert/strict";
import { releaseNotes } from "../ui/release-notes.ts";

test("release notes keep relevant grouped changes and discard the GitHub footer", () => {
  assert.deepEqual(
    releaseNotes(
      [
        "### Fixed",
        "- **RDP**: [pointer](https://example.org) restored",
        "### Changed",
        "- Updated dependencies: vite 8",
        "- Window layout",
        "### Downloads",
        "- installer.exe",
        "**Full Changelog**: https://example.org",
        "### Added",
        "- footer text",
      ].join("\r\n"),
    ),
    [
      { title: "Fixed", items: ["RDP: pointer restored"] },
      { title: "Changed", items: ["Window layout"] },
    ],
  );
});
test("generated notes omit contributors and PR URLs", () => {
  assert.deepEqual(
    releaseNotes(
      "## What's Changed\n* Fix resizing by @dev in https://github.com/example/pull/42\n> [!NOTE]\n- warning",
    ),
    [{ title: "What's Changed", items: ["Fix resizing"] }],
  );
});
test("no supported changes means no startup dialog", () => {
  assert.deepEqual(
    releaseNotes(
      "### Changed\n- Updated dependencies: vite 8\n> [!NOTE]\n- installer",
    ),
    [],
  );
});
