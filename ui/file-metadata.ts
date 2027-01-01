/** Use server account names when available, with explicit numeric fallbacks. */
export function fileOwner(
  uid: number | null,
  gid: number | null,
  owner?: string | null,
  group?: string | null,
): string {
  return `${owner ?? uid ?? "—"} / ${group ?? gid ?? "—"}`;
}

export function fileSize(size: number | null): string {
  if (size === null) return "—";
  const units = ["B", "KB", "MB", "GB", "TB", "PB"];
  let value = size;
  let unit = 0;
  while (unit < units.length - 1 && value >= (unit ? 999.95 : 1000)) {
    value /= 1000;
    unit++;
  }
  const digits = unit ? 1 : 0;
  return `${value.toLocaleString(undefined, {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  })} ${units[unit]}`;
}

export function fileModified(mtime: number | null): string {
  if (mtime === null) return "—";
  return new Date(mtime * 1000).toLocaleString(undefined, {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}
