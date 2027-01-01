import { test } from "node:test";
import assert from "node:assert/strict";
import { fileSize, fileOwner } from "../ui/file-metadata.ts";
test("remote names take precedence; unmapped IDs and absent fields remain explicit", () => {
  assert.equal(fileOwner(0, 0, "root", "root"), "root / root");
  assert.equal(fileOwner(0, 0), "0 / 0");
  assert.equal(fileOwner(123, 456, "alice"), "alice / 456");
  assert.equal(fileOwner(null, null), "— / —");
});

test("file sizes pick the unit that fits", () => {
  assert.match(fileSize(10_300), /^10\D3 KB$/);
  assert.match(fileSize(1_250_000_000), /^1\D3 GB$/);
  assert.match(fileSize(2_400_000), /^2\D4 MB$/);
  assert.match(fileSize(999_960), /^1\D0 MB$/);
  assert.equal(fileSize(999), "999 B");
  assert.equal(fileSize(0), "0 B");
  assert.equal(fileSize(null), "—");
});
