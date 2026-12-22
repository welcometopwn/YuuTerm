import { useState } from "react";
import {
  GripVertical,
  Plus,
  X,
  RotateCcw,
  ChartNoAxesCombined,
  CircleOff,
} from "lucide-react";
import { Statistics } from "./Statistics";
import {
  defaultStatistics,
  moveMetric,
  presets,
  sessionStatistics,
} from "./statistics-format";
import {
  statisticsItems,
  type Profile,
  type StatisticsSettings,
  type StatisticsItem,
} from "./types";
import "./statistics-editor.css";

const labels = Object.fromEntries(statisticsItems);
type Props = { global: StatisticsSettings } & (
  | { profile: Profile; change: (patch: Partial<Profile>) => void }
  | { profile?: undefined; change: (value: StatisticsSettings) => void }
);

export function StatisticsEditor(props: Props) {
  const { global, profile } = props;
  const [drag, setDrag] = useState<{ from: number; to: number } | null>(null);
  const legacy = !!profile?.statistics_hidden?.length;
  const mode =
    profile?.statistics_enabled === false
      ? "Off"
      : profile?.statistics_enabled || legacy
        ? "Custom"
        : "Global";
  const inherited = !!profile && mode === "Global";
  const settings = profile ? sessionStatistics(global, profile) : global;
  const { metrics } = settings;
  const patch = (changes: Partial<StatisticsSettings>) => {
    const next = { ...settings, ...changes };
    if (!next.metrics.length) next.metrics = global.metrics;
    if (props.profile)
      props.change({
        statistics_enabled: true,
        statistics_hidden: [],
        statistics_custom: { ...next, enabled: true },
      });
    else props.change(next);
  };
  const preset =
    Object.keys(presets).find((k) => presets[k].join() === metrics.join()) ??
    "Custom";
  const move = (from: number, to: number) =>
    patch({ metrics: moveMetric(metrics, from, to) });
  const options = (
    key: "network_unit" | "disk" | "memory",
    title: string,
    choices: Record<string, string>,
  ) => (
    <label data-setting={title}>
      {title}
      <select
        aria-label={title}
        disabled={inherited}
        value={settings[key]}
        onChange={(e) => patch({ [key]: e.target.value })}
      >
        {Object.entries(choices).map(([v, name]) => (
          <option key={v} value={v}>
            {name}
          </option>
        ))}
      </select>
    </label>
  );
  const target = (x: number, y: number) =>
    Number(
      document
        .elementFromPoint(x, y)
        ?.closest<HTMLElement>("[data-metric-index]")?.dataset.metricIndex ??
        -1,
    );
  return (
    <div className="stats-editor">
      <div className="stats-heading">
        <div>
          <strong>Host statistics</strong>
          <small>
            {!profile
              ? "Default for SSH sessions"
              : mode === "Global"
                ? "Using global settings · " + (global.enabled ? "On" : "Off")
                : mode === "Off"
                  ? "Disabled for this session"
                  : legacy && profile.statistics_enabled === null
                    ? "Custom metrics · visibility follows global settings"
                    : "Only for this SSH session"}
          </small>
        </div>
        {props.profile ? (
          <div role="group" aria-label="Statistics mode" className="stats-mode">
            {(["Global", "Custom", "Off"] as const).map((m) => (
              <button
                key={m}
                aria-pressed={mode === m}
                onClick={() => {
                  if (m === "Global")
                    props.change({
                      statistics_enabled: null,
                      statistics_hidden: [],
                    });
                  else if (m === "Off")
                    props.change({ statistics_enabled: false });
                  else if (profile?.statistics_custom)
                    props.change({ statistics_enabled: true });
                  else patch({});
                }}
              >
                {m}
              </button>
            ))}
          </div>
        ) : (
          <label data-setting="Show host statistics">
            <input
              type="checkbox"
              role="switch"
              aria-label="Show host statistics by default"
              checked={settings.enabled}
              onChange={(e) => patch({ enabled: e.target.checked })}
            />
          </label>
        )}
      </div>
      {profile && mode === "Off" ? (
        <div className="stats-off">
          <CircleOff size={22} />
          This session will not request host statistics.
        </div>
      ) : (
        <>
          <div className="stats-example">
            <div>
              <ChartNoAxesCombined size={15} /> Live preview{" "}
              <small>Sample data</small>
            </div>
            <Statistics id={0} preview settings={settings} />
          </div>
          <div className="stats-heading">
            <strong>
              Visible metrics{" "}
              <small>
                {metrics.length} of {statisticsItems.length}
              </small>
            </strong>
            <select
              aria-label="Metric preset"
              disabled={inherited}
              value={preset}
              onChange={(e) => patch({ metrics: presets[e.target.value] })}
            >
              {Object.keys(presets).map((k) => (
                <option key={k}>{k}</option>
              ))}
              {preset === "Custom" && <option disabled>Custom</option>}
            </select>
          </div>
          <div className="stats-list">
            {metrics.map((item, i) => (
              <div
                key={item}
                data-metric-index={i}
                data-target={drag?.to === i}
                data-moving={drag?.from === i}
              >
                {inherited ? (
                  <span className="stats-ordinal">{i + 1}</span>
                ) : (
                  <button
                    className="stats-grip"
                    title="Drag to reorder or use arrow keys"
                    aria-label={"Move " + labels[item]}
                    onPointerDown={(e) => {
                      if (e.button !== 0) return;
                      e.currentTarget.setPointerCapture(e.pointerId);
                      setDrag({ from: i, to: i });
                    }}
                    onPointerMove={(e) => {
                      if (e.currentTarget.hasPointerCapture(e.pointerId))
                        setDrag({ from: i, to: target(e.clientX, e.clientY) });
                    }}
                    onLostPointerCapture={() => setDrag(null)}
                    onPointerUp={(e) => {
                      if (e.currentTarget.hasPointerCapture(e.pointerId))
                        move(i, target(e.clientX, e.clientY));
                      setDrag(null);
                    }}
                    onKeyDown={(e) => {
                      const columns = getComputedStyle(
                        e.currentTarget.parentElement!.parentElement!,
                      ).gridTemplateColumns.split(" ").length;
                      const delta: Record<string, number> = {
                        ArrowLeft: -1,
                        ArrowRight: 1,
                        ArrowUp: -columns,
                        ArrowDown: columns,
                      };
                      if (delta[e.key]) {
                        e.preventDefault();
                        move(i, i + delta[e.key]);
                      }
                    }}
                  >
                    <GripVertical size={15} />
                  </button>
                )}
                <span>{labels[item]}</span>
                {!inherited && (
                  <button
                    disabled={metrics.length === 1}
                    title={"Hide " + labels[item]}
                    aria-label={"Hide " + labels[item]}
                    onClick={() =>
                      patch({ metrics: metrics.filter((m) => m !== item) })
                    }
                  >
                    <X size={14} />
                  </button>
                )}
              </div>
            ))}
          </div>
          {!inherited && metrics.length < statisticsItems.length && (
            <div className="stats-available">
              {statisticsItems
                .filter(([m]) => !metrics.includes(m))
                .map(([m, name]) => (
                  <button
                    key={m}
                    onClick={() => patch({ metrics: [...metrics, m] })}
                    aria-label={"Show " + name}
                  >
                    <Plus size={13} />
                    {name}
                  </button>
                ))}
            </div>
          )}
          <div className="stats-options">
            <label data-setting="Refresh interval">
              Refresh interval
              <select
                disabled={inherited}
                value={settings.interval}
                onChange={(e) => patch({ interval: Number(e.target.value) })}
              >
                {[1, 3, 5, 10, 30].map((n) => (
                  <option key={n} value={n}>
                    {n} s
                  </option>
                ))}
              </select>
            </label>
            {options("network_unit", "Network rate unit", {
              Auto: "Auto",
              Megabytes: "MB/s",
              Kilobytes: "kB/s",
              Megabits: "Mbit/s",
            })}
            {options("memory", "RAM display", {
              Pair: "Used / total",
              Percent: "Percent",
              Both: "Both",
            })}
            {options("disk", "Disk display", {
              UsedPercent: "Used (%)",
              FreePercent: "Free (%)",
              UsedSize: "Used (GB)",
              FreeSize: "Free (GB)",
            })}
          </div>
          <div className="stats-heading">
            <label data-setting="Compact mode">
              Compact mode
              <input
                type="checkbox"
                role="switch"
                disabled={inherited}
                checked={settings.compact}
                onChange={(e) => patch({ compact: e.target.checked })}
              />
            </label>
            {!inherited && (
              <button
                className="stats-reset"
                onClick={() => patch(profile ? global : defaultStatistics)}
              >
                <RotateCcw size={13} />
                {profile ? "Copy global settings" : "Reset to defaults"}
              </button>
            )}
          </div>
          <details className="stats-warnings">
            <summary>
              Usage warnings{" "}
              <small>
                {settings.warnings
                  .map(
                    (n, i) =>
                      ["CPU", "RAM", "Disk"][i] +
                      " " +
                      (n == null ? "off" : n + "%"),
                  )
                  .join(" · ")}
              </small>
            </summary>
            {(["Cpu", "Memory", "Disk"] as StatisticsItem[]).map((m, i) => {
              const n = settings.warnings[i];
              const update = (v: number | null) =>
                patch({
                  warnings: settings.warnings.map((old, j) =>
                    j === i ? v : old,
                  ),
                });
              return (
                <label key={m} data-setting={labels[m] + " warning"}>
                  {labels[m]}
                  <input
                    type="range"
                    min="1"
                    max="100"
                    disabled={inherited || n == null}
                    value={n ?? 90}
                    aria-label={labels[m] + " warning threshold"}
                    onChange={(e) => update(Number(e.target.value))}
                  />
                  <output>{n == null ? "Off" : n + "%"}</output>
                  <input
                    type="checkbox"
                    role="switch"
                    aria-label={labels[m] + " warning"}
                    disabled={inherited}
                    checked={n != null}
                    onChange={(e) => update(e.target.checked ? 90 : null)}
                  />
                </label>
              );
            })}
          </details>
          <small>
            Unavailable values show —. Temperature and load require a supported
            Linux host.
          </small>
        </>
      )}
    </div>
  );
}
