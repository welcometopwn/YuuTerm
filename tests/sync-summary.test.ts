import { test } from "node:test";
import assert from "node:assert/strict";
import { conflictChoices, syncSummary } from "../ui/sync-summary.ts";

test("sync summary counts each action and omits empty ones", () => {
  const change = (action: "added" | "changed" | "removed") => ({
    key: "k",
    name: "n",
    action,
  });
  assert.equal(syncSummary([]), "");
  assert.equal(
    syncSummary([change("removed"), change("added"), change("added")]),
    "2 added · 1 removed",
  );
});

test("conflict choices start with the versions suggested by the merge", () => {
  const conflict = (key: string, theirs: boolean) => ({
    key,
    name: key,
    here_deleted: theirs,
    there_deleted: false,
    theirs,
  });
  assert.deepEqual(
    conflictChoices([conflict("a", false), conflict("b", true)]),
    ["b"],
  );
});
