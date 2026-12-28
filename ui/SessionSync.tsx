import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Modal } from "./Modal";
import { radioNavigation } from "./radio-navigation";
import {
  conflictChoices,
  syncSummary,
  type SyncChange,
  type SyncPreview,
} from "./sync-summary";
import type { Preferences } from "./types";

type Status = { folder: string; webdav: boolean; last_sync: number | null };

function Changes({ title, items }: { title: string; items: SyncChange[] }) {
  if (!items.length) return null;
  return (
    <section className="sync-changes" aria-label={title}>
      <h3>
        {title} <small>{syncSummary(items)}</small>
      </h3>
      <ul>
        {items.map((c, i) => (
          <li key={i} data-action={c.action}>
            <span>{c.name}</span>
            <small>{c.action}</small>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function SessionSync({
  onApplied,
  onClose,
}: {
  onApplied: (p: Preferences) => void;
  onClose: () => void;
}) {
  const [status, setStatus] = useState<Status | null>();
  const [preview, setPreview] = useState<SyncPreview | null>(null);
  const [theirs, setTheirs] = useState<string[]>([]);
  const [webdav, setWebdav] = useState(false);
  const [address, setAddress] = useState("");
  const [stopping, setStopping] = useState(false);
  const [done, setDone] = useState("");
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);
  const working = useRef(false);
  const run = async (action: () => Promise<void>) => {
    if (working.current) return;
    working.current = true;
    setBusy(true);
    setProblem("");
    setDone("");
    try {
      await action();
    } catch (e) {
      setProblem(String(e));
    } finally {
      working.current = false;
      setBusy(false);
    }
  };
  useEffect(() => {
    void run(async () => setStatus(await invoke<Status | null>("sync_status")));
  }, []);
  const apply = async (token: number, choices: string[]) => {
    setPreview(null);
    const result = await invoke<{ prefs: Preferences; status: Status }>(
      "sync_apply",
      { token, theirs: choices },
    );
    onApplied(result.prefs);
    setStatus(result.status);
  };
  const review = async () => {
    const next = await invoke<SyncPreview>("sync_preview");
    if (
      next.incoming.length + next.outgoing.length + next.conflicts.length ===
      0
    ) {
      await apply(next.token, []);
      setDone("Everything is up to date.");
      return;
    }
    setTheirs(conflictChoices(next.conflicts));
    setPreview(next);
  };
  const setup = async () => {
    const next = await invoke<Status | null>("sync_setup", {
      address: webdav ? address : null,
    });
    if (!next) return;
    setStatus(next);
    await review();
  };
  const stop = async () => {
    await invoke("sync_disconnect");
    setStopping(false);
    setStatus(null);
  };
  const removals =
    preview?.incoming.filter((c) => c.action === "removed").length ?? 0;
  return (
    <Modal
      title="Sync"
      className="sync-dialog"
      onClose={busy ? undefined : onClose}
    >
      {preview ? (
        <>
          <p>
            {preview.devices.length
              ? `Compared with ${preview.devices.join(", ")}.`
              : "This is the first PC in this folder."}{" "}
            Nothing has changed yet.
          </p>
          {preview.conflicts.length > 0 && (
            <section className="sync-changes" aria-label="Conflicts">
              <h3>
                Changed on both PCs <small>Choose which version to keep</small>
              </h3>
              <ul>
                {preview.conflicts.map((c) => (
                  <li key={c.key}>
                    <span>{c.name}</span>
                    <select
                      aria-label={`Version of ${c.name}`}
                      value={theirs.includes(c.key) ? "theirs" : "mine"}
                      onChange={(e) =>
                        setTheirs((keys) =>
                          e.target.value === "theirs"
                            ? [...keys, c.key]
                            : keys.filter((k) => k !== c.key),
                        )
                      }
                    >
                      <option value="mine">
                        This PC{c.here_deleted ? " (deleted)" : ""}
                      </option>
                      <option value="theirs">
                        Other PC{c.there_deleted ? " (deleted)" : ""}
                      </option>
                    </select>
                  </li>
                ))}
              </ul>
            </section>
          )}
          <Changes title="To this PC" items={preview.incoming} />
          <Changes title="To the other PCs" items={preview.outgoing} />
          {removals > 0 && (
            <p className="warning">
              Sessions removed from this PC also lose their saved password.
            </p>
          )}
        </>
      ) : stopping ? (
        <p>
          Stop syncing on this PC? Your sessions stay here and the synced files
          are not deleted.
        </p>
      ) : status ? (
        <>
          <dl className="sync-status">
            <dt>{status.webdav ? "WebDAV" : "Folder"}</dt>
            <dd>{status.folder}</dd>
            <dt>Last sync</dt>
            <dd>
              {status.last_sync
                ? new Date(status.last_sync).toLocaleString()
                : "Not yet"}
            </dd>
          </dl>
          <p className="hint">
            {status.webdav
              ? "Sync runs when you start it here."
              : "Sync runs when you start it here. Let your sync client finish before you sync on the next PC."}
          </p>
        </>
      ) : status === null ? (
        <>
          <p>
            Keep sessions, commands and appearance the same on all your PCs.
          </p>
          <div
            className="ssh-actions"
            role="radiogroup"
            aria-label="Sync location"
            onKeyDown={radioNavigation}
          >
            {[
              { value: false, label: "Shared folder" },
              { value: true, label: "WebDAV server" },
            ].map(({ value, label }) => (
              <button
                key={label}
                role="radio"
                tabIndex={webdav === value ? 0 : -1}
                aria-checked={webdav === value}
                className={webdav === value ? "active" : ""}
                disabled={busy}
                onClick={() => {
                  setProblem("");
                  setWebdav(value);
                }}
              >
                {label}
              </button>
            ))}
          </div>
          {webdav ? (
            <>
              <label>
                WebDAV address
                <input
                  type="url"
                  value={address}
                  disabled={busy}
                  spellCheck={false}
                  placeholder="https://cloud.example.com/remote.php/dav/…"
                  onChange={(e) => setAddress(e.target.value)}
                />
              </label>
              <p className="hint">
                Connects directly, without a sync client on this PC. Copy the
                WebDAV address from your cloud or NAS and create an app password
                there. YuuTerm adds a folder named YuuTerm.
              </p>
            </>
          ) : (
            <p className="hint">
              Choose a folder that all your PCs can access, on a network drive
              or kept up to date by a sync client.
            </p>
          )}
          <p>
            The files are encrypted. The first PC sets a passphrase of at least
            12 characters, every other PC enters the same one.
          </p>
          <p className="hint">
            Saved passwords, private keys, trusted host keys and local file
            paths stay on each PC.
          </p>
        </>
      ) : null}
      {done && <p role="status">{done}</p>}
      {problem && <p role="alert">{problem}</p>}
      <div className="dialog-actions">
        {preview ? (
          <>
            <button
              className="primary"
              disabled={busy}
              onClick={() =>
                void run(async () => {
                  await apply(preview.token, theirs);
                  setDone("Sync finished.");
                })
              }
            >
              Apply and sync
            </button>
            <button disabled={busy} onClick={() => setPreview(null)}>
              Cancel
            </button>
          </>
        ) : stopping ? (
          <>
            <button
              className="primary"
              disabled={busy}
              onClick={() => void run(stop)}
            >
              Stop syncing
            </button>
            <button disabled={busy} onClick={() => setStopping(false)}>
              Cancel
            </button>
          </>
        ) : (
          <>
            {(status || (status === undefined && problem)) && (
              <button
                className="link-button"
                disabled={busy}
                onClick={() => {
                  setDone("");
                  setProblem("");
                  setStopping(true);
                }}
              >
                Stop syncing
              </button>
            )}
            {status?.webdav && (
              <button
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    if (await invoke<boolean>("sync_sign_in"))
                      setDone("Signed in.");
                  })
                }
              >
                Sign in again
              </button>
            )}
            {status !== undefined && (
              <button
                className="primary"
                disabled={busy || (!status && webdav && !address.trim())}
                onClick={() => void run(status ? review : setup)}
              >
                {busy
                  ? "Working…"
                  : status
                    ? "Sync now"
                    : webdav
                      ? "Sign in and set passphrase"
                      : "Choose folder and passphrase"}
              </button>
            )}
            <button disabled={busy} onClick={onClose}>
              Close
            </button>
          </>
        )}
      </div>
    </Modal>
  );
}
