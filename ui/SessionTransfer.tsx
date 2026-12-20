import { useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Ellipsis } from "lucide-react";
import { ContextMenu, type MenuState } from "./ContextMenu";
import { Modal } from "./Modal";
import { importGatewayNote } from "./gateways";
import { protocolLabel, type Preferences, type Profile } from "./types";

type Preview = {
  token: number;
  profiles: Profile[];
  format: string;
  skipped: { line: number; reason: string }[];
  duplicates: number;
  passwords?: number;
};
type Mode = "export" | "import" | "backup-export";
const encrypted = "YuuTerm encrypted";
const titles: Record<Mode, string> = {
  export: "Export sessions",
  import: "Import sessions",
  "backup-export": "Export encrypted backup",
};
export function sshAuthLabel(auth: Profile["ssh"]["auth"]) {
  return auth === "WindowsAgent"
    ? "Windows SSH agent"
    : auth === "Password"
      ? "Password"
      : "Private key file";
}
const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;
export function SessionTransfer({
  enabled,
  count,
  onImported,
  error,
}: {
  enabled: boolean;
  count: number;
  onImported: (p: Preferences) => void;
  error: (e: unknown) => void;
}) {
  const [menu, setMenu] = useState<MenuState | null>(null);
  const [mode, setMode] = useState<Mode | null>(null);
  const [preview, setPreview] = useState<Preview | null>(null);
  const [saved, setSaved] = useState<number | null>(null);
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
  const review = (command: string) =>
    void run(async () => {
      const incoming = await invoke<Preview | null>(command);
      if (incoming) {
        setPreview(incoming);
        setConfirmed(false);
        setMode("import");
      }
    });
  const backup = preview?.format === encrypted;
  const passwords = preview?.passwords ?? 0;
  return (
    <>
      <button
        className="icon session-transfer-button"
        title="Session import and export"
        aria-label="Session import and export"
        disabled={busy}
        onClick={(e) => {
          e.stopPropagation();
          const r = e.currentTarget.getBoundingClientRect();
          setMenu({
            x: r.left,
            y: r.bottom,
            actions: [
              {
                label: "Import sessions",
                disabled: !enabled,
                run: () => review("profiles_import_preview"),
              },
              {
                label: "Export sessions",
                disabled: count === 0,
                run: () => setMode("export"),
              },
              {
                label: "Import encrypted backup",
                disabled: !enabled,
                run: () => review("profiles_backup_preview"),
              },
              {
                label: "Export encrypted backup",
                disabled: count === 0,
                run: () => {
                  setSaved(null);
                  setMode("backup-export");
                },
              },
            ],
          });
        }}
      >
        <Ellipsis size={15} />
      </button>
      {menu && <ContextMenu menu={menu} onClose={() => setMenu(null)} />}
      {mode && (
        <Modal
          title={
            mode === "import" && backup
              ? "Import encrypted backup"
              : titles[mode]
          }
          onClose={busy ? undefined : close}
        >
          {mode === "backup-export" ? (
            saved === null ? (
              <>
                <p>
                  Export {plural(count, "saved session")} with their saved SSH,
                  RDP, VNC and SSH gateway passwords to an encrypted backup
                  file.
                </p>
                <p>
                  Choose a file, then use the Windows password field. Create a
                  new passphrase of at least 12 characters and enter it twice.
                  The user name field is ignored.
                </p>
                <p>
                  Private keys, SSH key passphrases and trusted host keys are
                  not included. Without the passphrase the backup cannot be
                  restored.
                </p>
              </>
            ) : (
              <p aria-label="Encrypted backup result">
                Encrypted backup saved with {plural(saved, "password")}.
              </p>
            )
          ) : mode === "export" ? (
            <>
              <p>Export {count} saved sessions to a JSON file.</p>
              <p>
                Includes server addresses, usernames, terminal settings and
                local key/config paths. Keep the file private. Passwords,
                private-key contents and trusted host keys are excluded.
              </p>
            </>
          ) : (
            <>
              {backup ? (
                <>
                  <p>
                    Add {preview?.profiles.length} sessions as new copies. Name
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
                  Add {preview?.profiles.length} sessions. Existing sessions
                  stay unchanged; existing sessions and duplicates are skipped.
                  Nothing connects automatically.
                </p>
              )}
              {!!preview?.duplicates && (
                <p aria-label="Duplicate import entries">
                  {preview.duplicates} duplicate sessions skipped.
                </p>
              )}
              <p>
                Imported sessions have automatic logging turned off. Local
                key/config paths may need updating on this computer. Host keys
                must be verified when connecting.
              </p>
              {preview?.format === "MobaXterm" && (
                <p>
                  MobaXterm metadata only. Nested folders become groups joined
                  with /. Invalid or oversized groups are listed as skipped.
                  Commands, credentials, keys, gateways, proxies, forwarding and
                  display settings are discarded. SSH uses the Windows agent;
                  VNC requires validated TLS. Review settings before connecting.
                </p>
              )}
              <div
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
                    <h4>{preview.skipped.length} entries skipped</h4>
                    {preview.skipped.map((s) => (
                      <p key={s.line}>
                        Line {s.line}: {s.reason}
                      </p>
                    ))}
                  </section>
                )}
              </div>
              {backup && (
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
            </>
          )}
          {problem && <p role="alert">{problem}</p>}
          <div className="dialog-actions">
            {!(mode === "backup-export" && saved !== null) && (
              <button
                className="primary"
                disabled={
                  busy ||
                  (mode === "import" &&
                    (!preview?.profiles.length || (backup && !confirmed)))
                }
                onClick={() =>
                  void run(async () => {
                    if (mode === "backup-export") {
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
                  : mode === "backup-export"
                    ? "Choose file and passphrase"
                    : mode === "export"
                      ? "Export file"
                      : backup
                        ? "Import backup"
                        : "Import sessions"}
              </button>
            )}
            <button disabled={busy} onClick={close}>
              {mode === "backup-export" && saved !== null ? "Close" : "Cancel"}
            </button>
          </div>
        </Modal>
      )}
    </>
  );
}
