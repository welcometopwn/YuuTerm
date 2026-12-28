import { test } from "node:test";
import assert from "node:assert/strict";
import { fileKilobytes, fileOwner } from "../ui/file-metadata.ts";
test("remote names take precedence; unmapped IDs and absent fields remain explicit", () => {
  assert.equal(fileOwner(0, 0, "root", "root"), "root / root");
  assert.equal(fileOwner(0, 0), "0 / 0");
  assert.equal(fileOwner(123, 456, "alice"), "alice / 456");
  assert.equal(fileOwner(null, null), "— / —");
});

test("file sizes always show two decimals", () => {
  assert.match(fileKilobytes(10_300), /^10\D30$/);
  assert.match(fileKilobytes(10_030), /^10\D03$/);
  assert.match(fileKilobytes(0), /^0\D00$/);
  assert.equal(fileKilobytes(null), "—");
});
