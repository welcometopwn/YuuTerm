import { useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Ellipsis } from "lucide-react";
import { ContextMenu, type MenuState } from "./ContextMenu";
import { radioNavigation } from "./radio-navigation";
import { Modal } from "./Modal";
import type { useAutomaticSync } from "./useAutomaticSync";
import { SessionSync } from "./SessionSync";
import { importGatewayNote } from "./gateways";
import { protocolLabel, type Preferences, type Profile } from "./types";

type Preview = {
  token: number;
  profiles: Profile[];
  format: string;
  skipped: { line: number; reason: string }[];
  duplicates: number;
  passwords?: number;
  has_settings?: boolean;
};
type Mode = "export" | "import";
const encrypted = "YuuTerm encrypted";
export function sshAuthLabel(auth: Profile["ssh"]["auth"]) {
  return auth === "WindowsAgent"
    ? "Windows SSH agent"
    : auth === "Password"
      ? "Password"
      : "Private key file";
}
const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;
export function SessionTransfer({
  autoSync,
  enabled,
  count,
  onImported,
  error,
}: {
  autoSync: ReturnType<typeof useAutomaticSync>;
  enabled: boolean;
  count: number;
  onImported: (p: Preferences) => void;
  error: (e: unknown) => void;
}) {
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [mode, setMode] = useState<Mode | null>(null);
  const [full, setFull] = useState(true);
  const [syncing, setSyncing] = useState(false);
  const [preview, setPreview] = useState<Preview | null>(null);
  const [saved, setSaved] = useState<number | null>(null);
  const [restoreSettings, setRestoreSettings] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);
  const working = useRef(false);
  const run = async (action: () => Promise<void>) => {
    if (working.current) return;
    working.current = true;
    setProblem("");
    setBusy(true);
    try {
      await action();
    } catch (e) {
      if (mode) setProblem(String(e));
      else error(e);
    } finally {
      working.current = false;
      setBusy(false);
    }
  };
  const close = () => {
    if (working.current) return;
    if (preview)
      void invoke("profiles_import_cancel", { token: preview.token }).catch(
        error,
      );
    setPreview(null);
    setProblem("");
    setSaved(null);
    setConfirmed(false);
    setMode(null);
  };
  const review = () =>
    void run(async () => {
      const incoming = await invoke<Preview | null>("profiles_import_preview");
      if (incoming) {
        setRestoreSettings(false);
        setPreview(incoming);
        setConfirmed(false);
        setMode("import");
      }
    });
  const backup = preview?.format === encrypted;
  const settingsOnly = backup && !preview.profiles.length;
  const passwords = preview?.passwords ?? 0;
  return (
    <>
      <button
        className="icon session-transfer-button"
        title={autoSync.problem || "Session import, export and sync"}
        aria-label="Session import, export and sync"
        disabled={busy}
        onClick={(e) => {
          e.stopPropagation();
          const r = e.currentTarget.getBoundingClientRect();
          setMenu({
            x: r.left,
            y: r.bottom,
            actions: [
              {
                label: "Import",
                disabled: !enabled,
                run: review,
              },
              {
                label: "Export",
                run: () => {
                  setSaved(null);
                  setFull(true);
                  setMode("export");
                },
              },
              {
                label: "Sync",
                disabled: !enabled,
                run: () => setSyncing(true),
              },
            ],
          });
        }}
      >
        <Ellipsis size={15} />
        {autoSync.problem && (
          <span className="sync-alert" aria-label="Sync needs attention" />
        )}
      </button>
      {menu && <ContextMenu menu={menu} onClose={() => setMenu(null)} />}
      {syncing && (
        <SessionSync
          autoSync={autoSync}
          onApplied={onImported}
          onClose={() => setSyncing(false)}
        />
      )}
      {mode && (
        <Modal
          title={
            mode === "export"
              ? "Export"
              : backup
                ? "Import backup"
                : "Import sessions"
          }
          onClose={busy ? undefined : close}
        >
          {mode === "export" && saved === null && (
            <div
              className="ssh-actions"
              role="radiogroup"
              aria-label="Export content"
              onKeyDown={radioNavigation}
            >
              {[
                [true, "Full backup"],
                [false, "Sessions only"],
              ].map(([value, label]) => (
                <button
                  key={String(value)}
                  role="radio"
                  tabIndex={full === value ? 0 : -1}
                  aria-checked={full === value}
                  className={full === value ? "active" : ""}
                  disabled={busy || (!value && count === 0)}
                  onClick={() => setFull(value as boolean)}
                >
                  {label}
                </button>
              ))}
            </div>
          )}
          {mode === "export" && full ? (
            saved === null ? (
              <>
                <p>
                  Back up your settings, SSH and RDP command layouts, and{" "}
                  {plural(count, "saved session")} with saved passwords. Custom
                  commands may contain private information.
                </p>
                <p>
                  Passwords make the file sensitive, so it is encrypted with a
                  passphrase. Choose a file, then use the YuuTerm dialog. Create
                  a new passphrase of at least 12 characters and enter it twice.
                </p>
                <p>
                  Private keys, SSH key passphrases and trusted host keys are
                  not included. Without the passphrase the backup cannot be
                  restored.
                </p>
              </>
            ) : (
              <p aria-label="Backup result">
                Backup saved with {plural(saved, "password")}.
              </p>
            )
          ) : mode === "export" ? (
            <>
              <p>
                Export {plural(count, "saved session")} to a readable JSON file
                for sharing or editing.
              </p>
              <p>
                Includes server addresses, usernames, terminal settings and
                local key/config paths. Keep the file private. Passwords,
                settings, private-key contents and trusted host keys are
                excluded.
              </p>
            </>
          ) : (
            <>
              {settingsOnly ? (
                <p>
                  This backup contains only settings and custom commands.
                  Existing sessions and passwords stay unchanged. This preview
                  expires after five minutes.
                </p>
              ) : backup ? (
                <>
                  <p>
                    Add {preview.profiles.length} sessions as new copies. Name
                    conflicts are renamed. Existing sessions and passwords stay
                    unchanged. Nothing connects automatically. This preview
                    expires after five minutes.
                  </p>
                  <p aria-label="Passwords to restore">
                    Restores {plural(passwords, "saved password")} for the new
                    copies. Private keys, SSH key passphrases and trusted host
                    keys are not part of the backup.
                  </p>
                </>
              ) : (
                <p>
                  Add {plural(preview?.profiles.length ?? 0, "session")}.
                  Existing sessions stay unchanged. Nothing connects
                  automatically.
                </p>
              )}
              {!!preview?.duplicates && (
                <p aria-label="Duplicate import entries">
                  {plural(preview.duplicates, "duplicate session")} skipped.
                </p>
              )}
              {preview &&
              ["MobaXterm", "Royal TS", "mRemoteNG"].includes(
                preview.format,
              ) ? (
                <p>
                  {preview.format} folders become groups. Only connection
                  metadata is imported. Review credentials, keys, gateways and
                  proxies before connecting. SSH uses the Windows agent and
                  requires host key verification. VNC requires validated TLS.
                  Automatic logging is off.
                </p>
              ) : (
                !settingsOnly && (
                  <p>
                    Imported sessions have automatic logging, shared drives and
                    automatic remote tools turned off. Local key/config paths
                    may need updating on this computer. Host keys must be
                    verified when connecting.
                  </p>
                )
              )}
              <div
                hidden={settingsOnly}
                className="session-import-list"
                aria-label="Sessions to import"
              >
                {preview?.profiles.map((p) => (
                  <details key={p.id}>
                    <summary>
                      {p.name}{" "}
                      <small>
                        {protocolLabel(p.protocol)} · {p.host || "Serial"}
                        {p.group ? ` · Group: ${p.group}` : " · Ungrouped"}
                      </small>
                    </summary>
                    <p>
                      {p.username ? `${p.username}@` : ""}
                      {p.host}:{p.port}
                    </p>
                    {p.protocol === "Serial" && (
                      <p>
                        {p.serial.baud_rate} baud · {p.serial.data_bits} data
                        bits · {p.serial.parity} parity · {p.serial.stop_bits}{" "}
                        stop bits · {p.serial.flow_control} flow control
                      </p>
                    )}
                    {p.protocol === "Ssh" && (
                      <p>
                        {sshAuthLabel(p.ssh.auth)}
                        {p.ssh.key_file && <code>{p.ssh.key_file}</code>}
                        {p.ssh.config_file && <code>{p.ssh.config_file}</code>}
                        {p.ssh.config_host && (
                          <code>SSH config host: {p.ssh.config_host}</code>
                        )}
                      </p>
                    )}
                    {importGatewayNote(p) && (
                      <p className="warning">{importGatewayNote(p)}</p>
                    )}
                  </details>
                ))}
                {!!preview?.skipped.length && (
                  <section aria-label="Skipped import entries">
                    <h4>
                      {preview.skipped.length}{" "}
                      {preview.skipped.length === 1 ? "entry" : "entries"}{" "}
                      skipped
                    </h4>
                    {preview.skipped.map((s) => (
                      <p key={s.line}>
                        Line {s.line}: {s.reason}
                      </p>
                    ))}
                  </section>
                )}
              </div>
              {backup && !!preview?.profiles.length && (
                <label className="check-label">
                  <input
                    type="checkbox"
                    checked={confirmed}
                    onChange={(e) => setConfirmed(e.target.checked)}
                  />
                  Add these {preview?.profiles.length} sessions and restore{" "}
                  {plural(passwords, "saved password")}
                </label>
              )}
              {backup && preview?.has_settings && (
                <label className="check-label">
                  <input
                    type="checkbox"
                    checked={restoreSettings}
                    onChange={(e) => setRestoreSettings(e.target.checked)}
                  />
                  Replace local settings and all SSH and RDP commands with the
                  backup versions
                </label>
              )}
            </>
          )}
          {problem && <p role="alert">{problem}</p>}
          <div className="dialog-actions">
            {!(mode === "export" && full && saved !== null) && (
              <button
                className="primary"
                disabled={
                  busy ||
                  (mode === "import" &&
                    (preview?.profiles.length
                      ? backup && !confirmed
                      : !(backup && preview?.has_settings && restoreSettings)))
                }
                onClick={() =>
                  void run(async () => {
                    if (mode === "export" && full) {
                      const result = await invoke<{ passwords: number } | null>(
                        "profiles_backup_export",
                      );
                      if (result) setSaved(result.passwords);
                    } else if (mode === "export") {
                      if (await invoke<boolean>("profiles_export"))
                        setMode(null);
                    } else if (preview) {
                      onImported(
                        await invoke<Preferences>("profiles_import_apply", {
                          token: preview.token,
                          restoreSettings: backup && restoreSettings,
                        }),
                      );
                      setPreview(null);
                      setConfirmed(false);
                      setMode(null);
                    }
                  })
                }
              >
                {busy
                  ? "Working…"
                  : mode === "export" && full
                    ? "Choose file and passphrase"
                    : mode === "export"
                      ? "Export file"
                      : backup
                        ? "Import backup"
                        : "Import sessions"}
              </button>
            )}
            <button disabled={busy} onClick={close}>
              {mode === "export" && full && saved !== null ? "Close" : "Cancel"}
            </button>
          </div>
        </Modal>
      )}
    </>
  );
}
