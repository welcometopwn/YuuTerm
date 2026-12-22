import {
  statisticsItems,
  type Profile,
  type StatisticsItem,
  type StatisticsSettings,
} from "./types.ts";

export function memoryPair(
  used: number,
  total: number,
  locale?: string,
): string {
  const gib = total >= 1024 ** 3;
  const unit = gib ? 1024 ** 3 : 1024 ** 2;
  const label = gib ? "GiB" : "MiB";
  const format = new Intl.NumberFormat(locale, {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
    useGrouping: false,
  });
  return `${format.format(used / unit)} ${label} / ${format.format(total / unit)} ${label}`;
}

export function networkRate(
  bytes: number | null,
  unit: StatisticsSettings["network_unit"],
): string {
  if (bytes === null) return "—";
  switch (unit) {
    case "Auto":
      if (bytes < 1000) return Math.round(bytes) + " B/s";
      if (bytes >= 1e9) return (bytes / 1e9).toFixed(2) + " GB/s";
      return networkRate(bytes, bytes < 1e6 ? "Kilobytes" : "Megabytes");
    case "Megabytes":
      return `${(bytes / 1_000_000).toFixed(2)} MB/s`;
    case "Kilobytes":
      return `${(bytes / 1_000).toFixed(1)} kB/s`;
    case "Megabits":
      return `${((bytes * 8) / 1_000_000).toFixed(2)} Mbit/s`;
  }
}

export function statisticsEnabled(
  override: boolean | null,
  global: boolean,
): boolean {
  return override ?? global;
}

export const STATISTICS_FAILURES_SHOWN = 3;
const STATISTICS_RETRY_MAX_MS = 30_000;

export function statisticsRetryDelay(
  failures: number,
  intervalMs: number,
): number {
  const exponent = Math.min(Math.max(failures - 1, 0), 10);
  return Math.min(intervalMs * 2 ** exponent, STATISTICS_RETRY_MAX_MS);
}

export const presets: Record<string, StatisticsItem[]> = {
  Minimal: ["Cpu", "Memory", "Latency"],
  Standard: ["Host", "Cpu", "Memory", "Network", "Uptime", "Disk", "Latency"],
  Detailed: statisticsItems.map(([item]) => item),
};
export const defaultStatistics: StatisticsSettings = {
  enabled: true,
  metrics: presets.Standard,
  interval: 1,
  compact: false,
  memory: "Pair",
  disk: "UsedPercent",
  network_unit: "Megabytes",
  warnings: [90, 90, 90],
};
type Overrides = Pick<
  Profile,
  "statistics_enabled" | "statistics_hidden" | "statistics_custom"
>;
export function sessionStatistics(
  global: StatisticsSettings,
  profile: Overrides,
): StatisticsSettings {
  const hidden = profile.statistics_hidden;
  const settings =
    (profile.statistics_enabled === true
      ? profile.statistics_custom
      : undefined) ??
    (hidden?.length
      ? {
          ...global,
          metrics: presets.Standard.filter((m) => !hidden.includes(m)),
        }
      : global);
  return {
    ...settings,
    enabled:
      statisticsEnabled(profile.statistics_enabled, global.enabled) &&
      settings.metrics.length > 0,
  };
}
export function moveMetric(
  metrics: StatisticsItem[],
  from: number,
  to: number,
) {
  if (
    from < 0 ||
    to < 0 ||
    from >= metrics.length ||
    to >= metrics.length ||
    from === to
  )
    return metrics;
  const next = metrics.slice();
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}
export function counterRate(
  previous: number | null | undefined,
  current: number | null,
  seconds: number,
) {
  return previous != null &&
    current != null &&
    current >= previous &&
    seconds > 0
    ? (current - previous) / seconds
    : null;
}
