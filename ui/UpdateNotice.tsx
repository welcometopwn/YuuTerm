import { invoke } from "@tauri-apps/api/core";
import { useLayoutEffect, useRef, useState } from "react";
import { ShieldCheck, Plus, Wrench, RefreshCw, Minus } from "lucide-react";
import { Modal } from "./Modal";
import { releaseNotes } from "./release-notes";
import { seenKey, skippedKey, type UpdateStatus } from "./update-notice";

export function UpdateNotice({
  status,
  onClose,
  queued,
  setQueued,
  canQuit,
}: {
  status: UpdateStatus & { showCurrent?: boolean };
  onClose: () => void;
  queued: string;
  setQueued: (version: string) => void;
  canQuit: boolean;
}) {
  const [current, setCurrent] = useState(
    !!status.showCurrent || !status.available,
  );
  const [skip, setSkip] = useState(false);
  const allowQuit = useRef(canQuit);
  useLayoutEffect(() => {
    allowQuit.current = canQuit;
    return () => {
      allowQuit.current = false;
    };
  }, [canQuit]);
  const cancelled = useRef(false);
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
    if (!current && !queued && skip) {
      try {
        localStorage.setItem(skippedKey, status.latest);
      } catch {
        setError(
          "Could not save your preference. Uncheck the box to dismiss this update.",
        );
        return;
      }
    }
    onClose();
  }
  async function stage(now: boolean) {
    cancelled.current = false;
    setBusy(true);
    setError("");
    try {
      await invoke("prepare_update", { version: status.latest });
      if (cancelled.current) return;
      setQueued(status.latest);
      if (now && allowQuit.current) {
        setBusy(false);
        await invoke("quit_for_update");
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function cancel() {
    cancelled.current = true;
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
                ? canQuit
                  ? " · Install now closes YuuTerm after verification."
                  : " · Your sessions stay open until you quit."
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
      {!current && !busy && !queued && (
        <label className="check-label">
          <input
            type="checkbox"
            checked={skip}
            onChange={(e) => setSkip(e.target.checked)}
          />
          Don't remind me about this version
        </label>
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
            {canQuit && (
              <button
                className="primary"
                onClick={() =>
                  void invoke("quit_for_update").catch((e) =>
                    setError(String(e)),
                  )
                }
              >
                Quit and install
              </button>
            )}
            <button onClick={() => void cancel()}>Cancel update</button>
            <button className={canQuit ? undefined : "primary"} onClick={close}>
              Keep working
            </button>
          </>
        ) : (
          <>
            {status.installable && (
              <>
                {canQuit && (
                  <button className="primary" onClick={() => void stage(true)}>
                    Install now
                  </button>
                )}
                <button
                  className={canQuit ? undefined : "primary"}
                  onClick={() => void stage(false)}
                >
                  Install on exit
                </button>
              </>
            )}
            <button onClick={close}>Later</button>
          </>
        )}
      </div>
    </Modal>
  );
}
