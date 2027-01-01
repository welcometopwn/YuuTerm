import {
  ArrowRight,
  Shield,
  Network as NetworkIcon,
  Monitor,
} from "lucide-react";
import { vpnLabel } from "./gateways";
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  autoKey,
  copyRoute,
  presets,
  savePresets,
  type Route,
  type NetworkPreset,
} from "./network-presets";
import type { Profile } from "./types";

export function Network({
  profile,
  onChange,
}: {
  profile: Profile;
  onChange: (route: Route) => void;
}) {
  // Keep the original service available until this editor is closed.
  const [legacyService] = useState(profile.wireguard);
  const [list, setList] = useState(presets);
  const available = list.filter((p) => !p.wireguard || legacyService);
  const [vpns, setVpns] = useState<string[]>([]);
  const selected = profile.proxy?.kind === "Vpn" ? profile.proxy.host : "";
  const proxy = profile.proxy;
  const mode =
    proxy?.kind === "Vpn"
      ? "WireGuard"
      : profile.wireguard != null
        ? "Windows service"
        : proxy
          ? "Proxy"
          : "Direct";
  const proxyActive = !!proxy && proxy.kind !== "Vpn";
  function onProxy(proxy: Profile["proxy"]) {
    apply({ proxy });
  }
  function choose(next: string) {
    if (mode === next) return;
    setMessage("");
    if (next === "WireGuard") return selectVpn("");
    apply({
      wireguard: next === "Windows service" ? legacyService : undefined,
      proxy:
        next === "Direct"
          ? undefined
          : proxyActive
            ? proxy
            : next === "Proxy"
              ? { kind: "Socks5", host: "", port: 1080, authenticate: false }
              : undefined,
    });
  }
  useEffect(() => {
    let current = true;
    void invoke<string[]>("vpn_names")
      .then((ids) => {
        if (current) setVpns(ids);
      })
      .catch(() => {
        if (current) setMessage("Cannot list local VPN profiles.");
      });
    return () => {
      current = false;
    };
  }, []);
  function selectVpn(id: string) {
    apply({
      wireguard: undefined,
      proxy: { kind: "Vpn", host: id, port: 0, authenticate: false },
    });
  }
  async function manageVpn(remove: boolean) {
    setBusy(true);
    setMessage("");
    try {
      if (remove) {
        if (await invoke<boolean>("vpn_remove", { id: selected })) {
          setVpns((old) => old.filter((id) => id !== selected));
          setMessage(
            "Removed from this PC. Select another VPN or choose Direct.",
          );
        }
      } else {
        const id = await invoke<string | null>("vpn_import");
        if (id) {
          setVpns((old) => [...old, id]);
          selectVpn(id);
          setMessage("Imported on this PC. Save the session to use this VPN.");
        }
      }
    } catch (e) {
      setMessage(String(e));
    } finally {
      setBusy(false);
    }
  }
  const [installed, setInstalled] = useState<string[] | null>(null);
  const [name, setName] = useState("");
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState("");
  const tunnel = profile.wireguard ?? "";
  const [automatic, setAutomatic] = useState(
    () => !!tunnel && localStorage.getItem(autoKey(tunnel)) === "1",
  );
  function apply(route: Route) {
    setMessage("");
    setConfirm("");
    const nextTunnel = "wireguard" in route ? route.wireguard : tunnel;
    setAutomatic(
      !!nextTunnel && localStorage.getItem(autoKey(nextTunnel)) === "1",
    );
    onChange(route);
  }
  function save(next: NetworkPreset[]) {
    try {
      savePresets(next);
      setList(next);
      setName("");
      setMessage("Network profiles updated on this PC.");
    } catch {
      setMessage("Could not save network profiles.");
    }
  }
  async function run(action: "check" | "start" | "stop") {
    setBusy(true);
    setMessage("");
    setConfirm("");
    try {
      const running = await invoke<boolean>("wireguard_tunnel", {
        name: tunnel,
        action,
      });
      setMessage(
        running
          ? "Windows tunnel service is running."
          : "Windows tunnel service is stopped.",
      );
    } catch (e) {
      setMessage(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <fieldset
      className="session-statistics-settings network-settings"
      disabled={busy}
    >
      <legend>Network</legend>
      <div
        className="route-options"
        role="group"
        aria-label="Connection method"
      >
        {(
          [
            ["Direct", ArrowRight],
            ["WireGuard", Shield],
            ["Proxy", NetworkIcon],
            ["Windows service", Monitor],
          ] as const
        ).map(([label, Icon]) =>
          label === "Windows service" && !legacyService ? null : (
            <button
              type="button"
              key={label}
              aria-pressed={mode === label}
              onClick={() => choose(label)}
            >
              <Icon size={15} aria-hidden />
              {label}
            </button>
          ),
        )}
      </div>
      {mode === "Windows service" && (
        <>
          <label>
            Windows WireGuard service
            <input
              placeholder="Windows tunnel name"
              aria-label="WireGuard tunnel"
              list="wireguard-services"
              onFocus={() => {
                if (installed === null)
                  void invoke<string[]>("wireguard_names")
                    .then(setInstalled)
                    .catch(() =>
                      setMessage("Could not list Windows tunnel services."),
                    );
              }}
              maxLength={32}
              value={tunnel}
              onChange={(e) => apply({ wireguard: e.target.value.trim() })}
            />
            <datalist id="wireguard-services">
              {installed?.map((n) => (
                <option key={n} value={n} />
              ))}
            </datalist>
          </label>
        </>
      )}
      {mode === "WireGuard" && (
        <>
          <div className="vpn-picker">
            {vpns.length ? (
              <label>
                VPN profile
                <select
                  aria-label="WireGuard profile"
                  value={selected}
                  onChange={(e) => selectVpn(e.target.value)}
                >
                  <option value="" hidden>
                    Choose a profile…
                  </option>
                  {selected && !vpns.includes(selected) && (
                    <option value={selected} hidden>
                      {vpnLabel(selected)} · unavailable
                    </option>
                  )}
                  {vpns.map((id) => (
                    <option key={id} value={id}>
                      {vpnLabel(id)}
                    </option>
                  ))}
                </select>
              </label>
            ) : (
              <span className="vpn-empty" role="status">
                {selected
                  ? vpnLabel(selected) + " · unavailable"
                  : "No WireGuard profiles on this PC."}
              </span>
            )}
            <button type="button" onClick={() => void manageVpn(false)}>
              Import .conf
            </button>
            {selected && vpns.includes(selected) && (
              <button type="button" onClick={() => void manageVpn(true)}>
                Remove VPN
              </button>
            )}
          </div>
          <p className="hint">
            Only selected sessions use this tunnel. One IPv4 peer per file. Keys
            stay in Windows Credential Manager.
          </p>
        </>
      )}
      {message && <p role="status">{message}</p>}
      {mode === "Windows service" && installed?.length === 0 && (
        <p className="hint">
          No WireGuard tunnel services found. Set up a tunnel in WireGuard for
          Windows first.
        </p>
      )}
      {tunnel && (
        <>
          <div className="chat-shares">
            {(["check", "start", "stop"] as const).map((a) => (
              <button
                type="button"
                key={a}
                onClick={() => (a === "check" ? void run(a) : setConfirm(a))}
              >
                {a === "check"
                  ? "Check status"
                  : a === "start"
                    ? "Start tunnel"
                    : "Stop tunnel"}
              </button>
            ))}
          </div>
          {confirm && (
            <p>
              Changing this tunnel can affect other applications.{" "}
              <button
                type="button"
                onClick={() => void run(confirm === "start" ? "start" : "stop")}
              >
                Confirm {confirm}
              </button>{" "}
              <button type="button" onClick={() => setConfirm("")}>
                Cancel
              </button>
            </p>
          )}
          <label className="check-label">
            <input
              type="checkbox"
              checked={automatic}
              onChange={(e) => {
                localStorage.setItem(
                  autoKey(tunnel),
                  e.target.checked ? "1" : "0",
                );
                setAutomatic(e.target.checked);
              }}
            />
            Start this tunnel automatically on this PC
          </label>
          <p className="hint">
            Applies immediately to all sessions using this tunnel. Connections
            require a running service. Windows controls routing.
          </p>
        </>
      )}
      {(mode === "Proxy" || mode === "Windows service") && (
        <>
          {" "}
          <label>
            Proxy
            <select
              aria-label="Proxy type"
              value={proxy?.kind ?? ""}
              onChange={(event) => {
                const kind = event.target.value;
                onProxy(
                  kind === "Socks5" || kind === "HttpConnect"
                    ? {
                        kind,
                        host: proxy?.host ?? "",
                        port: kind === "Socks5" ? 1080 : 8080,
                        authenticate: proxy?.authenticate ?? false,
                      }
                    : undefined,
                );
              }}
            >
              {mode === "Windows service" && <option value="">None</option>}
              <option value="Socks5">SOCKS5</option>
              <option value="HttpConnect">HTTP CONNECT</option>
            </select>
          </label>
          {proxy && (
            <>
              <div className="form-row">
                <label>
                  Proxy host
                  <input
                    aria-label="Proxy host"
                    maxLength={253}
                    value={proxy.host}
                    onChange={(e) =>
                      onProxy({ ...proxy, host: e.target.value.trim() })
                    }
                  />
                </label>
                <label className="port-field">
                  Proxy port
                  <input
                    type="number"
                    min={1}
                    max={65535}
                    value={proxy.port || ""}
                    onChange={(e) =>
                      onProxy({ ...proxy, port: Number(e.target.value) })
                    }
                  />
                </label>
              </div>
              <label className="check">
                <input
                  type="checkbox"
                  checked={proxy.authenticate}
                  onChange={(e) =>
                    onProxy({ ...proxy, authenticate: e.target.checked })
                  }
                />
                Ask for proxy credentials in Windows
              </label>
              <p className="hint">
                The proxy connects to the first SSH gateway or the destination.
                Proxy credentials travel unencrypted. Use a trusted network.
              </p>
            </>
          )}
        </>
      )}
      <details>
        <summary>Network profiles</summary>
        {available.length > 0 && (
          <label>
            Apply network profile
            <select
              aria-label="Apply network profile"
              value=""
              onChange={(e) => {
                const p = available.find((p) => p.name === e.target.value);
                if (p) {
                  apply(copyRoute(p));
                  setMessage("Applied " + p.name + " to this draft.");
                }
              }}
            >
              <option value="">Choose a local profile…</option>
              {available.map((p) => (
                <option key={p.name}>{p.name}</option>
              ))}
            </select>
          </label>
        )}
        <p className="hint">
          Save a local copy of this proxy, gateway chain and tunnel. Saved
          passwords are excluded. Applying a profile replaces these fields.
        </p>
        <div className="form-row">
          <input
            aria-label="Network profile name"
            placeholder="Profile name"
            value={name}
            maxLength={60}
            onChange={(e) => setName(e.target.value)}
          />
          <button
            type="button"
            disabled={
              profile.wireguard === "" ||
              (!!proxy && !proxy.host) ||
              !name.trim() ||
              list.some((p) => p.name === name.trim())
            }
            onClick={() =>
              save([...list, { name: name.trim(), ...copyRoute(profile) }])
            }
          >
            Save profile
          </button>
        </div>
        {available.map((p) => (
          <div className="form-row" key={p.name}>
            {p.name}
            <button
              type="button"
              onClick={() => save(list.filter((t) => t !== p))}
            >
              Remove
            </button>
          </div>
        ))}
      </details>
    </fieldset>
  );
}
