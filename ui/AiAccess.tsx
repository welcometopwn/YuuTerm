import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Copy } from "lucide-react";
import { Modal } from "./Modal";
import { Toggle } from "./SettingsControls";
import {
  aiTools,
  type AiApproval as Approval,
  type AiShare,
  type AiPermissions,
} from "./ai-access";
import "./ai-access.css";

export function AiApproval({
  approval,
  session,
  waiting,
  onError,
}: {
  approval: Approval;
  session: string;
  waiting: number;
  onError: (e: unknown) => void;
}) {
  const [always, setAlways] = useState(false);
  const [sent, setSent] = useState(false);
  const decide = (allow: boolean) => {
    if (sent) return;
    setSent(true);
    invoke("ai_decide", {
      request: approval.request,
      allow,
      always: allow && always,
    }).catch(onError);
  };
  return (
    <Modal
      title="Allow this command?"
      className="ai-dialog"
      onClose={() => decide(false)}
    >
      <p>
        <strong>{approval.client}</strong> wants to run this on{" "}
        <strong>{session}</strong>:
      </p>
      <pre className="ai-command">{approval.command}</pre>
      <label className="check-label">
        <input
          type="checkbox"
          checked={always}
          onChange={(e) => setAlways(e.target.checked)}
        />
        Allow all commands in this session until I stop sharing it
      </label>
      {always && (
        <p className="warning">
          Commands then run without asking, including ones that delete data.
        </p>
      )}
      <div className="dialog-actions">
        {waiting > 0 && <small>{waiting} more waiting</small>}
        <button
          className="primary"
          disabled={sent}
          onClick={() => decide(true)}
        >
          Allow
        </button>
        <button
          data-initial-focus
          disabled={sent}
          onClick={() => decide(false)}
        >
          Deny
        </button>
      </div>
    </Modal>
  );
}

export function AiSession({
  id,
  session,
  share,
  onClose,
  onError,
}: {
  id: number;
  session: string;
  share?: AiShare;
  onClose: () => void;
  onError: (e: unknown) => void;
}) {
  const [rights, setRights] = useState<AiPermissions>(
    share?.permissions ?? {
      terminal: true,
      files: true,
      statistics: true,
      commands: "ask",
    },
  );
  const [busy, setBusy] = useState(false);
  const save = (permissions: AiPermissions | null) => {
    setBusy(true);
    invoke("ai_share", { id, permissions, editing: !!share })
      .then(onClose)
      .catch((e) => {
        setBusy(false);
        onError(e);
      });
  };
  const enabled =
    rights.terminal ||
    rights.files ||
    rights.statistics ||
    rights.commands !== "off";
  const changed =
    !share ||
    (Object.keys(rights) as (keyof AiPermissions)[]).some(
      (key) => rights[key] !== share.permissions[key],
    );
  return (
    <Modal
      title="AI access"
      heading={`AI access · ${session}`}
      className="ai-dialog"
      onClose={onClose}
    >
      <p>
        These permissions apply to all connected AI tools until you stop sharing
        or disconnect.
      </p>
      <div className="ai-permissions">
        {(
          [
            ["terminal", "Read terminal history"],
            ["files", "Browse folders and read files"],
            ["statistics", "Read system statistics"],
          ] as const
        ).map(([key, label]) => (
          <label key={key} className="check-label">
            <input
              type="checkbox"
              name={key}
              checked={rights[key]}
              onChange={(e) =>
                setRights({ ...rights, [key]: e.target.checked })
              }
            />
            {label}
          </label>
        ))}
        <label className="ai-command-mode">
          Run commands
          <select
            value={rights.commands}
            onChange={(e) =>
              setRights({
                ...rights,
                commands: e.target.value as AiPermissions["commands"],
              })
            }
          >
            <option value="off">Off</option>
            <option value="ask">Ask every time</option>
            <option value="bypass">Bypass mode · No prompts</option>
          </select>
        </label>
      </div>
      {rights.commands === "bypass" && (
        <p className="warning ai-always">
          Bypass mode lets any connected tool run commands without asking,
          including commands that delete data.
        </p>
      )}
      <p className="ai-note">
        {rights.commands !== "off" &&
          "Commands can read and change files even when file access is off. "}
        AI providers may receive sensitive data, including passwords and keys.
      </p>
      {share && changed && (
        <p>
          Saving cancels pending requests. Remote commands may still finish.
        </p>
      )}
      {!enabled && <p className="warning">Choose at least one permission.</p>}
      {share &&
        (share.activity.length ? (
          <ol className="ai-activity" aria-label="AI activity">
            {share.activity.map((entry) => (
              <li key={entry.id}>
                <span>
                  {new Date(entry.at).toLocaleTimeString()} · {entry.client} ·{" "}
                  {entry.action}
                </span>
                {entry.detail && <code>{entry.detail}</code>}
                <small>{entry.result}</small>
              </li>
            ))}
          </ol>
        ) : (
          <p className="ai-empty">No AI tool has used this session yet.</p>
        ))}
      <div className="dialog-actions">
        {share && (
          <button className="danger" disabled={busy} onClick={() => save(null)}>
            Stop sharing
          </button>
        )}
        {changed && (
          <button
            className="primary"
            disabled={!enabled || busy}
            onClick={() => save(rights)}
          >
            {share ? "Save permissions" : "Share session"}
          </button>
        )}
        <button data-initial-focus onClick={onClose}>
          {share && !changed ? "Close" : "Cancel"}
        </button>
      </div>
    </Modal>
  );
}

export function AiSettings({
  value,
  onChange,
}: {
  value: boolean;
  onChange: (enabled: boolean) => void;
}) {
  const [helper, setHelper] = useState("");
  const [toolId, setToolId] = useState(aiTools[0].id);
  const [copied, setCopied] = useState("");
  useEffect(() => {
    invoke<string>("ai_helper")
      .then(setHelper)
      .catch((e) => setCopied(String(e)));
  }, []);
  const tool = aiTools.find((t) => t.id === toolId) ?? aiTools[0];
  const setup = tool.setup(helper);
  return (
    <>
      <h3>AI tools</h3>
      <Toggle
        label="Allow AI tools to connect"
        name="Allow AI tools to connect mcp claude codex"
        hint="Works with any tool on this computer that supports MCP. You still choose each SSH session."
        value={value}
        onChange={onChange}
      />
      {value && (
        <div className="ai-setup">
          <h3>Set up your tool</h3>
          <label className="preference-row" data-setting="AI tool">
            <span>
              Tool
              <small>{tool.hint}</small>
            </span>
            <select
              aria-label="AI tool"
              value={toolId}
              onChange={(e) => {
                setToolId(e.target.value);
                setCopied("");
              }}
            >
              {aiTools.map((t) => (
                <option key={t.id} value={t.id}>
                  {t.name}
                </option>
              ))}
            </select>
          </label>
          <pre>{setup}</pre>
          <button
            type="button"
            onClick={() =>
              void navigator.clipboard
                .writeText(setup)
                .then(() => setCopied("Copied"))
                .catch((e) => setCopied(String(e)))
            }
          >
            <Copy size={14} /> Copy
          </button>{" "}
          <span role="status">{copied}</span>
          <p>
            Save the settings and set up the tool. Then connect to a server and
            select the AI button above its terminal.
          </p>
        </div>
      )}
    </>
  );
}
