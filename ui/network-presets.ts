import type { Profile } from "./types";

export type Route = Pick<Profile, "proxy" | "gateways" | "wireguard">;
export type NetworkPreset = Route & { name: string };

export function copyRoute(source: Route): Route {
  return {
    proxy: source.proxy ? { ...source.proxy } : undefined,
    wireguard: source.wireguard || undefined,
    gateways:
      source.gateways?.map((g) =>
        g.kind === "Saved" ? { ...g } : { ...g, credential_id: undefined },
      ) ?? [],
  };
}

const key = "yuuterm.network-presets.v1";
export function presets(): NetworkPreset[] {
  try {
    const list = JSON.parse(localStorage.getItem(key) ?? "[]");
    if (!Array.isArray(list)) return [];
    return list
      .slice(0, 100)
      .map((p) => ({ name: String(p.name), ...copyRoute(p) }));
  } catch {
    return [];
  }
}
export function savePresets(next: NetworkPreset[]) {
  if (next.length > 100) throw Error("Network profile limit reached.");
  localStorage.setItem(key, JSON.stringify(next));
}
export function autoKey(name: string) {
  return "yuuterm.wg.start." + name.toLowerCase();
}
