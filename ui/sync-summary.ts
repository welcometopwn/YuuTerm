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
  token: number;
  devices: string[];
  incoming: SyncChange[];
  outgoing: SyncChange[];
  conflicts: SyncConflict[];
};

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
