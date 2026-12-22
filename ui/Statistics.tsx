import {
  Fragment,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  memoryPair,
  counterRate,
  networkRate,
  STATISTICS_FAILURES_SHOWN,
  statisticsRetryDelay,
} from "./statistics-format";
import type { StatisticsItem, StatisticsSettings } from "./types";
import { createPortal } from "react-dom";
import { invoke } from "@tauri-apps/api/core";
import {
  Server,
  Cpu,
  MemoryStick,
  ArrowUp,
  ArrowDown,
  Clock3,
  HardDrive,
  Gauge,
  Thermometer,
  Activity,
  Layers,
  ArrowLeftRight,
  EthernetPort,
  ListTree,
  Monitor,
  Microchip,
} from "lucide-react";

type Sample = {
  disk_used_bytes: number;
  disk_free_bytes: number;
  temperature: number | null;
  load: number[] | null;
  swap_used: number | null;
  swap_total: number | null;
  processes: number | null;
  io_read: number | null;
  io_write: number | null;
  request_ms: number;
  cpu_total: number;
  cpu_idle: number;
  ram_used_percent: number;
  disk_free_percent: number;
  disk_used_percent: number;
  disk_summary: string;
  ram_used_bytes: number;
  ram_total_bytes: number;
  uptime_seconds: number;
  hostname: string;
  os: string;
  kernel: string;
  interface: string | null;
  rx_bytes: number | null;
  tx_bytes: number | null;
};

function size(bytes: number) {
  return bytes >= 1024 ** 3
    ? `${(bytes / 1024 ** 3).toFixed(2)} GiB`
    : `${(bytes / 1024 ** 2).toFixed(0)} MiB`;
}
function uptime(seconds: number) {
  const days = Math.floor(seconds / 86400),
    hours = Math.floor(seconds / 3600) % 24,
    minutes = Math.floor(seconds / 60) % 60;
  return days
    ? `${days}d ${hours}h`
    : hours
      ? `${hours}h ${minutes}m`
      : `${minutes}m`;
}

type Process = { pid: number; cpu_percent: number; name: string };

/**
 * A native tooltip disappears and reappears whenever its text changes, so the
 * text is frozen while the pointer is over the item.
 */
function Stat({
  className,
  title,
  grow,
  children,
}: {
  className: string;
  title: string;
  /** Never shrink below the widest size reached, so the bar does not jitter. */
  grow?: boolean;
  children: ReactNode;
}) {
  const [frozen, setFrozen] = useState<string | null>(null);
  const element = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const el = element.current;
    if (!grow || !el) return;
    const width = el.getBoundingClientRect().width;
    if (width > (parseFloat(el.style.minWidth) || 0)) {
      el.style.minWidth = `${Math.ceil(width)}px`;
    }
  });
  return (
    <span
      ref={element}
      className={className}
      title={frozen ?? title}
      onMouseEnter={() => setFrozen(title)}
      onMouseLeave={() => setFrozen(null)}
    >
      {children}
    </span>
  );
}

const example: Sample = {
  hostname: "web-01",
  os: "Debian 12",
  kernel: "Linux 6.1",
  interface: "eth0",
  request_ms: 8,
  cpu_idle: 0,
  cpu_total: 0,
  ram_used_percent: 40,
  ram_total_bytes: 8 * 2 ** 30,
  ram_used_bytes: 3.2 * 2 ** 30,
  uptime_seconds: 354000,
  disk_free_percent: 28,
  disk_used_percent: 72,
  disk_free_bytes: 28e9,
  disk_used_bytes: 72e9,
  disk_summary: "Sample disk",
  rx_bytes: 0,
  tx_bytes: 0,
  temperature: 52,
  load: [0.58, 0.42, 0.36],
  swap_used: 256 * 2 ** 20,
  swap_total: 2 ** 30,
  io_read: 0,
  io_write: 0,
  processes: 142,
};

type Props = {
  id: number;
  settings: StatisticsSettings;
  processes?: boolean;
  preview?: boolean;
};
export function Statistics(props: Props) {
  return props.settings.enabled || props.preview ? (
    <StatisticsBar {...props} />
  ) : null;
}

function StatisticsBar({
  id,
  settings,
  preview = false,
  processes = !preview,
}: Props) {
  const { metrics, network_unit: networkUnit, compact, warnings } = settings;
  const intervalMs = settings.interval * 1000;
  const readNetwork =
    metrics.includes("Network") || metrics.includes("Interface");
  const temperature = metrics.includes("Temperature"),
    load = metrics.includes("Load"),
    swap = metrics.includes("Swap"),
    io = metrics.includes("DiskIo"),
    count = metrics.includes("Processes");
  const hostname = useRef<string | null>(null);
  const generation = useRef(0);
  const processCache = useRef<{ at: number; rows: Process[] } | null>(null);
  const processPending = useRef(false);
  const hoverTimer = useRef<ReturnType<typeof setTimeout> | undefined>(
    undefined,
  );
  const [processRows, setProcessRows] = useState<Process[] | null>(null);
  const [processError, setProcessError] = useState("");
  const [tooltip, setTooltip] = useState<{
    left: number;
    bottom: number;
  } | null>(null);
  const hideProcesses = () => {
    clearTimeout(hoverTimer.current);
    setTooltip(null);
  };
  const showProcesses = (element: HTMLElement) => {
    if (!processes) return;
    const rect = element.getBoundingClientRect();
    setTooltip({
      left: Math.max(8, Math.min(rect.left, window.innerWidth - 328)),
      bottom: window.innerHeight - rect.top + 8,
    });
    clearTimeout(hoverTimer.current);
    const cached = processCache.current;
    if (cached && performance.now() - cached.at < 10000) {
      setProcessRows(cached.rows);
      return;
    }
    if (processPending.current) return;
    hoverTimer.current = setTimeout(async () => {
      processPending.current = true;
      setProcessRows(null);
      setProcessError("");
      const incarnation = generation.current;
      try {
        const rows = await invoke<Process[]>("session_processes", { id });
        if (generation.current !== incarnation) return;
        processCache.current = { at: performance.now(), rows };
        setProcessRows(rows);
      } catch (e) {
        if (generation.current === incarnation) setProcessError(String(e));
      } finally {
        if (generation.current === incarnation) processPending.current = false;
      }
    }, 250);
  };
  const [reading, setSample] = useState<Sample | null>(null);
  const [usage, setCpu] = useState<number | null>(null);
  const [error, setError] = useState("");
  const [rates, setNetwork] = useState<{
    rx: number | null;
    tx: number | null;
  }>({ rx: null, tx: null });
  const [samples, setHistory] = useState<number[]>([]);
  const [diskRates, setDiskRates] = useState<[number | null, number | null]>([
    null,
    null,
  ]);
  const sample = preview ? example : reading;
  const cpu = preview ? 24 : usage;
  const history = preview
    ? [
        12, 18, 40, 22, 32, 55, 26, 10, 12, 24, 48, 32, 12, 15, 32, 27, 42, 19,
        24, 60, 22, 44, 31, 24,
      ]
    : samples;
  const network = preview ? { tx: 1200000, rx: 4800000 } : rates;
  const disk = preview ? [2400000, 380000] : diskRates;
  useEffect(() => {
    if (preview) return;
    generation.current++;
    hostname.current = null;
    processCache.current = null;
    processPending.current = false;
    setTooltip(null);
    setProcessRows(null);
    setProcessError("");
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    let previous: Sample | null = null;
    let previousAt = 0;
    let failures = 0;
    const poll = async () => {
      try {
        const next = await invoke<Sample>("session_statistics", {
          id,
          extras: {
            temperature,
            load,
            swap,
            io,
            processes: count,
            network: readNetwork,
          },
        });
        if (!active) return;
        const at = performance.now();
        const total = previous ? next.cpu_total - previous.cpu_total : 0;
        const idle = previous ? next.cpu_idle - previous.cpu_idle : 0;
        const usage =
          total > 0 && idle >= 0 && idle <= total
            ? 100 * (1 - idle / total)
            : null;
        setCpu(usage);
        if (usage !== null) setHistory((h) => [...h.slice(-23), usage]);
        const elapsed = (at - previousAt) / 1000;
        const perSecond = (key: "rx_bytes" | "tx_bytes") =>
          previous?.interface === next.interface
            ? counterRate(previous[key], next[key], elapsed)
            : null;
        setDiskRates([
          counterRate(previous?.io_read, next.io_read, elapsed),
          counterRate(previous?.io_write, next.io_write, elapsed),
        ]);
        setNetwork({ rx: perSecond("rx_bytes"), tx: perSecond("tx_bytes") });
        previousAt = at;
        previous = next;
        hostname.current ??= next.hostname;
        setSample(next);
        setError("");
        failures = 0;
        timer = setTimeout(() => void poll(), intervalMs);
      } catch (e) {
        if (!active) return;
        failures++;
        if (failures >= STATISTICS_FAILURES_SHOWN) {
          setSample(null);
          setError(String(e));
        }
        timer = setTimeout(
          () => void poll(),
          statisticsRetryDelay(failures, intervalMs),
        );
      }
    };
    setSample(null);
    setDiskRates([null, null]);
    setCpu(null);
    setError("");
    setNetwork({ rx: null, tx: null });
    setHistory([]);
    void poll();
    return () => {
      active = false;
      generation.current++;
      clearTimeout(hoverTimer.current);
      clearTimeout(timer);
    };
  }, [
    id,
    intervalMs,
    preview,
    temperature,
    load,
    swap,
    io,
    count,
    readNetwork,
  ]);
  const warning = (index: number, value: number | null) =>
    value != null && warnings[index] != null && value >= warnings[index]!
      ? " stat-warning"
      : "";
  const diskValue =
    sample &&
    {
      UsedPercent: sample.disk_used_percent + "%",
      FreePercent: sample.disk_free_percent.toFixed(0) + "% free",
      UsedSize: (sample.disk_used_bytes / 1e9).toFixed(1) + " GB",
      FreeSize: (sample.disk_free_bytes / 1e9).toFixed(1) + " GB free",
    }[settings.disk];
  const memory =
    sample && memoryPair(sample.ram_used_bytes, sample.ram_total_bytes);
  const percent = sample?.ram_used_percent.toFixed(0) + "%";
  const render = (item: StatisticsItem) => {
    if (!sample) return null;
    switch (item) {
      case "Host":
        return (
          <Stat
            className="stat-host"
            title={`${sample.os}\n${sample.kernel}\nHost: ${sample.hostname}`}
          >
            <Server />
            <strong>{hostname.current ?? sample.hostname}</strong>
          </Stat>
        );
      case "Cpu":
        return (
          <span
            className={"stat-cpu" + warning(0, cpu)}
            tabIndex={preview ? -1 : 0}
            aria-label={
              processes ? "CPU usage; show top five processes" : "CPU usage"
            }
            aria-describedby={tooltip ? `cpu-processes-${id}` : undefined}
            onMouseEnter={(e) => showProcesses(e.currentTarget)}
            onMouseLeave={hideProcesses}
            onFocus={(e) => showProcesses(e.currentTarget)}
            onBlur={hideProcesses}
            onKeyDown={(e) => {
              if (e.key === "Escape") hideProcesses();
            }}
          >
            <Cpu />
            <strong>
              <span className="cpu-value">
                {cpu === null ? "…" : cpu.toFixed(0)}
              </span>
              {cpu === null ? "" : "%"}
            </strong>
            {!compact && (
              <svg
                width="48"
                height="16"
                viewBox="0 0 48 16"
                aria-label="Recent CPU usage"
              >
                <polyline
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.5"
                  points={history
                    .map(
                      (v, i) =>
                        `${48 - (history.length - 1 - i) * 2},${15 - v * 0.14}`,
                    )
                    .join(" ")}
                />
              </svg>
            )}
          </span>
        );
      case "Memory":
        return (
          <Stat
            className={"stat-memory" + warning(1, sample.ram_used_percent)}
            title={`RAM used: ${sample.ram_used_percent.toFixed(0)}% · used / total`}
          >
            <MemoryStick />
            <strong>
              {settings.memory === "Percent"
                ? percent
                : settings.memory === "Both"
                  ? memory + " · " + percent
                  : memory}
            </strong>
          </Stat>
        );
      case "Network":
        return (
          <>
            <Stat
              key={"up" + networkUnit + String(compact)}
              grow
              className="stat-upload"
              title={`Upload · ${sample.interface ?? "No interface"}\nTotal sent: ${sample.tx_bytes === null ? "Unavailable" : size(sample.tx_bytes)} (${sample.tx_bytes ?? "—"} bytes)\nInterface total since its counter reset; includes other connections`}
            >
              <ArrowUp />
              <strong>{networkRate(network.tx, networkUnit)}</strong>
            </Stat>
            <Stat
              key={"down" + networkUnit + String(compact)}
              grow
              className="stat-download"
              title={`Download · ${sample.interface ?? "No interface"}\nTotal received: ${sample.rx_bytes === null ? "Unavailable" : size(sample.rx_bytes)} (${sample.rx_bytes ?? "—"} bytes)\nInterface total since its counter reset; includes other connections`}
            >
              <ArrowDown />
              <strong>{networkRate(network.rx, networkUnit)}</strong>
            </Stat>
          </>
        );
      case "Uptime":
        return (
          <Stat
            className="stat-uptime"
            title={`Uptime: ${Math.floor(sample.uptime_seconds)} seconds`}
          >
            <Clock3 />
            <strong>{uptime(sample.uptime_seconds)}</strong>
          </Stat>
        );
      case "Disk":
        return (
          <Stat
            className={"stat-disk" + warning(2, sample.disk_used_percent)}
            title={`Filesystem\n${sample.disk_summary}`}
          >
            <HardDrive />
            <strong>
              {sample.disk_summary.startsWith("C:") ? "C:" : "/"} {diskValue}
            </strong>
          </Stat>
        );
      case "Latency":
        return (
          <Stat
            className="stat-latency"
            title="SSH request time, including channel setup and server acknowledgement; not ICMP ping"
          >
            <Gauge />
            <strong>{sample.request_ms.toFixed(0)} ms</strong>
          </Stat>
        );
      case "Temperature":
        return (
          <Stat className="stat-temp" title="CPU temperature">
            <Thermometer />
            <strong>
              {sample.temperature == null
                ? "—"
                : sample.temperature.toFixed(1) + " °C"}
            </strong>
          </Stat>
        );
      case "Load":
        return (
          <Stat
            className="stat-load"
            title="Load average · 1, 5 and 15 minutes"
          >
            <Activity />
            <strong>
              {sample.load?.map((v) => v.toFixed(2)).join(" / ") ?? "—"}
            </strong>
          </Stat>
        );
      case "Swap":
        return (
          <Stat className="stat-swap" title="Swap or paging file usage">
            <Layers />
            <strong>
              {sample.swap_used == null || sample.swap_total == null
                ? "—"
                : sample.swap_total === 0
                  ? "Off"
                  : ((100 * sample.swap_used) / sample.swap_total).toFixed(0) +
                    "%"}
            </strong>
          </Stat>
        );
      case "DiskIo":
        return (
          <Stat className="stat-io" title="Disk read / write · all devices">
            <ArrowLeftRight />
            <strong>
              {networkRate(disk[0], "Auto")} / {networkRate(disk[1], "Auto")}
            </strong>
          </Stat>
        );
      case "Interface":
        return (
          <Stat className="stat-interface" title="Network interface">
            <EthernetPort />
            <strong>{sample.interface ?? "—"}</strong>
          </Stat>
        );
      case "Processes":
        return (
          <Stat className="stat-count" title="Processes">
            <ListTree />
            <strong>{sample.processes ?? "—"}</strong>
          </Stat>
        );
      case "Os":
        return (
          <Stat className="stat-os" title={sample.os}>
            <Monitor />
            <strong>{sample.os}</strong>
          </Stat>
        );
      case "Kernel":
        return (
          <Stat className="stat-kernel" title={sample.kernel}>
            <Microchip />
            <strong>{sample.kernel}</strong>
          </Stat>
        );
    }
  };
  return (
    <div
      className={
        (preview ? "stats-preview" : "session-statistics") +
        (compact ? " stats-compact" : "")
      }
      role="group"
      aria-label={preview ? "Sample statistics" : "SSH host statistics"}
    >
      {tooltip &&
        createPortal(
          <div
            className="cpu-process-tooltip"
            role="tooltip"
            id={`cpu-processes-${id}`}
            style={tooltip}
          >
            <strong>Top 5 processes</strong>
            <p>CPU % averaged over each process lifetime</p>
            {processError ? (
              <p>{processError}</p>
            ) : processRows ? (
              <table>
                <thead>
                  <tr>
                    <th>Process</th>
                    <th>PID</th>
                    <th>CPU</th>
                  </tr>
                </thead>
                <tbody>
                  {processRows.map((p) => (
                    <tr key={p.pid}>
                      <td>{p.name}</td>
                      <td>{p.pid}</td>
                      <td>{p.cpu_percent.toFixed(1)}%</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            ) : (
              <p>Reading processes…</p>
            )}
            <p>Fetched on hover · cached for 10 seconds</p>
          </div>,
          document.querySelector(".app") ?? document.body,
        )}
      {error ? (
        <span className="stat-message" role="status">
          Stats unavailable: {error}
        </span>
      ) : sample ? (
        <>
          {metrics.map((item) => (
            <Fragment key={item}>{render(item)}</Fragment>
          ))}
        </>
      ) : (
        <span className="stat-message" role="status">
          Reading host statistics…
        </span>
      )}
    </div>
  );
}
