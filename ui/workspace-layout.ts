import {
  fileColumns,
  defaultColumnWidths,
  columnWidth,
  type ColumnWidths,
  type FileColumn,
  type FileSort,
} from "./file-columns.ts";

export const layoutStorageKey = "yuuterm.workspace-layout.v1";
export type SplitRatios = {
  two: number;
  four: number;
  left: number;
  right: number;
};
export type SplitAxis = "x" | "y";
export const SPLIT_KEYS = ["two", "four", "left", "right"] as const;
export const SPLIT_MIN_FRACTION = 0.1;
export const SPLIT_MAX_FRACTION = 0.9;
export const SPLIT_MIN_COLUMN_WIDTH = 240;
export const SPLIT_MIN_ROW_HEIGHT = 120;
export function defaultSplitRatios(): SplitRatios {
  return { two: 0.5, four: 0.5, left: 0.5, right: 0.5 };
}
export function normalizeSplitRatios(value: unknown): SplitRatios {
  const splits = defaultSplitRatios(),
    raw = record(value);
  for (const key of SPLIT_KEYS) {
    const ratio = raw[key];
    if (typeof ratio === "number" && Number.isFinite(ratio))
      splits[key] = Math.max(
        SPLIT_MIN_FRACTION,
        Math.min(SPLIT_MAX_FRACTION, ratio),
      );
  }
  return splits;
}
export function splitBounds(size: number, axis: SplitAxis): [number, number] {
  if (!Number.isFinite(size) || size <= 0) return [0.5, 0.5];
  const minimum =
    (axis === "x" ? SPLIT_MIN_COLUMN_WIDTH : SPLIT_MIN_ROW_HEIGHT) / size;
  const low = Math.max(SPLIT_MIN_FRACTION, minimum);
  if (low >= 0.5) return [0.5, 0.5];
  return [low, 1 - low];
}
export function clampSplit(
  value: number,
  size: number,
  axis: SplitAxis,
): number {
  const [low, high] = splitBounds(size, axis);
  if (!Number.isFinite(value)) return Math.max(low, Math.min(high, 0.5));
  return Math.max(low, Math.min(high, value));
}
export interface WorkspaceLayout {
  version: 1;
  sidebarWidth: number;
  sidebarNarrowWidth: number;
  sidebarWideWidth: number;
  sidebarOpen: boolean;
  toolsWidth: number;
  columns: FileColumn[];
  widths: ColumnWidths;
  sort: FileSort;
  splits: SplitRatios;
}
export function defaultWorkspaceLayout(): WorkspaceLayout {
  return {
    version: 1,
    sidebarWidth: 248,
    sidebarNarrowWidth: 248,
    sidebarWideWidth: 740,
    sidebarOpen: true,
    toolsWidth: 340,
    columns: fileColumns.map((column) => column.key),
    widths: { ...defaultColumnWidths },
    sort: { column: "name", direction: "asc" },
    splits: defaultSplitRatios(),
  };
}
function record(value: unknown): Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}
function isColumn(value: unknown): value is FileColumn {
  return fileColumns.some((column) => column.key === value);
}
export function normalizeWorkspaceLayout(value: unknown): WorkspaceLayout {
  const defaults = defaultWorkspaceLayout(),
    raw = record(value);
  if (raw.version !== 1) return defaults;
  const widths = record(raw.widths);
  for (const column of fileColumns) {
    const width = widths[column.key];
    if (typeof width === "number" && Number.isFinite(width))
      defaults.widths[column.key] = columnWidth(column.key, width);
  }
  if (typeof raw.sidebarWidth === "number" && Number.isFinite(raw.sidebarWidth))
    defaults.sidebarWidth = Math.max(200, Math.min(3000, raw.sidebarWidth));
  if (
    typeof raw.sidebarNarrowWidth === "number" &&
    raw.sidebarNarrowWidth >= 200 &&
    raw.sidebarNarrowWidth < SIDEBAR_WIDE_FROM
  )
    defaults.sidebarNarrowWidth = raw.sidebarNarrowWidth;
  if (
    typeof raw.sidebarWideWidth === "number" &&
    raw.sidebarWideWidth >= SIDEBAR_WIDE_FROM &&
    raw.sidebarWideWidth <= 3000
  )
    defaults.sidebarWideWidth = raw.sidebarWideWidth;
  if (typeof raw.toolsWidth === "number" && Number.isFinite(raw.toolsWidth))
    defaults.toolsWidth = toolsWidth(raw.toolsWidth);
  if (typeof raw.sidebarOpen === "boolean")
    defaults.sidebarOpen = raw.sidebarOpen;
  if (
    Array.isArray(raw.columns) &&
    raw.columns.length === fileColumns.length &&
    raw.columns.every(isColumn) &&
    new Set(raw.columns).size === fileColumns.length
  )
    defaults.columns = [...raw.columns];
  const sort = record(raw.sort);
  if (
    isColumn(sort.column) &&
    (sort.direction === "asc" || sort.direction === "desc")
  )
    defaults.sort = { column: sort.column, direction: sort.direction };
  defaults.splits = normalizeSplitRatios(raw.splits);
  return defaults;
}
export const SIDEBAR_WIDE_FROM = 500;
export function toggleSidebarWidth(
  layout: WorkspaceLayout,
): Pick<
  WorkspaceLayout,
  "sidebarWidth" | "sidebarNarrowWidth" | "sidebarWideWidth"
> {
  const { sidebarWidth, sidebarNarrowWidth, sidebarWideWidth } = layout;
  return sidebarWidth >= SIDEBAR_WIDE_FROM
    ? {
        sidebarWidth: sidebarNarrowWidth,
        sidebarNarrowWidth,
        sidebarWideWidth: sidebarWidth,
      }
    : {
        sidebarWidth: sidebarWideWidth,
        sidebarNarrowWidth: sidebarWidth,
        sidebarWideWidth,
      };
}
export const TOOLS_MIN_WIDTH = 240;
export const TOOLS_MAX_WIDTH = 1200;
export function toolsWidth(width: number) {
  return Math.round(
    Math.max(TOOLS_MIN_WIDTH, Math.min(TOOLS_MAX_WIDTH, width)),
  );
}
export function readWorkspaceLayout(
  storage: Pick<Storage, "getItem">,
): WorkspaceLayout {
  try {
    const raw = storage.getItem(layoutStorageKey);
    return raw && raw.length <= 4096
      ? normalizeWorkspaceLayout(JSON.parse(raw))
      : defaultWorkspaceLayout();
  } catch {
    return defaultWorkspaceLayout();
  }
}
export function moveFileColumn(
  columns: readonly FileColumn[],
  source: FileColumn,
  target: FileColumn,
): FileColumn[] {
  const from = columns.indexOf(source),
    to = columns.indexOf(target);
  if (from < 0 || to < 0 || from === to) return [...columns];
  const moved = [...columns];
  moved.splice(from, 1);
  moved.splice(to, 0, source);
  return moved;
}
