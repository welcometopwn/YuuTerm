import { useSyncExternalStore } from "react";
import { RotateCw, X } from "lucide-react";
import { formatBytes, transfers, type TransferItem } from "./transfer-queue";
import "./transfer-queue.css";

const labels: Record<TransferItem["state"], string> = {
  queued: "Queued",
  running: "",
  done: "Done",
  failed: "Failed",
  cancelled: "Cancelled",
};

function detail(item: TransferItem): string {
  if (item.state === "running") {
    const amount = item.total
      ? `${formatBytes(item.bytes)} / ${formatBytes(item.total)}`
      : formatBytes(item.bytes);
    return item.speed > 0 ? `${amount} · ${formatBytes(item.speed)}/s` : amount;
  }
  if (item.state === "done")
    return `${formatBytes(item.bytes)}${item.speed > 0 ? " · " + formatBytes(item.speed) + "/s" : ""}${item.skipped ? ` · ${item.skipped} symlinks/special files skipped` : ""}`;
  return labels[item.state];
}

export function TransferList({ liveId }: { liveId: number }) {
  const items = useSyncExternalStore(transfers.subscribe, () =>
    transfers.forLive(liveId),
  );
  if (!items.length) return null;
  const active = items.some(
    (i) => i.state === "queued" || i.state === "running",
  );
  return (
    <div className="transfer-queue" aria-label="Transfers">
      <div className="transfer-queue-head">
        <span>
          Transfers · {items.filter((i) => i.state === "done").length}/
          {items.length}
        </span>
        {active && (
          <button onClick={() => transfers.cancelAll(liveId)}>
            Cancel all
          </button>
        )}
        {items.some((i) => i.state === "done") && (
          <button onClick={() => transfers.clearFinished(liveId)}>
            Clear done
          </button>
        )}
      </div>
      <ul>
        {items.map((item) => {
          const percent =
            item.state === "done"
              ? 100
              : item.total
                ? Math.min(100, (item.bytes / item.total) * 100)
                : null;
          return (
            <li
              key={item.key}
              className={`transfer-item transfer-${item.state}`}
              title={item.error || undefined}
            >
              <span className="transfer-name">
                {item.job.kind === "upload" ? "↑" : "↓"} {item.name}
              </span>
              <span className="transfer-detail">{detail(item)}</span>
              {(item.state === "failed" || item.state === "cancelled") && (
                <button
                  className="icon"
                  title="Retry transfer"
                  aria-label={`Retry ${item.name}`}
                  onClick={() => transfers.retry(item.key)}
                >
                  <RotateCw size={12} />
                </button>
              )}
              <button
                className="icon"
                title={
                  item.state === "running" || item.state === "queued"
                    ? "Cancel transfer"
                    : "Remove from list"
                }
                aria-label={`${item.state === "running" || item.state === "queued" ? "Cancel" : "Remove"} ${item.name}`}
                onClick={() =>
                  item.state === "running" || item.state === "queued"
                    ? transfers.cancel(item.key)
                    : transfers.remove(item.key)
                }
              >
                <X size={12} />
              </button>
              <div
                className="transfer-bar"
                role="progressbar"
                aria-label={item.name}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={percent ?? undefined}
              >
                <div
                  className={percent === null ? "transfer-indeterminate" : ""}
                  style={{ width: `${percent ?? 100}%` }}
                />
              </div>
              {item.state === "failed" && (
                <div className="transfer-error">{item.error}</div>
              )}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
