import { StatisticsEditor } from "./StatisticsEditor";
import { themeFor } from "./themes";
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { X } from "lucide-react";
import { SettingsSidebar, sectionTitle } from "./SettingsSidebar";
import {
  FontSize,
  NoticeDuration,
  ThemePicker,
  Toggle,
} from "./SettingsControls";
import { Modal, dismissOnEscape } from "./Modal";
import { compileRegex } from "./highlight-policy";
import { terminalFontChoices } from "./terminal-font";
import { LocalShellSelect } from "./LocalShellSelect";
import type { UpdateStatus } from "./update-notice";
import {
  behaviorOf,
  type Behavior,
  type FileEditor,
  type CursorStyle,
  type Preferences,
} from "./types";
import { defaultHighlighting } from "./highlight-defaults";
import { HighlightImport } from "./HighlightImport";
import { TerminalPreview } from "./TerminalPreview";
import { AiSettings } from "./AiAccess";
import { CommandSettings } from "./CommandSettings";
import { layoutProblems, layoutToSave, resolveLayout } from "./ssh-commands";
import { WINDOWS_CATALOG } from "./windows-commands";

export function Appearance({
  pendingUpdate,
  onUpdate,
  preferences,
  canSave,
  onPreview,
  onClose,
  onSaved,
}: {
  pendingUpdate: UpdateStatus | null;
  onUpdate: (s: UpdateStatus) => void;
  preferences: Preferences;
  canSave: boolean;
  onPreview: (draft: Preferences) => void;
  onClose: () => void;
  onSaved: (saved: Preferences) => void;
}) {
  const [draft, setDraft] = useState(() => structuredClone(preferences));
  const [custom, setCustom] = useState(
    !terminalFontChoices.includes(preferences.font_family),
  );
  const [tab, setTab] = useState("appearance");
  const [commands, setCommands] = useState(() =>
    resolveLayout(preferences.ssh_commands),
  );
  const [rdpCommands, setRdpCommands] = useState(() =>
    resolveLayout(preferences.rdp_commands, WINDOWS_CATALOG),
  );
  const [commandSet, setCommandSet] = useState<"ssh" | "rdp">("ssh");
  const [busy, setBusy] = useState(false);
  const saving = useRef(false);
  const [problem, setProblem] = useState("");
  const [confirmReset, setConfirmReset] = useState(false);
  const [release, setRelease] = useState<UpdateStatus | null>(null);
  const [update, setUpdate] = useState<
    | { status: "checking" }
    | { status: "latest" }
    | { status: "available"; latest: string }
    | { status: "error"; message: string }
    | null
  >(null);
  useEffect(() => {
    if (tab !== "about" || update) return;
    setUpdate({ status: "checking" });
    invoke<UpdateStatus>("check_for_update")
      .then((s) => {
        setRelease(s);
        setUpdate(
          s.available
            ? { status: "available", latest: s.latest }
            : { status: "latest" },
        );
      })
      .catch((e) => setUpdate({ status: "error", message: String(e) }));
  }, [tab, update]);
  useEffect(() => onPreview(draft), [draft, onPreview]);
  const updateHighlight = (patch: Partial<Preferences["highlighting"]>) =>
    setDraft((p) => ({ ...p, highlighting: { ...p.highlighting, ...patch } }));
  const updateRule = (
    index: number,
    patch: Partial<Preferences["highlighting"]["rules"][number]>,
  ) =>
    updateHighlight({
      rules: draft.highlighting.rules.map((r, i) =>
        i === index ? { ...r, ...patch } : r,
      ),
    });
  const issues: string[] = [];
  if (
    !Number.isInteger(draft.scrollback_lines) ||
    draft.scrollback_lines < 0 ||
    draft.scrollback_lines > 100000
  )
    issues.push("Terminal history must be 0–100,000 lines.");
  const behavior = behaviorOf(draft);
  if (
    !Number.isInteger(behavior.command_notice_secs) ||
    behavior.command_notice_secs < 0 ||
    behavior.command_notice_secs > 3600
  )
    issues.push("Command notification delay must be 0–3600 seconds.");
  const setBehavior = (patch: Partial<Behavior>) =>
    setDraft((p) => ({ ...p, behavior: { ...behaviorOf(p), ...patch } }));
  if (
    !Number.isInteger(behavior.keepalive_secs) ||
    (behavior.keepalive_secs !== 0 &&
      (behavior.keepalive_secs < 5 || behavior.keepalive_secs > 3600))
  )
    issues.push("SSH keepalive must be 0 (off) or 5–3600 seconds.");
  if (
    !Number.isFinite(draft.font_size) ||
    draft.font_size < 8 ||
    draft.font_size > 32
  )
    issues.push("Font size must be 8–32.");
  if (
    !draft.font_family.trim() ||
    new TextEncoder().encode(draft.font_family).length > 128 ||
    !/^[\p{L}\p{N} ._-]+$/u.test(draft.font_family)
  )
    issues.push("Enter a valid installed font family name.");
  draft.highlighting.rules.forEach((r, i) => {
    if (r.regex) {
      try {
        compileRegex(r.keywords);
      } catch (e) {
        issues.push(
          `Rule ${i + 1}: ${e instanceof Error ? e.message : String(e)}`,
        );
      }
    } else {
      const words = r.keywords.split(/[,\s]+/).filter(Boolean);
      if (
        !words.length ||
        words.length > 32 ||
        words.some((w) => !/^[a-z0-9_-]{1,32}$/i.test(w))
      )
        issues.push(
          `Rule ${i + 1}: use up to 32 words (letters, digits, _ or -).`,
        );
    }
  });
  issues.push(...layoutProblems(commands));
  issues.push(...layoutProblems(rdpCommands).map((p) => `Remote tools: ${p}`));
  const save = async () => {
    if (saving.current || issues.length || !canSave) return;
    saving.current = true;
    setBusy(true);
    setProblem("");
    try {
      onSaved(
        await invoke<Preferences>("save_appearance", {
          mocha: draft.mocha,
          theme: themeFor(draft.theme ?? "", draft.mocha).id,
          fontSize: draft.font_size,
          fontFamily: draft.font_family,
          scrollbackLines: draft.scrollback_lines,
          cursorStyle: draft.cursor_style ?? "Block",
          steadyCursor: draft.steady_cursor ?? false,
          highlighting: draft.highlighting,
          statistics: draft.statistics,
          localShell: draft.local_shell ?? "PowerShell",
          updateCheck: draft.update_check ?? true,
          sshCommands: layoutToSave(commands),
          rdpCommands: layoutToSave(rdpCommands, WINDOWS_CATALOG),
          behavior,
        }),
      );
    } catch (e) {
      setProblem(String(e));
    } finally {
      saving.current = false;
      setBusy(false);
    }
  };
  const theme = themeFor(draft.theme ?? "", draft.mocha);
  return (
    <Modal
      title="Settings"
      heading={sectionTitle(tab)}
      className="settings-dialog preferences"
      onClose={busy ? undefined : onClose}
    >
      <SettingsSidebar tab={tab} onSelect={setTab} />
      <div className="settings-panels">
        <div
          role="tabpanel"
          id="settings-panel-appearance"
          aria-labelledby="settings-tab-appearance"
          hidden={tab !== "appearance"}
        >
          <TerminalPreview
            theme={theme.terminal}
            label={theme.label}
            fontFamily={draft.font_family}
            fontSize={draft.font_size}
            cursorStyle={draft.cursor_style ?? "Block"}
            blink={!draft.steady_cursor}
          />
          <ThemePicker
            theme={theme}
            onChange={(id) =>
              setDraft((p) => ({
                ...p,
                theme: id,
                mocha: id === "catppuccin-mocha",
              }))
            }
          />
          <div className="terminal-defaults">
            <label className="preference-row" data-setting="Font family">
              Font family
              <select
                aria-label="Terminal font"
                value={custom ? "custom" : draft.font_family}
                onChange={(e) => {
                  const selected = e.target.value;
                  setCustom(selected === "custom");
                  if (selected !== "custom")
                    setDraft((p) => ({ ...p, font_family: selected }));
                }}
              >
                {terminalFontChoices.map((name) => (
                  <option key={name} value={name}>
                    {name === "YuuTerm JetBrains Mono"
                      ? "JetBrains Mono Nerd Font (bundled)"
                      : name}
                  </option>
                ))}
                <option value="custom">Other installed font</option>
              </select>
            </label>
            {custom && (
              <label className="preference-row" data-setting="Custom font">
                Custom font
                <input
                  aria-label="Terminal font family"
                  value={draft.font_family}
                  maxLength={128}
                  onChange={(e) =>
                    setDraft((p) => ({ ...p, font_family: e.target.value }))
                  }
                />
              </label>
            )}
            <FontSize
              size={draft.font_size}
              onChange={(font_size) => setDraft((p) => ({ ...p, font_size }))}
            />
            <div className="preference-row" data-setting="Cursor shape">
              Cursor shape
              <div
                className="cursor-choices"
                role="group"
                aria-label="Cursor style"
              >
                {(["Block", "Underline", "Bar"] as CursorStyle[]).map(
                  (style) => (
                    <button
                      key={style}
                      aria-pressed={(draft.cursor_style ?? "Block") === style}
                      onClick={() =>
                        setDraft((p) => ({ ...p, cursor_style: style }))
                      }
                    >
                      {style}
                    </button>
                  ),
                )}
              </div>
            </div>
            <Toggle
              label="Blinking cursor"
              value={!draft.steady_cursor}
              onChange={(blink) =>
                setDraft((p) => ({ ...p, steady_cursor: !blink }))
              }
            />
            <label
              className="preference-row"
              data-setting="Scrollback lines"
              data-keywords="terminal history"
            >
              <span title="0–100,000 lines per terminal. Larger histories use more memory.">
                Scrollback lines
                <small>
                  Up to 100,000 per terminal. Higher limits use more memory.
                </small>
              </span>
              <input
                aria-label="Terminal history lines"
                type="number"
                min={0}
                max={100000}
                step={100}
                value={draft.scrollback_lines}
                onChange={(e) =>
                  setDraft((p) => ({
                    ...p,
                    scrollback_lines: Number(e.target.value),
                  }))
                }
              />
            </label>
          </div>
        </div>
        <div
          role="tabpanel"
          id="settings-panel-general"
          aria-labelledby="settings-tab-general"
          hidden={tab !== "general"}
        >
          <h3>Local terminal</h3>
          <label
            className="preference-row"
            data-setting="Default shell"
            data-keywords="local terminal"
          >
            Default shell
            <LocalShellSelect
              label="Local terminal shell"
              value={draft.local_shell ?? "PowerShell"}
              onChange={(local_shell) =>
                setDraft((p) => ({ ...p, local_shell }))
              }
            />
          </label>
          <h3>Connections</h3>
          <Toggle
            label="Reconnect dropped SSH sessions"
            name="Reconnect automatically when a connection is lost"
            hint="Retry up to five times after 2–60 seconds. Commands are never replayed."
            value={behavior.auto_reconnect}
            onChange={(auto_reconnect) => setBehavior({ auto_reconnect })}
          />
          <Toggle
            label="Confirm before closing a connected tab"
            name="Ask before closing a tab with an active connection"
            value={behavior.confirm_close_connected}
            onChange={(confirm_close_connected) =>
              setBehavior({ confirm_close_connected })
            }
          />
          <label
            className="preference-row"
            data-setting="SSH keepalive interval"
          >
            <span>
              SSH keepalive interval
              <small>
                Seconds between requests for new sessions. Set to 0 to disable.
              </small>
            </span>
            <input
              aria-label="SSH keepalive seconds"
              type="number"
              min={0}
              max={3600}
              step={5}
              value={behavior.keepalive_secs}
              onChange={(e) =>
                setBehavior({ keepalive_secs: Number(e.target.value) })
              }
            />
          </label>
          <h3>Terminal</h3>
          <Toggle
            label="Copy selected text automatically"
            value={behavior.copy_on_select}
            onChange={(copy_on_select) => setBehavior({ copy_on_select })}
          />
          <Toggle
            label="Paste with right-click"
            hint="Shift + right-click opens the terminal menu."
            value={behavior.right_click_paste}
            onChange={(right_click_paste) => setBehavior({ right_click_paste })}
          />
          <Toggle
            label="Confirm multiline pastes"
            name="Confirm pastes with line breaks"
            hint="Other control characters always require confirmation."
            value={behavior.paste_confirm}
            onChange={(paste_confirm) => setBehavior({ paste_confirm })}
          />
          <h3>Updates</h3>
          <Toggle
            label="Check for updates at startup"
            value={draft.update_check ?? true}
            onChange={(update_check) =>
              setDraft((p) => ({ ...p, update_check }))
            }
          />
        </div>
        <div
          role="tabpanel"
          id="settings-panel-files"
          aria-labelledby="settings-tab-files"
          hidden={tab !== "files"}
        >
          <h3>File browser</h3>
          <Toggle
            label="Show files after SSH login"
            name="Show remote files when an SSH session connects"
            value={behavior.files_on_connect}
            onChange={(files_on_connect) => setBehavior({ files_on_connect })}
          />
          <Toggle
            label="Connect SFTP on demand"
            name="Connect SFTP only when Files is opened"
            hint="Wait until you open Files to start the SFTP connection."
            value={behavior.sftp_on_demand}
            onChange={(sftp_on_demand) => setBehavior({ sftp_on_demand })}
          />
          <h3>Opened files</h3>
          <label
            className="preference-row"
            data-setting="Open files with"
            data-keywords="editor vs code vscodium cursor notepad++ sublime"
          >
            <span>
              Open files with
              <small>
                After you save, YuuTerm offers the upload with any editor.
              </small>
            </span>
            <select
              aria-label="Editor for remote files"
              value={behavior.file_editor}
              onChange={(e) =>
                setBehavior({ file_editor: e.target.value as FileEditor })
              }
            >
              <option value="VsCode">VS Code</option>
              <option value="VsCodium">VSCodium</option>
              <option value="Cursor">Cursor</option>
              <option value="NotepadPlusPlus">Notepad++</option>
              <option value="SublimeText">Sublime Text</option>
              <option value="Notepad">Windows Notepad</option>
              <option value="Ask">Ask every time</option>
            </select>
          </label>
          <Toggle
            label="Refresh open files automatically"
            name="Reload open files when they change on the server"
            hint="Loads server changes without asking. Files you changed locally still ask first."
            value={behavior.refresh_open_files}
            onChange={(refresh_open_files) =>
              setBehavior({ refresh_open_files })
            }
          />
        </div>
        <div
          role="tabpanel"
          id="settings-panel-notifications"
          aria-labelledby="settings-tab-notifications"
          hidden={tab !== "notifications"}
        >
          <h3>Messages</h3>
          <NoticeDuration
            label="Success messages"
            hint="Green, such as File created."
            value={behavior.success_secs}
            onChange={(success_secs) => setBehavior({ success_secs })}
          />
          <NoticeDuration
            label="Information"
            hint="Orange, such as a reconnect in progress."
            value={behavior.info_secs}
            onChange={(info_secs) => setBehavior({ info_secs })}
          />
          <NoticeDuration
            label="Errors"
            hint="Red. Hidden errors are not shown anywhere else."
            value={behavior.error_secs}
            onChange={(error_secs) => setBehavior({ error_secs })}
          />
          <h3>Background tabs</h3>
          <label
            className="preference-row"
            data-setting="Tab flashing"
            data-keywords="blink animation motion"
          >
            <span>
              Tab flashing
              <small>
                Always also flashes tabs when Windows animations are off.
              </small>
            </span>
            <select
              aria-label="Tab flashing"
              value={behavior.tab_flash}
              onChange={(e) =>
                setBehavior({
                  tab_flash: e.target.value as Behavior["tab_flash"],
                })
              }
            >
              <option value="System">Follow Windows</option>
              <option value="Always">Always</option>
              <option value="Never">Dot only</option>
            </select>
          </label>
          <Toggle
            label="Terminal bell"
            hint="Mark a tab when its terminal rings."
            value={behavior.notify_bell}
            onChange={(notify_bell) => setBehavior({ notify_bell })}
          />
          <Toggle
            label="Waiting for input"
            hint="Detect common password and confirmation prompts after 1.5 seconds."
            value={behavior.notify_input}
            onChange={(notify_input) => setBehavior({ notify_input })}
          />
          <Toggle
            label="Command finished"
            hint="Notify when a long command returns to the shell prompt."
            value={behavior.notify_done && behavior.command_notice_secs > 0}
            onChange={(notify_done) =>
              setBehavior({
                notify_done,
                command_notice_secs: behavior.command_notice_secs || 30,
              })
            }
          />
          <label
            className="preference-row"
            data-setting="Long command notifications"
          >
            <span>
              Minimum command duration
              <small>Seconds. Set to 0 to disable.</small>
            </span>
            <input
              aria-label="Command notification seconds"
              type="number"
              min={0}
              max={3600}
              value={behavior.command_notice_secs}
              onChange={(e) =>
                setBehavior({
                  command_notice_secs: Number(e.target.value),
                  notify_done: Number(e.target.value) > 0,
                })
              }
            />
          </label>
          <h3>Windows</h3>
          <Toggle
            label="Flash the taskbar button"
            hint="Request attention when YuuTerm is minimized or in the background."
            value={behavior.notify_taskbar}
            onChange={(notify_taskbar) => setBehavior({ notify_taskbar })}
          />
        </div>
        <div
          role="tabpanel"
          id="settings-panel-highlighting"
          aria-labelledby="settings-tab-highlighting"
          hidden={tab !== "highlighting"}
        >
          <fieldset
            className="highlight-settings"
            data-setting="Terminal highlighting"
          >
            <legend>Terminal highlighting</legend>
            <label className="check-label">
              <input
                type="checkbox"
                checked={draft.highlighting.enabled}
                onChange={(e) => updateHighlight({ enabled: e.target.checked })}
              />
              Highlight terminal output
            </label>
            <div className="ip-highlight-rules">
              {(["ipv4", "ipv6"] as const).map((version) => (
                <div className="highlight-rule ip-highlight-rule" key={version}>
                  <label className="check-label">
                    <input
                      type="checkbox"
                      aria-label={`Highlight ${version.toUpperCase().replace("IPV", "IPv")}`}
                      checked={draft.highlighting[version]}
                      onChange={(e) =>
                        updateHighlight({ [version]: e.target.checked })
                      }
                    />
                    {version === "ipv4" ? "IPv4 addresses" : "IPv6 addresses"}
                  </label>
                  <input
                    type="color"
                    aria-label={`${version === "ipv4" ? "IPv4" : "IPv6"} highlight color`}
                    value={draft.highlighting[`${version}_color`]}
                    onChange={(e) =>
                      updateHighlight({ [`${version}_color`]: e.target.value })
                    }
                  />
                </div>
              ))}
            </div>
            {draft.highlighting.rules.map((rule, index) => (
              <div className="highlight-rule" key={index}>
                <select
                  aria-label={`Rule ${index + 1} type`}
                  value={rule.regex ? "regex" : "words"}
                  onChange={(e) =>
                    updateRule(index, { regex: e.target.value === "regex" })
                  }
                >
                  <option value="words">Words</option>
                  <option value="regex">Regex</option>
                </select>
                <input
                  aria-label={`Rule ${index + 1} words`}
                  maxLength={rule.regex ? 128 : 1100}
                  value={rule.keywords}
                  placeholder={
                    rule.regex ? "error|warn[0-9]+" : "error, failed"
                  }
                  onChange={(e) =>
                    updateRule(index, { keywords: e.target.value })
                  }
                />
                <input
                  type="color"
                  aria-label={`Rule ${index + 1} color`}
                  value={rule.color}
                  onChange={(e) => updateRule(index, { color: e.target.value })}
                />
                <button
                  aria-label={`Remove rule ${index + 1}`}
                  onClick={() =>
                    updateHighlight({
                      rules: draft.highlighting.rules.filter(
                        (_, i) => i !== index,
                      ),
                    })
                  }
                >
                  <X size={13} />
                </button>
              </div>
            ))}
            <button
              disabled={draft.highlighting.rules.length >= 12}
              onClick={() =>
                updateHighlight({
                  rules: [
                    ...draft.highlighting.rules,
                    { keywords: "custom", color: "#cba6f7", regex: false },
                  ],
                })
              }
            >
              Add color rule
            </button>
            <HighlightImport
              remaining={12 - draft.highlighting.rules.length}
              onAdd={(rules) =>
                updateHighlight({
                  rules: [...draft.highlighting.rules, ...rules],
                })
              }
            />
            <p className="hint">
              Case insensitive. Regex patterns without /slashes/; lookaround and
              backreferences are unsupported. Existing ANSI colors take
              priority.
            </p>
            <button type="button" onClick={() => setConfirmReset(true)}>
              Reset highlighting to defaults
            </button>
            {confirmReset && (
              <div
                className="reset-confirmation"
                role="alert"
                onKeyDown={(e) =>
                  dismissOnEscape(e, () => setConfirmReset(false))
                }
              >
                <p>
                  Reset all highlighting rules, colors and switches to defaults?
                  Changes stay in this draft until Save.
                </p>
                <button
                  type="button"
                  onClick={() => {
                    setDraft((p) => ({
                      ...p,
                      highlighting: defaultHighlighting(),
                    }));
                    setConfirmReset(false);
                  }}
                >
                  Reset highlighting
                </button>
                <button
                  autoFocus
                  type="button"
                  onClick={() => setConfirmReset(false)}
                >
                  Keep my rules
                </button>
              </div>
            )}
          </fieldset>
        </div>
        <div
          role="tabpanel"
          id="settings-panel-statistics"
          aria-labelledby="settings-tab-statistics"
          hidden={tab !== "statistics"}
        >
          <StatisticsEditor
            global={draft.statistics}
            change={(statistics) => setDraft((p) => ({ ...p, statistics }))}
          />
        </div>
        <div
          role="tabpanel"
          id="settings-panel-commands"
          aria-labelledby="settings-tab-commands"
          hidden={tab !== "commands"}
        >
          <div
            className="ssh-actions command-set"
            data-setting="Tool commands"
            data-keywords="custom commands"
            role="radiogroup"
          >
            {(
              [
                ["ssh", "SSH tools"],
                ["rdp", "RDP remote tools (Windows)"],
              ] as const
            ).map(([value, label]) => (
              <button
                key={value}
                role="radio"
                aria-checked={commandSet === value}
                className={commandSet === value ? "active" : ""}
                onClick={() => setCommandSet(value)}
              >
                {label}
              </button>
            ))}
          </div>
          {commandSet === "ssh" ? (
            <CommandSettings layout={commands} onChange={setCommands} />
          ) : (
            <CommandSettings
              key="rdp"
              layout={rdpCommands}
              onChange={setRdpCommands}
              catalog={WINDOWS_CATALOG}
            />
          )}
        </div>
        <div
          role="tabpanel"
          id="settings-panel-ai"
          aria-labelledby="settings-tab-ai"
          hidden={tab !== "ai"}
        >
          <AiSettings
            value={behavior.ai_access}
            onChange={(ai_access) => setBehavior({ ai_access })}
          />
        </div>
        <div
          role="tabpanel"
          id="settings-panel-about"
          aria-labelledby="settings-tab-about"
          className="about-panel"
          hidden={tab !== "about"}
        >
          <p>
            Terminal and remote session manager for Windows: SSH with a file
            browser, RDP, VNC, Telnet, serial ports and X11 forwarding.
          </p>
          <dl data-setting="Version and updates">
            <dt>Version</dt>
            <dd>
              {__YUUTERM_VERSION__}{" "}
              <span role="status">
                {!update
                  ? ""
                  : update.status === "checking"
                    ? "(checking for new updates…)"
                    : update.status === "latest"
                      ? "(no updates available)"
                      : update.status === "available"
                        ? `(new release ${update.latest} available)`
                        : `(update check failed: ${update.message})`}
              </span>
              {(pendingUpdate ||
                (release && (release.available || release.current_notes))) && (
                <button
                  type="button"
                  onClick={() => onUpdate(pendingUpdate ?? release!)}
                >
                  {pendingUpdate
                    ? "Manage update"
                    : release?.available
                      ? "View update"
                      : "What’s new"}
                </button>
              )}
            </dd>
            <dt>Build</dt>
            <dd>{__YUUTERM_BUILD__}</dd>
            <dt>License</dt>
            <dd>MIT</dd>
            <dt>Copyright</dt>
            <dd>© 2026 welcometopwn</dd>
            <dt>Project</dt>
            <dd>
              <button
                className="link-button"
                onClick={() =>
                  void invoke("open_project_page").catch((e) =>
                    setProblem(String(e)),
                  )
                }
              >
                github.com/welcometopwn/yuuterm
              </button>
            </dd>
          </dl>
        </div>
      </div>
      <div className="dialog-actions">
        {(problem || issues.length > 0) && (
          <p className="appearance-error" role="alert">
            {problem || issues[0]}
          </p>
        )}
        <button
          className="primary"
          disabled={!canSave || busy || issues.length > 0}
          onClick={() => void save()}
        >
          {busy ? "Saving…" : "Save settings"}
        </button>
        <button disabled={busy} onClick={onClose}>
          Cancel
        </button>
      </div>
    </Modal>
  );
}
