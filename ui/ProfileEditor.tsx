import { RefreshCw } from "lucide-react";
import { StatisticsEditor } from "./StatisticsEditor";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { LogRotationSettings } from "./LogRotationSettings";
import { GatewayEditor } from "./GatewayEditor";
import { Network } from "./Network";
import { invoke } from "@tauri-apps/api/core";
import { terminalFontChoices } from "./terminal-font";
import { KeyFileInput } from "./KeyFileInput";
import { GroupCombo } from "./GroupCombo";
import { validMac } from "./wol";
import { VncSettings } from "./VncSettings";
import { X11Settings } from "./X11Settings";
import {
  tabColors,
  type TabColor,
  type RdpQuality,
  rdpQualities,
  rdpSettings,
  rdpShortcuts,
  protocolLabel,
  sessionDetail,
  type Preferences,
  type Profile,
  type Protocol,
  type RdpToolsSignIn,
} from "./types";
import { LocalShellSelect } from "./LocalShellSelect";
import { SettingsSidebar, sectionTitle } from "./SettingsSidebar";
import { TerminalPreview } from "./TerminalPreview";
import { Modal } from "./Modal";
import { IconPicker } from "./SessionIcon";
import { RdpCertificate } from "./RdpCertificate";
import { RdpDrives } from "./RdpDrives";
import { type Theme } from "./themes";
import { radioNavigation } from "./radio-navigation";

type SerialDevice = { name: string; description: string };

const baudRates = [
  300, 600, 1200, 2400, 4800, 9600, 14400, 19200, 28800, 38400, 57600, 115200,
  230400, 460800, 921600, 1000000, 1500000, 2000000, 3000000, 4000000,
];

function BaudRate({
  value,
  onChange,
}: {
  value: number;
  onChange: (rate: number) => void;
}) {
  const [custom, setCustom] = useState(() => !baudRates.includes(value));
  return (
    <>
      <label>
        Baud rate
        <select
          value={custom ? "custom" : value}
          onChange={(e) => {
            const next = e.target.value;
            setCustom(next === "custom");
            if (next !== "custom") onChange(Number(next));
          }}
        >
          {baudRates.map((rate) => (
            <option key={rate}>{rate}</option>
          ))}
          <option value="custom">Custom…</option>
        </select>
      </label>
      {custom && (
        <label>
          Custom baud
          <input
            type="number"
            min={50}
            max={4000000}
            required
            value={value || ""}
            onChange={(e) => onChange(Number(e.target.value))}
          />
        </label>
      )}
    </>
  );
}

export function ProfileEditor({
  value: p,
  onChange: set,
  preferences,
  theme,
  children,
  onClose,
  onIconBusy,
  groups,
  profiles,
}: {
  groups: string[];
  profiles: Profile[];
  preferences: Preferences;
  theme: Theme;
  children: ReactNode;
  onClose: () => void;
  value: Profile;
  onChange: (p: Profile) => void;
  onIconBusy: (busy: boolean) => void;
}) {
  const title = p.id ? "Edit session" : "New session";
  const savedRdp =
    p.protocol === "Rdp" &&
    profiles.some(
      (saved) =>
        saved.id === p.id &&
        saved.protocol === "Rdp" &&
        saved.host === p.host &&
        saved.port === p.port,
    );
  const globalFontSize = preferences.font_size;
  const globalFontFamily = preferences.font_family;
  const globalTextColor = theme.terminal.foreground ?? "#cdd6f4";
  const [tab, setTab] = useState("connection");
  const [customFont, setCustomFont] = useState(
    !!p.font_family && !terminalFontChoices.includes(p.font_family),
  );
  const gateway = ["Ssh", "Telnet", "Rdp", "Vnc"].includes(p.protocol);
  const tabs = [
    "connection",
    ...(gateway ? ["gateway"] : []),
    ...(p.protocol === "Ssh" ? ["x11"] : []),
    // Remote desktops have no terminal settings (the RDP tools terminal uses
    // the global font).
    ...(p.protocol === "Rdp" || p.protocol === "Vnc" ? [] : ["terminal"]),
    ...(p.protocol === "Ssh" ? ["statistics"] : []),
  ];
  // A protocol change can remove the open tab; fall back to the connection tab.
  useEffect(() => {
    if (!tabs.includes(tab)) setTab("connection");
  }, [tabs, tab]);
  const change = (patch: Partial<Profile>) => set({ ...p, ...patch });
  const [ports, setPorts] = useState<SerialDevice[]>([]);
  const [portStatus, setPortStatus] = useState("");
  const [checkingPorts, setCheckingPorts] = useState(false);
  const portRequest = useRef(0);
  const refreshPorts = () => {
    const request = ++portRequest.current;
    setCheckingPorts(true);
    setPortStatus("Checking available ports…");
    void invoke<SerialDevice[]>("serial_ports")
      .then((names) => {
        if (request !== portRequest.current) return;
        setPorts(names);
        setPortStatus(
          names.length
            ? `${names.length} COM ${names.length === 1 ? "port" : "ports"} found. Choose a device above.`
            : "No COM ports found. Enter a device manually.",
        );
      })
      .catch(() => {
        if (request !== portRequest.current) return;
        setPorts([]);
        setPortStatus("Refresh failed. Enter a COM device manually.");
      })
      .finally(() => {
        if (request === portRequest.current) setCheckingPorts(false);
      });
  };
  useEffect(() => {
    if (p.protocol === "Serial") refreshPorts();
    return () => {
      portRequest.current++;
    };
  }, [p.protocol]);
  const selectedPort = ports.find((port) => port.name === p.host);
  const rdp = (part: Partial<NonNullable<Profile["rdp"]>>) =>
    change({ rdp: { ...rdpSettings(p), ...part } });
  const ssh = (patch: Partial<Profile["ssh"]>) =>
    change({ ssh: { ...p.ssh, ...patch } });
  return (
    <Modal
      title={title}
      heading={sectionTitle(tab)}
      className="settings-dialog preferences session-editor"
      onClose={onClose}
    >
      <SettingsSidebar
        key={p.protocol}
        session={{ title, tabs }}
        tab={tab}
        onSelect={setTab}
      />
      <div className="settings-panels">
        <div
          role="tabpanel"
          id="session-panel-connection"
          aria-labelledby="session-tab-connection"
          hidden={tab !== "connection"}
        >
          <IconPicker
            value={p.icon}
            onChange={(icon) => change({ icon })}
            onBusy={onIconBusy}
          >
            <div>
              <strong>{p.name.trim() || "Untitled session"}</strong>
              <span>
                {sessionDetail(p) ||
                  (p.protocol === "Serial"
                    ? "Choose a COM device"
                    : "Enter a host or IP address")}
                {p.host && gateway && " · " + p.port}
              </span>
            </div>
            <span className="session-protocol">
              {protocolLabel(p.protocol)}
            </span>
          </IconPicker>
          <fieldset className="settings-card">
            <legend>Session</legend>
            <label>
              Session name
              <input
                autoFocus
                value={p.name}
                maxLength={128}
                onChange={(e) => change({ name: e.target.value })}
                placeholder="A name you recognize"
              />
            </label>
            <label>
              Group
              <GroupCombo
                value={p.group ?? ""}
                options={groups}
                maxLength={64}
                onChange={(group) => change({ group })}
                onBlur={(e) => change({ group: e.target.value.trim() })}
                placeholder="Optional, for example Office"
              />
            </label>
            <div className="tab-color-field">
              <span id="session-tab-color">Tab color</span>
              <div
                className="tab-swatches"
                role="radiogroup"
                aria-labelledby="session-tab-color"
                onKeyDown={radioNavigation}
              >
                {[null, ...(Object.keys(tabColors) as TabColor[])].map(
                  (color) => (
                    <button
                      type="button"
                      key={color ?? "none"}
                      role="radio"
                      tabIndex={(p.tab?.color ?? null) === color ? 0 : -1}
                      aria-checked={(p.tab?.color ?? null) === color}
                      aria-label={color ?? "No tab color"}
                      title={color ?? "No tab color"}
                      onClick={() =>
                        change({
                          tab:
                            color || p.tab?.pinned
                              ? { pinned: !!p.tab?.pinned, color }
                              : undefined,
                        })
                      }
                    >
                      <span
                        style={{
                          backgroundColor: color
                            ? tabColors[color]
                            : "transparent",
                        }}
                      >
                        {color
                          ? (p.tab?.color ?? null) === color
                            ? "✓"
                            : ""
                          : "×"}
                      </span>
                    </button>
                  ),
                )}
              </div>
            </div>
            {p.protocol !== "Local" && p.protocol !== "Serial" && (
              <>
                <label>
                  Wake-on-LAN MAC address (optional)
                  <input
                    aria-label="MAC address for Wake-on-LAN"
                    value={p.mac_address ?? ""}
                    maxLength={17}
                    placeholder="02:11:22:33:44:55"
                    onChange={(e) =>
                      change({
                        mac_address: e.target.value.replaceAll("-", ":"),
                      })
                    }
                    onBlur={(e) =>
                      change({
                        mac_address: e.target.value
                          .trim()
                          .replaceAll("-", ":")
                          .toUpperCase(),
                      })
                    }
                  />
                </label>
                {!validMac(p.mac_address ?? "") && (
                  <p role="alert">
                    Enter a valid MAC address, for example 02:11:22:33:44:55.
                  </p>
                )}
              </>
            )}
          </fieldset>
          <fieldset className="settings-card">
            <legend>
              {p.protocol === "Local"
                ? "Shell"
                : p.protocol === "Serial"
                  ? "Device"
                  : "Server"}
            </legend>
            <div
              className={
                p.protocol === "Serial" ? "form-row serial-device" : "form-row"
              }
            >
              <label className="protocol-field">
                Protocol
                <select
                  value={p.protocol}
                  onChange={(e) => {
                    const protocol = e.target.value as Protocol;
                    change({
                      protocol,
                      port: {
                        Ssh: 22,
                        Telnet: 23,
                        Rdp: 3389,
                        Vnc: 5900,
                        Serial: 0,
                        Local: 0,
                      }[protocol],
                      ...(protocol === "Local" || p.protocol === "Local"
                        ? { host: "" }
                        : {}),
                      ...(!["Ssh", "Telnet", "Rdp", "Vnc"].includes(protocol)
                        ? {
                            gateways: [],
                            proxy: undefined,
                            wireguard: undefined,
                          }
                        : {}),
                      ...(protocol === "Local"
                        ? {
                            local: p.local ?? {
                              shell: "PowerShell",
                              directory: "",
                            },
                            ssh: { ...p.ssh, x11_forward: false },
                          }
                        : {}),
                    });
                  }}
                >
                  {(
                    [
                      "Ssh",
                      "Telnet",
                      "Rdp",
                      "Vnc",
                      "Serial",
                      "Local",
                    ] as Protocol[]
                  ).map((v) => (
                    <option key={v} value={v}>
                      {protocolLabel(v)}
                    </option>
                  ))}
                </select>
              </label>
              {p.protocol === "Local" && (
                <label>
                  Shell
                  <LocalShellSelect
                    value={p.local?.shell ?? "PowerShell"}
                    onChange={(shell) =>
                      change({
                        local: { directory: p.local?.directory ?? "", shell },
                      })
                    }
                  />
                </label>
              )}
              {p.protocol !== "Local" && (
                <label>
                  {p.protocol === "Serial" ? "COM device" : "Host / IP"}
                  <input
                    value={p.host}
                    list={p.protocol === "Serial" ? "serial-ports" : undefined}
                    maxLength={253}
                    onChange={(e) =>
                      change({
                        host:
                          p.protocol === "Serial"
                            ? e.target.value.trim().toUpperCase()
                            : e.target.value,
                      })
                    }
                  />
                </label>
              )}
              {p.protocol === "Serial" && (
                <button
                  type="button"
                  className="refresh-ports"
                  aria-label="Refresh COM ports"
                  title="Refresh COM ports without opening them"
                  onClick={refreshPorts}
                  disabled={checkingPorts}
                >
                  <RefreshCw size={16} />
                </button>
              )}
              {p.protocol !== "Serial" && p.protocol !== "Local" && (
                <label className="port">
                  Port
                  <input
                    type="number"
                    min={1}
                    max={65535}
                    value={p.port}
                    onChange={(e) => change({ port: Number(e.target.value) })}
                  />
                </label>
              )}
            </div>
            {p.protocol === "Serial" && (
              <>
                <datalist id="serial-ports">
                  {ports.map((port) => (
                    <option key={port.name} value={port.name}>
                      {port.description}
                    </option>
                  ))}
                </datalist>
                <small className="port-status" role="status">
                  {(!checkingPorts && selectedPort?.description) ||
                    portStatus ||
                    "Enter a port such as COM3 or refresh the list."}
                </small>
                <div className="form-row serial-fields">
                  <BaudRate
                    value={p.serial.baud_rate}
                    onChange={(baud_rate) =>
                      change({ serial: { ...p.serial, baud_rate } })
                    }
                  />
                  <label>
                    Flow control
                    <select
                      value={p.serial.flow_control}
                      onChange={(e) =>
                        change({
                          serial: {
                            ...p.serial,
                            flow_control: e.target
                              .value as Profile["serial"]["flow_control"],
                          },
                        })
                      }
                    >
                      <option value="None">None</option>
                      <option value="Software">XON/XOFF</option>
                      <option value="Hardware">RTS/CTS</option>
                    </select>
                  </label>
                </div>
                <div className="form-row serial-fields">
                  <label>
                    Data bits
                    <select
                      value={p.serial.data_bits}
                      onChange={(e) =>
                        change({
                          serial: {
                            ...p.serial,
                            data_bits: Number(e.target.value),
                          },
                        })
                      }
                    >
                      {[5, 6, 7, 8].map((v) => (
                        <option key={v}>{v}</option>
                      ))}
                    </select>
                  </label>
                  <label>
                    Parity
                    <select
                      value={p.serial.parity}
                      onChange={(e) =>
                        change({
                          serial: {
                            ...p.serial,
                            parity: e.target
                              .value as Profile["serial"]["parity"],
                          },
                        })
                      }
                    >
                      {["None", "Odd", "Even"].map((v) => (
                        <option key={v}>{v}</option>
                      ))}
                    </select>
                  </label>
                  <label>
                    Stop bits
                    <select
                      value={p.serial.stop_bits}
                      onChange={(e) =>
                        change({
                          serial: {
                            ...p.serial,
                            stop_bits: Number(e.target.value),
                          },
                        })
                      }
                    >
                      {[1, 2].map((v) => (
                        <option key={v}>{v}</option>
                      ))}
                    </select>
                  </label>
                </div>
              </>
            )}
            {p.protocol === "Local" && (
              <label>
                Start directory
                <input
                  value={p.local?.directory ?? ""}
                  maxLength={1024}
                  placeholder="Empty: your user folder, for example C:\Work"
                  onChange={(e) =>
                    change({
                      local: {
                        shell: p.local?.shell ?? "PowerShell",
                        directory: e.target.value,
                      },
                    })
                  }
                />
              </label>
            )}
            {p.protocol !== "Serial" &&
              p.protocol !== "Telnet" &&
              !(p.protocol === "Vnc" && p.vnc?.auth === "Vnc") &&
              p.protocol !== "Local" && (
                <label>
                  Username
                  <input
                    value={p.username}
                    maxLength={256}
                    onChange={(e) => change({ username: e.target.value })}
                  />
                </label>
              )}
            {p.protocol === "Vnc" && (
              <label>
                Authentication inside TLS
                <select
                  value={p.vnc?.auth ?? "Plain"}
                  onChange={(e) =>
                    change({
                      vnc: {
                        ...p.vnc,
                        auth: e.target.value as "Plain" | "Vnc",
                      },
                    })
                  }
                >
                  <option value="Plain">
                    Username and password (X509Plain)
                  </option>
                  <option value="Vnc">VNC password (X509Vnc)</option>
                </select>
                <small>
                  Sign in through YuuTerm after certificate verification.
                  Changed certificates block the connection.
                </small>
              </label>
            )}
            {p.protocol === "Ssh" && (
              <>
                <label>
                  Authentication
                  <select
                    value={p.ssh.auth}
                    onChange={(e) =>
                      ssh({ auth: e.target.value as Profile["ssh"]["auth"] })
                    }
                  >
                    <option value="WindowsAgent">Windows SSH agent</option>
                    <option value="KeyFile">Private-key file</option>
                    <option value="Password">Password</option>
                  </select>
                </label>
                {p.ssh.auth === "WindowsAgent" ? (
                  <>
                    <label>
                      Identity fingerprint (optional)
                      <input
                        value={p.ssh.identity_fingerprint}
                        onChange={(e) =>
                          ssh({ identity_fingerprint: e.target.value })
                        }
                        placeholder="SHA256:…"
                      />
                    </label>
                    <details className="advanced">
                      <summary>Agent and OpenSSH identity rules</summary>
                      <label>
                        OpenSSH identity host{" "}
                        <span className="optional">optional</span>
                        <input
                          value={p.ssh.config_host}
                          maxLength={253}
                          onChange={(e) => ssh({ config_host: e.target.value })}
                          placeholder="Uses Host / IP or a unique matching HostName entry"
                        />
                      </label>
                      <small>
                        Reads IdentityFile / IdentitiesOnly from your user SSH
                        config. Endpoint fields remain as entered. An explicit
                        fingerprint overrides identity-config lookup.
                      </small>
                      <label>
                        SSH identity config file{" "}
                        <span className="optional">optional</span>
                        <input
                          value={p.ssh.config_file}
                          onChange={(e) => ssh({ config_file: e.target.value })}
                          placeholder="Default: your user .ssh/config"
                        />
                      </label>
                      <label>
                        Local named pipe
                        <input
                          value={p.ssh.agent_pipe}
                          onChange={(e) => ssh({ agent_pipe: e.target.value })}
                        />
                      </label>
                    </details>
                  </>
                ) : p.ssh.auth === "Password" ? (
                  <small>
                    YuuTerm asks for the password when connecting; "Remember on
                    this computer" keeps it in the Windows Credential Manager
                    for this saved connection on this computer, never in the
                    bookmark file.
                  </small>
                ) : (
                  <label>
                    Private-key path
                    <KeyFileInput
                      label="Private-key path"
                      value={p.ssh.key_file}
                      onChange={(key_file) => ssh({ key_file })}
                    />
                    <small>
                      An encrypted key asks for its passphrase when connecting;
                      "Remember on this computer" keeps it in the Windows
                      Credential Manager.
                    </small>
                  </label>
                )}
              </>
            )}
          </fieldset>
          {p.protocol === "Serial" && (
            <fieldset className="settings-card wide">
              <legend>Control lines</legend>
              <div className="form-row serial-lines">
                <label>
                  <input
                    type="checkbox"
                    checked={p.serial.dtr}
                    onChange={(e) =>
                      change({ serial: { ...p.serial, dtr: e.target.checked } })
                    }
                  />
                  Assert DTR on connect
                </label>
                <label>
                  <input
                    type="checkbox"
                    disabled={p.serial.flow_control === "Hardware"}
                    checked={p.serial.rts}
                    onChange={(e) =>
                      change({ serial: { ...p.serial, rts: e.target.checked } })
                    }
                  />
                  Assert RTS (without RTS/CTS)
                </label>
              </div>
              <p className="warning">
                Connecting can change control lines or reset a device. No
                automatic commands or local echo are sent. Enter sends CR.
              </p>
            </fieldset>
          )}
          {p.protocol === "Vnc" && (
            <VncSettings profile={p} onChange={change} />
          )}
          {p.protocol === "Rdp" && (
            <fieldset className="session-statistics-settings settings-card wide remote-desktop">
              <legend>Remote desktop</legend>
              <label className="check-label">
                <input
                  type="checkbox"
                  aria-label="Share clipboard"
                  checked={p.rdp?.clipboard ?? true}
                  onChange={(e) =>
                    change({
                      rdp: { ...rdpSettings(p), clipboard: e.target.checked },
                    })
                  }
                />
                Share the clipboard with the remote computer
              </label>
              <small>
                Changing the clipboard, shared drives or connection quality
                reconnects a running session; open programs on the remote
                computer stay open.
              </small>
              <div className="settings-columns">
                <label>
                  Remote audio
                  <select
                    value={p.rdp?.audio ?? "Off"}
                    onChange={(e) =>
                      change({
                        rdp: {
                          ...rdpSettings(p),
                          audio: e.target.value as "Local" | "Remote" | "Off",
                        },
                      })
                    }
                  >
                    <option value="Off">Do not play</option>
                    <option value="Local">Play on this computer</option>
                    <option value="Remote">Play on the remote computer</option>
                  </select>
                </label>
                <label>
                  Windows key combinations
                  <select
                    value={p.rdp?.keyboard ?? "Remote"}
                    onChange={(e) =>
                      change({
                        rdp: {
                          ...rdpSettings(p),
                          keyboard: e.target.value as "Remote" | "Local",
                        },
                      })
                    }
                  >
                    <option value="Remote">
                      Remote computer while focused
                    </option>
                    <option value="Local">On this computer</option>
                  </select>
                </label>
                <label>
                  Connection quality
                  <select
                    value={p.rdp?.quality ?? "Automatic"}
                    onChange={(e) =>
                      change({
                        rdp: {
                          ...rdpSettings(p),
                          quality: e.target.value as RdpQuality,
                        },
                      })
                    }
                  >
                    {rdpQualities.map(([value, label]) => (
                      <option key={value} value={value}>
                        {label}
                      </option>
                    ))}
                  </select>
                </label>
              </div>
              <RdpDrives
                value={p.rdp?.drives ?? []}
                onChange={(drives) =>
                  change({ rdp: { ...rdpSettings(p), drives } })
                }
              />
              <details className="rdp-shortcuts">
                <summary>Shortcut exceptions</summary>
                <p className="hint">
                  AltGr uses normal keyboard input. Use the connection bar to
                  leave full screen and the tools panel to send Ctrl+Alt+Del.
                </p>
                {rdpShortcuts.map(([key, label]) => (
                  <label key={key}>
                    {label}
                    <select
                      value={p.rdp?.shortcut_overrides?.[key] ?? ""}
                      onChange={(e) => {
                        const overrides = { ...p.rdp?.shortcut_overrides };
                        const value = e.target.value;
                        if (value === "Local" || value === "Remote")
                          overrides[key] = value;
                        else delete overrides[key];
                        change({
                          rdp: {
                            ...rdpSettings(p),
                            shortcut_overrides: overrides,
                          },
                        });
                      }}
                    >
                      <option value="">Use session setting</option>
                      <option value="Local">On this computer</option>
                      <option value="Remote">Remote computer</option>
                    </select>
                  </label>
                ))}
                <label>
                  Keep Win+Tab on this computer (Task View)
                  <input
                    type="checkbox"
                    checked={!!p.rdp?.local_task_view}
                    onChange={(e) =>
                      change({
                        rdp: {
                          ...rdpSettings(p),
                          local_task_view: e.target.checked,
                        },
                      })
                    }
                  />
                </label>
                <button
                  type="button"
                  disabled={
                    !p.rdp?.local_task_view &&
                    !Object.keys(p.rdp?.shortcut_overrides ?? {}).length
                  }
                  onClick={() =>
                    change({
                      rdp: {
                        ...rdpSettings(p),
                        shortcut_overrides: {},
                        local_task_view: false,
                      },
                    })
                  }
                >
                  Reset exceptions
                </button>
              </details>
              <RdpCertificate
                key={savedRdp ? p.id : 0}
                profileId={savedRdp ? p.id : 0}
                viaGateway={!!p.proxy || !!p.gateways?.length}
              />
            </fieldset>
          )}
          {p.protocol === "Rdp" && (
            <fieldset className="settings-card wide remote-tools-settings">
              <legend>Remote tools</legend>
              <div className="form-row">
                <label>
                  Remote tools sign-in
                  <select
                    value={p.rdp?.tools_sign_in ?? "Password"}
                    onChange={(e) =>
                      rdp({ tools_sign_in: e.target.value as RdpToolsSignIn })
                    }
                  >
                    <option value="Password">Password</option>
                    <option value="Agent">
                      SSH key from the Windows agent
                    </option>
                    <option value="KeyFile">Private-key file</option>
                  </select>
                </label>
                <label>
                  SSH user name
                  <input
                    value={p.rdp?.tools_username ?? ""}
                    maxLength={256}
                    placeholder="Same as the remote desktop"
                    onChange={(e) => rdp({ tools_username: e.target.value })}
                  />
                </label>
                <label className="port">
                  SSH port
                  <input
                    type="number"
                    min={1}
                    max={65535}
                    required
                    value={p.rdp?.tools_port ?? 22}
                    onChange={(e) =>
                      rdp({ tools_port: Number(e.target.value) })
                    }
                  />
                </label>
              </div>
              {p.rdp?.tools_sign_in === "KeyFile" && (
                <label>
                  Remote tools private-key path
                  <KeyFileInput
                    label="Remote tools private-key path"
                    value={p.rdp?.tools_key_file ?? ""}
                    onChange={(tools_key_file) => rdp({ tools_key_file })}
                  />
                  <small>
                    An encrypted key asks for its passphrase when connecting.
                  </small>
                </label>
              )}
              {(p.rdp?.tools_sign_in ?? "Password") === "Password" &&
                !!p.rdp?.tools_username && (
                  <small>
                    This user's password is saved separately in the Windows
                    Credential Manager.
                  </small>
                )}
              <label className="check-label">
                <input
                  type="checkbox"
                  aria-label="Connect remote tools automatically"
                  checked={p.rdp?.tools_auto_connect ?? false}
                  onChange={(e) =>
                    rdp({ tools_auto_connect: e.target.checked })
                  }
                />
                Connect remote tools automatically
              </label>
              <small>
                Opens the tools once the desktop is connected. Passwords must be
                saved first; no sign-in prompt appears on its own.
              </small>
            </fieldset>
          )}
        </div>
        {p.protocol === "Ssh" && (
          <div
            role="tabpanel"
            id="session-panel-x11"
            aria-labelledby="session-tab-x11"
            hidden={tab !== "x11"}
          >
            <X11Settings
              enabled={p.ssh.x11_forward ?? false}
              onChange={(x11_forward) => ssh({ x11_forward })}
            />
          </div>
        )}
        {gateway && (
          <div
            role="tabpanel"
            id="session-panel-gateway"
            aria-labelledby="session-tab-gateway"
            hidden={tab !== "gateway"}
          >
            <Network profile={p} onChange={change} />
            <GatewayEditor
              profile={p}
              profiles={profiles}
              onChange={(gateways) => change({ gateways })}
            />
          </div>
        )}
        {p.protocol === "Ssh" && (
          <div
            role="tabpanel"
            id="session-panel-statistics"
            aria-labelledby="session-tab-statistics"
            hidden={tab !== "statistics"}
          >
            <StatisticsEditor
              global={preferences.statistics}
              profile={p}
              change={change}
            />
          </div>
        )}
        <div
          role="tabpanel"
          id="session-panel-terminal"
          aria-labelledby="session-tab-terminal"
          hidden={tab !== "terminal"}
        >
          {tab === "terminal" && (
            <TerminalPreview
              label={theme.label}
              theme={{
                ...theme.terminal,
                foreground: p.font_color ?? globalTextColor,
              }}
              fontFamily={p.font_family || globalFontFamily}
              fontSize={p.font_size ?? globalFontSize}
              cursorStyle={preferences.cursor_style ?? "Block"}
              blink={!preferences.steady_cursor}
            />
          )}
          <fieldset className="settings-card">
            <legend>Font</legend>
            <label>
              Font size override
              <input
                aria-label="Session font size"
                type="number"
                min={8}
                max={32}
                step="any"
                placeholder={`Global (${globalFontSize} px)`}
                value={p.font_size ?? ""}
                onChange={(e) =>
                  change({
                    font_size:
                      e.target.value === "" ? null : Number(e.target.value),
                  })
                }
              />
              <small>8–32 px. Leave empty to use the global setting.</small>
            </label>
            <label>
              Font family
              <select
                aria-label="Session font family"
                value={customFont ? "custom" : (p.font_family ?? "")}
                onChange={(e) => {
                  const selected = e.target.value;
                  setCustomFont(selected === "custom");
                  if (selected !== "custom")
                    change({ font_family: selected || null });
                }}
              >
                <option value="">Global ({globalFontFamily})</option>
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
            {customFont && (
              <label>
                Installed font name
                <input
                  aria-label="Session font name"
                  value={p.font_family ?? ""}
                  maxLength={128}
                  onChange={(e) =>
                    change({ font_family: e.target.value || null })
                  }
                />
              </label>
            )}
            <div className="text-color-setting">
              <label className="check-label">
                <input
                  type="checkbox"
                  checked={!!p.font_color}
                  onChange={(e) =>
                    change({
                      font_color: e.target.checked ? globalTextColor : null,
                    })
                  }
                />
                Font color override
              </label>
              <input
                type="color"
                aria-label="Session font color"
                disabled={!p.font_color}
                value={p.font_color ?? globalTextColor}
                onChange={(e) => change({ font_color: e.target.value })}
              />
            </div>
          </fieldset>
          {["Ssh", "Telnet", "Serial", "Local"].includes(p.protocol) && (
            <fieldset className="session-statistics-settings settings-card">
              <legend>Terminal output logging</legend>
              <label className="check-label">
                <input
                  type="checkbox"
                  aria-label="Log terminal output"
                  checked={p.logging.enabled}
                  onChange={(e) =>
                    change({
                      logging: { ...p.logging, enabled: e.target.checked },
                    })
                  }
                />
                Log terminal output automatically
              </label>
              <label className="log-file-setting">
                Log file (optional)
                <input
                  aria-label="Log file path"
                  disabled={!p.logging.enabled}
                  value={p.logging.file}
                  maxLength={1024}
                  placeholder={`Documents\\YuuTerm\\${p.name || "Session"}\\${p.logging.rotation ? "current.log" : "<timestamp>.log"}`}
                  onChange={(e) =>
                    change({ logging: { ...p.logging, file: e.target.value } })
                  }
                />
              </label>
              <p className="hint">
                Leave empty for{" "}
                {p.logging.rotation
                  ? "current.log reused across reconnects"
                  : "a new timestamped file"}{" "}
                in Documents\YuuTerm\
                {p.name || "Session"}. A custom file is appended to. Plaintext
                output; stops at 64 MiB unless rotation is enabled. Applies on
                the next connection and reconnects.
              </p>
              <LogRotationSettings
                value={p.logging}
                onChange={(logging) => change({ logging })}
              />
            </fieldset>
          )}
          {p.protocol === "Telnet" && (
            <label className="check-label">
              <input
                type="checkbox"
                aria-label="TELNET local line editing"
                checked={p.telnet.local_line_editing}
                onChange={(e) =>
                  change({ telnet: { local_line_editing: e.target.checked } })
                }
              />
              Local line editing (next connection; Enter sends, maximum 4096
              UTF-8 bytes)
            </label>
          )}
        </div>
      </div>
      <div className="dialog-actions">
        {p.protocol === "Telnet" && (
          <p className="warning">TELNET transmits data without encryption.</p>
        )}
        {children}
      </div>
    </Modal>
  );
}
