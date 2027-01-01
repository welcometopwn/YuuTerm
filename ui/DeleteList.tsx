import { X } from "lucide-react";
import { displayName } from "./input-policy";
import { deletions, type DeleteItem, type DeleteView } from "./delete-queue";
import "./transfer-queue.css";

export function DeleteList({
  liveId,
  view,
  onAdmin,
}: {
  liveId: number;
  view: DeleteView;
  onAdmin: (item: DeleteItem) => void;
}) {
  if (!view.items.length) return null;
  const failed = view.items.filter((i) => i.state === "failed");
  const running = view.items.find((i) => i.state === "running");
  return (
    <div className="transfer-queue delete-queue" aria-label="Deletions">
      <ul>
        {view.items.length > failed.length && (
          <li className="transfer-item transfer-running">
            <span className="transfer-name" title={running?.path}>
              {running
                ? `Deleting ${displayName(running.name)}`
                : "Waiting for your answer"}
              {view.total > 1 && ` · ${view.done}/${view.total} deleted`}
            </span>
            <button
              className="icon"
              title="Cancel deleting"
              aria-label="Cancel deleting"
              onClick={() => deletions.cancel(liveId)}
            >
              <X size={12} />
            </button>
            <div className="transfer-bar" role="progressbar">
              <div
                className="transfer-indeterminate"
                style={{ width: "100%" }}
              />
            </div>
          </li>
        )}
        {failed.map((item) => (
          <li key={item.key} className="transfer-item">
            <span className="transfer-name" title={item.path}>
              Not deleted: {displayName(item.name)}
            </span>
            <button
              className="icon"
              title="Remove from list"
              aria-label={`Remove ${displayName(item.name)}`}
              onClick={() => deletions.dismiss(item.key)}
            >
              <X size={12} />
            </button>
            <div className="transfer-error">{item.error}</div>
            {/permission denied/i.test(item.error) && (
              <button className="admin-offer" onClick={() => onAdmin(item)}>
                Delete as administrator
              </button>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}
