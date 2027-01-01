import type { Profile } from "./types";

export function needsRdpReconnect(before: Profile | undefined, after: Profile) {
  const channels = (p?: Profile) =>
    JSON.stringify([
      p?.rdp?.clipboard ?? true,
      [...(p?.rdp?.drives ?? [])].sort(),
      p?.rdp?.quality ?? "Automatic",
    ]);
  return after.protocol === "Rdp" && channels(before) !== channels(after);
}

export const RDP_TOOLS_KEY = 2 ** 50;

// A tab may be closed and reopened while its first IPC request is still in flight.
export class SessionStarts {
  private pending = new Map<number, symbol>();

  begin(key: number) {
    if (this.pending.has(key)) return;
    const token = Symbol();
    this.pending.set(key, token);
    const current = () => this.pending.get(key) === token;
    return {
      current,
      finish: () => current() && this.pending.delete(key),
    };
  }

  has(key: number) {
    return this.pending.has(key);
  }

  cancel(profileId: number) {
    this.pending.delete(profileId);
    this.pending.delete(RDP_TOOLS_KEY + profileId);
  }
}

// A power action must always name the same machine as its live tools session.
export function changesRdpTarget(before: Profile | undefined, after: Profile) {
  return (
    before?.protocol === "Rdp" &&
    (after.protocol !== before.protocol ||
      before.host !== after.host ||
      before.port !== after.port ||
      before.username !== after.username ||
      before.wireguard !== after.wireguard ||
      JSON.stringify(before.proxy ?? null) !==
        JSON.stringify(after.proxy ?? null) ||
      JSON.stringify(before.gateways ?? []) !==
        JSON.stringify(after.gateways ?? []))
  );
}
