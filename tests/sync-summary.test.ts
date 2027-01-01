import { test } from "node:test";
import assert from "node:assert/strict";
import {
  conflictChoices,
  needsManualPreview,
  retryDelay,
  syncSummary,
} from "../ui/sync-summary.ts";

test("retry delays back off to the normal polling interval", () => {
  assert.deepEqual(
    [1, 2, 3, 4, 5, 100].map(retryDelay),
    [30_000, 60_000, 120_000, 240_000, 300_000, 300_000],
  );
});

test("a missing device file requires manual review even with no record changes", () => {
  const preview = {
    incoming: [],
    outgoing: [],
    conflicts: [],
    devices: ["peer"],
    missing_local: false,
    token: 1,
    review_required: false,
  };
  assert.equal(needsManualPreview(preview), false);
  assert.equal(needsManualPreview({ ...preview, missing_local: true }), true);
});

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
