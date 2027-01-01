export type SyncChange = {
  key: string;
  name: string;
  action: "added" | "changed" | "removed";
};
export type SyncConflict = {
  key: string;
  name: string;
  here_deleted: boolean;
  there_deleted: boolean;
  theirs: boolean;
};
export type SyncPreview = {
  review_required: boolean;
  missing_local: boolean;
  token: number;
  devices: string[];
  incoming: SyncChange[];
  outgoing: SyncChange[];
  conflicts: SyncConflict[];
};

export const syncInterval = 5 * 60_000;

export function retryDelay(failures: number) {
  return Math.min(syncInterval, 30_000 * 2 ** Math.max(0, failures - 1));
}

export function needsManualPreview(preview: SyncPreview) {
  return (
    preview.missing_local ||
    preview.incoming.length > 0 ||
    preview.outgoing.length > 0 ||
    preview.conflicts.length > 0
  );
}

export function syncSummary(items: SyncChange[]) {
  return (["added", "changed", "removed"] as const)
    .map((action) => [items.filter((c) => c.action === action).length, action])
    .filter(([count]) => count)
    .map(([count, action]) => `${count} ${action}`)
    .join(" · ");
}

export function conflictChoices(conflicts: SyncConflict[]) {
  return conflicts.filter((c) => c.theirs).map((c) => c.key);
}
