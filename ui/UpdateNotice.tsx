import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { ShieldCheck, Plus, Wrench, RefreshCw, Minus } from "lucide-react";
import { Modal } from "./Modal";
import { releaseNotes } from "./release-notes";

export interface UpdateStatus {
  current: string;
  latest: string;
  available: boolean;
  installable: boolean;
  notes: string;
  current_notes: string;
}

const seenKey = "yuuterm.changelog.seen";
export function startupNotice(s: UpdateStatus) {
  try {
    if (
      localStorage.getItem(seenKey) !== s.current &&
      releaseNotes(s.current_notes).length
    )
      return { ...s, showCurrent: true };
  } catch {}
  return s.available ? s : null;
}

export function UpdateNotice({
  status,
  onClose,
  onNever,
  queued,
  setQueued,
  canQuit,
}: {
  status: UpdateStatus & { showCurrent?: boolean };
  onClose: () => void;
  onNever?: () => void;
  queued: string;
  setQueued: (version: string) => void;
  canQuit: boolean;
}) {
  const [current, setCurrent] = useState(
    !!status.showCurrent || !status.available,
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const groups = releaseNotes(current ? status.current_notes : status.notes);
  function close() {
    if (current) {
      try {
        localStorage.setItem(seenKey, status.current);
      } catch {}
      if (status.available) {
        setCurrent(false);
        return;
      }
    }
    onClose();
  }
  async function stage() {
    setBusy(true);
    setError("");
    try {
      await invoke("prepare_update", { version: status.latest });
      setQueued(status.latest);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function cancel() {
    try {
      await invoke("cancel_update");
      setQueued("");
      onClose();
    } catch (e) {
      setError(String(e));
    }
  }
  return (
    <Modal
      className="release-dialog"
      title={
        current
          ? "What’s new in YuuTerm " + status.current
          : queued
            ? "Update ready"
            : "YuuTerm " + status.latest + " is available"
      }
      onClose={busy ? undefined : close}
    >
      {!current && (
        <p className="hint">
          {queued
            ? "Version " +
              queued +
              " verified. It will install when you quit YuuTerm."
            : "Current version " +
              status.current +
              (status.installable
                ? " · Your sessions stay open until you quit."
                : " · Download this release from GitHub.")}
        </p>
      )}
      {groups.length > 0 && (
        <div className="release-notes" tabIndex={0} key={String(current)}>
          {groups.map(({ title, items }, i) => {
            const kind = title.toLowerCase();
            const Icon =
              (
                {
                  security: ShieldCheck,
                  added: Plus,
                  fixed: Wrench,
                  removed: Minus,
                } as Record<string, typeof Plus>
              )[kind] ?? RefreshCw;
            return (
              <section key={i} data-kind={kind}>
                <h3>
                  <Icon size={15} />
                  {title}
                </h3>
                <ul>
                  {items.map((text, j) => (
                    <li key={j}>{text}</li>
                  ))}
                </ul>
              </section>
            );
          })}
        </div>
      )}
      {error && <p role="alert">{error}</p>}
      {busy && <p role="status">Downloading and verifying the installer…</p>}
      <div className="dialog-actions">
        {!busy && (
          <button
            className="link-button"
            onClick={() =>
              void invoke("open_release_page").catch((e) => setError(String(e)))
            }
          >
            GitHub releases
          </button>
        )}
        {current ? (
          <button className="primary" onClick={close}>
            {status.available ? "View update" : "Got it"}
          </button>
        ) : busy ? (
          <button onClick={() => void cancel()}>Cancel download</button>
        ) : queued ? (
          <>
            <button onClick={() => void cancel()}>Cancel update</button>
            {canQuit && (
              <button
                onClick={() =>
                  void invoke("quit_for_update").catch((e) =>
                    setError(String(e)),
                  )
                }
              >
                Quit and install
              </button>
            )}
            <button className="primary" onClick={close}>
              Keep working
            </button>
          </>
        ) : (
          <>
            {onNever && <button onClick={onNever}>Stop checking</button>}
            <button onClick={close}>Later</button>
            {status.installable && (
              <button className="primary" onClick={() => void stage()}>
                Install on exit
              </button>
            )}
          </>
        )}
      </div>
    </Modal>
  );
}
