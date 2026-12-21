import {
  defaultSplitRatios,
  normalizeSplitRatios,
  type SplitRatios,
} from "./workspace-layout.ts";
import { fillPanes } from "./input-policy.ts";
import { connectable, type Profile } from "./types.ts";

export const workspacesStorageKey = "yuuterm.saved-workspaces.v1";
export const WORKSPACE_LIMIT = 32;
export const WORKSPACE_TAB_LIMIT = 64;
export const WORKSPACE_NAME_LIMIT = 64;
export const WORKSPACE_STORAGE_LIMIT = 131072;
const PROFILE_ID_LIMIT = 2 ** 50;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const SIGNATURE = /^[0-9a-f]{16}$/;

export type WorkspaceLayoutCount = 1 | 2 | 4;
export interface WorkspaceTarget {
  profileId: number;
  signature: string;
}
export interface SavedWorkspace {
  id: string;
  name: string;
  updated: number;
  tabs: WorkspaceTarget[];
  panes: (number | null)[];
  layout: WorkspaceLayoutCount;
  focused: number;
  splits: SplitRatios;
  sidebarOpen: boolean;
  sidebarWidth: number;
}
export interface WorkspaceSnapshot {
  open: readonly number[];
  panes: readonly (number | null)[];
  layout: number;
  focused: number;
  splits: SplitRatios;
  sidebarOpen: boolean;
  sidebarWidth: number;
}
export type SkipReason = "missing" | "temporary" | "changed" | "unsupported";
export interface RestorePlan {
  open: number[];
  panes: (number | null)[];
  layout: WorkspaceLayoutCount;
  focused: number;
  splits: SplitRatios;
  sidebarOpen: boolean;
  sidebarWidth: number;
  restored: number[];
  connect: number[];
  skipped: { profileId: number; reason: SkipReason }[];
}

function record(value: unknown): Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}
const validProfileId = (value: unknown): value is number =>
  typeof value === "number" &&
  Number.isSafeInteger(value) &&
  value > 0 &&
  value < PROFILE_ID_LIMIT;
export const validWorkspaceId = (value: unknown): value is string =>
  typeof value === "string" && UUID.test(value);

export function workspaceName(value: string): string {
  return value
    .replace(/[\x00-\x1f\x7f-\x9f]/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, WORKSPACE_NAME_LIMIT)
    .trim();
}

function fnv(text: string, seed: number): string {
  let hash = seed >>> 0;
  for (let i = 0; i < text.length; i++) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 16777619) >>> 0;
  }
  return hash.toString(16).padStart(8, "0");
}

const endpoint = (host: string) => host.trim().toLowerCase();
const sshIdentity = (ssh: {
  auth: string;
  key_file: string;
  agent_pipe: string;
  identity_fingerprint: string;
}) => [ssh.auth, ssh.key_file, ssh.agent_pipe, ssh.identity_fingerprint];

export function targetSignature(
  profile: Profile,
  profiles: readonly Profile[],
): string {
  const ssh = profile.protocol === "Ssh";
  const route = (profile.gateways ?? []).map((g) => {
    if (g.kind === "Manual")
      return [
        "manual",
        endpoint(g.host),
        g.port,
        g.username,
        ...sshIdentity(g),
      ];
    const hop = profiles.find((p) => p.id === g.profile_id);
    return hop
      ? [
          "saved",
          g.profile_id,
          hop.protocol,
          endpoint(hop.host),
          hop.port,
          hop.username,
          ...sshIdentity(hop.ssh),
          hop.ssh.config_host,
          hop.ssh.config_file,
        ]
      : ["missing", g.profile_id];
  });
  const text = JSON.stringify([
    profile.protocol,
    endpoint(profile.host),
    profile.port,
    profile.username,
    profile.protocol === "Local" ? (profile.local?.shell ?? "PowerShell") : "",
    ssh ? [...sshIdentity(profile.ssh), profile.ssh.config_host] : [],
    ssh ? profile.ssh.config_file : "",
    ...(profile.proxy
      ? [
          [
            profile.proxy.kind,
            endpoint(profile.proxy.host),
            profile.proxy.port,
            profile.proxy.authenticate,
          ],
        ]
      : []),
    route,
  ]);
  return fnv(text, 2166136261) + fnv(text, 0x9e3779b9);
}

const layoutCount = (value: unknown): WorkspaceLayoutCount =>
  value === 2 || value === 4 ? value : 1;
const sidebarWidth = (value: unknown) =>
  typeof value === "number" && Number.isFinite(value)
    ? Math.max(200, Math.min(3000, Math.round(value)))
    : 248;

function normalizePanes(value: unknown, tabs: Set<number>): (number | null)[] {
  const out: (number | null)[] = [null, null, null, null];
  if (!Array.isArray(value)) return out;
  value.slice(0, 4).forEach((id, index) => {
    if (validProfileId(id) && tabs.has(id) && !out.includes(id))
      out[index] = id;
  });
  return out;
}

function focusedPane(
  panes: readonly (number | null)[],
  layout: number,
  wanted: unknown,
): number {
  if (
    typeof wanted === "number" &&
    Number.isInteger(wanted) &&
    wanted >= 0 &&
    wanted < layout &&
    panes[wanted] != null
  )
    return wanted;
  const first = panes.slice(0, layout).findIndex((id) => id != null);
  return first < 0 ? 0 : first;
}

export function normalizeWorkspace(value: unknown): SavedWorkspace | null {
  const raw = record(value);
  if (!validWorkspaceId(raw.id) || typeof raw.name !== "string") return null;
  const name = workspaceName(raw.name);
  if (!name || !Array.isArray(raw.tabs)) return null;
  const tabs: WorkspaceTarget[] = [];
  for (const entry of raw.tabs) {
    if (tabs.length >= WORKSPACE_TAB_LIMIT) break;
    const tab = record(entry);
    if (
      validProfileId(tab.profileId) &&
      typeof tab.signature === "string" &&
      SIGNATURE.test(tab.signature) &&
      !tabs.some((t) => t.profileId === tab.profileId)
    )
      tabs.push({ profileId: tab.profileId, signature: tab.signature });
  }
  if (!tabs.length) return null;
  const layout = layoutCount(raw.layout);
  const panes = normalizePanes(
    raw.panes,
    new Set(tabs.map((t) => t.profileId)),
  );
  return {
    id: raw.id.toLowerCase(),
    name,
    updated:
      typeof raw.updated === "number" &&
      Number.isFinite(raw.updated) &&
      raw.updated >= 0
        ? raw.updated
        : 0,
    tabs,
    panes,
    layout,
    focused: focusedPane(panes, layout, raw.focused),
    splits: normalizeSplitRatios(raw.splits),
    sidebarOpen: typeof raw.sidebarOpen === "boolean" ? raw.sidebarOpen : true,
    sidebarWidth: sidebarWidth(raw.sidebarWidth),
  };
}

export function parseWorkspaces(text: string | null): SavedWorkspace[] {
  if (!text || text.length > WORKSPACE_STORAGE_LIMIT) return [];
  try {
    const raw = record(JSON.parse(text));
    if (raw.version !== 1 || !Array.isArray(raw.workspaces)) return [];
    const out: SavedWorkspace[] = [];
    for (const entry of raw.workspaces) {
      if (out.length >= WORKSPACE_LIMIT) break;
      const workspace = normalizeWorkspace(entry);
      if (workspace && !out.some((w) => w.id === workspace.id))
        out.push(workspace);
    }
    return out;
  } catch {
    return [];
  }
}

export function readWorkspaces(
  storage: Pick<Storage, "getItem">,
): SavedWorkspace[] {
  try {
    return parseWorkspaces(storage.getItem(workspacesStorageKey));
  } catch {
    return [];
  }
}

export function serializeWorkspaces(list: readonly SavedWorkspace[]): string {
  if (list.length > WORKSPACE_LIMIT)
    throw Error(`At most ${WORKSPACE_LIMIT} workspaces can be saved.`);
  const text = JSON.stringify({ version: 1, workspaces: list });
  if (text.length > WORKSPACE_STORAGE_LIMIT)
    throw Error("Saved workspaces exceed the local storage limit.");
  return text;
}

export function writeWorkspaces(
  storage: Pick<Storage, "setItem">,
  list: readonly SavedWorkspace[],
) {
  storage.setItem(workspacesStorageKey, serializeWorkspaces(list));
}

export function captureWorkspace(
  id: string,
  name: string,
  snapshot: WorkspaceSnapshot,
  profiles: readonly Profile[],
  now: number,
): SavedWorkspace {
  if (!validWorkspaceId(id)) throw Error("Invalid workspace ID.");
  const clean = workspaceName(name);
  if (!clean) throw Error("Enter a workspace name.");
  const tabs: WorkspaceTarget[] = [];
  for (const profileId of snapshot.open) {
    const profile = profiles.find((p) => p.id === profileId);
    if (
      !profile ||
      profile.temporary ||
      !connectable(profile.protocol) ||
      !validProfileId(profileId) ||
      tabs.some((t) => t.profileId === profileId)
    )
      continue;
    tabs.push({ profileId, signature: targetSignature(profile, profiles) });
  }
  if (!tabs.length)
    throw Error("Open at least one saved session to save a workspace.");
  if (tabs.length > WORKSPACE_TAB_LIMIT)
    throw Error(`A workspace holds at most ${WORKSPACE_TAB_LIMIT} tabs.`);
  const layout = layoutCount(snapshot.layout);
  const panes = normalizePanes(
    snapshot.panes,
    new Set(tabs.map((t) => t.profileId)),
  );
  return {
    id: id.toLowerCase(),
    name: clean,
    updated: now,
    tabs,
    panes,
    layout,
    focused: focusedPane(panes, layout, snapshot.focused),
    splits: normalizeSplitRatios(snapshot.splits ?? defaultSplitRatios()),
    sidebarOpen: snapshot.sidebarOpen,
    sidebarWidth: sidebarWidth(snapshot.sidebarWidth),
  };
}

const sameName = (a: string, b: string) =>
  a.localeCompare(b, undefined, { sensitivity: "accent" }) === 0;

export function addWorkspace(
  list: readonly SavedWorkspace[],
  workspace: SavedWorkspace,
): SavedWorkspace[] {
  if (list.length >= WORKSPACE_LIMIT)
    throw Error(`At most ${WORKSPACE_LIMIT} workspaces can be saved.`);
  if (list.some((w) => w.id === workspace.id))
    throw Error("This workspace already exists.");
  if (list.some((w) => sameName(w.name, workspace.name)))
    throw Error(`A workspace named “${workspace.name}” already exists.`);
  return [...list, workspace];
}

export function replaceWorkspace(
  list: readonly SavedWorkspace[],
  id: string,
  captured: SavedWorkspace,
): SavedWorkspace[] {
  const old = list.find((w) => w.id === id);
  if (!old) throw Error("This workspace no longer exists.");
  return list.map((w) =>
    w.id === id ? { ...captured, id: old.id, name: old.name } : w,
  );
}

export function renameWorkspace(
  list: readonly SavedWorkspace[],
  id: string,
  name: string,
  now: number,
): SavedWorkspace[] {
  const clean = workspaceName(name);
  if (!clean) throw Error("Enter a workspace name.");
  if (!list.some((w) => w.id === id))
    throw Error("This workspace no longer exists.");
  if (list.some((w) => w.id !== id && sameName(w.name, clean)))
    throw Error(`A workspace named “${clean}” already exists.`);
  return list.map((w) =>
    w.id === id ? { ...w, name: clean, updated: now } : w,
  );
}

export function removeWorkspace(
  list: readonly SavedWorkspace[],
  id: string,
): SavedWorkspace[] {
  return list.filter((w) => w.id !== id);
}

export function fitSidebar(width: number, viewportWidth?: number): number {
  if (
    viewportWidth === undefined ||
    !Number.isFinite(viewportWidth) ||
    viewportWidth <= 0
  )
    return width;
  return Math.max(200, Math.min(Math.max(200, viewportWidth - 160), width));
}

export function planRestore(
  workspace: SavedWorkspace,
  current: {
    profiles: readonly Profile[];
    open: readonly number[];
    lives: readonly { profileId: number; finished: boolean }[];
    viewportWidth?: number;
  },
): RestorePlan {
  const restored: number[] = [];
  const skipped: RestorePlan["skipped"] = [];
  for (const tab of workspace.tabs) {
    const profile = current.profiles.find((p) => p.id === tab.profileId);
    const reason: SkipReason | null = !profile
      ? "missing"
      : profile.temporary
        ? "temporary"
        : !connectable(profile.protocol)
          ? "unsupported"
          : targetSignature(profile, current.profiles) !== tab.signature
            ? "changed"
            : null;
    if (reason) skipped.push({ profileId: tab.profileId, reason });
    else restored.push(tab.profileId);
  }
  const kept = new Set(restored);
  const open = [...current.open.filter((id) => !kept.has(id)), ...restored];
  const layout = workspace.layout;
  const saved = workspace.panes.map((id) =>
    id != null && kept.has(id) ? id : null,
  );
  const panes = fillPanes(fillPanes(saved, layout, restored), layout, open);
  const savedFocus = saved[workspace.focused];
  const focused =
    savedFocus != null && panes[workspace.focused] === savedFocus
      ? workspace.focused
      : focusedPane(
          panes.map((id) => (id != null && kept.has(id) ? id : null)),
          layout,
          -1,
        );
  const connect = restored.filter(
    (id) => !current.lives.some((l) => l.profileId === id && !l.finished),
  );
  return {
    open,
    panes,
    layout,
    focused,
    splits: { ...workspace.splits },
    sidebarOpen: workspace.sidebarOpen,
    sidebarWidth: fitSidebar(workspace.sidebarWidth, current.viewportWidth),
    restored,
    connect,
    skipped,
  };
}

export function restoreSummary(name: string, plan: RestorePlan): string {
  if (!plan.restored.length)
    return `Workspace “${name}”: none of its sessions is available any more.`;
  if (!plan.skipped.length) return `Workspace “${name}” restored.`;
  const counts = new Map<SkipReason, number>();
  plan.skipped.forEach((s) =>
    counts.set(s.reason, (counts.get(s.reason) ?? 0) + 1),
  );
  const label: Record<SkipReason, string> = {
    missing: "deleted",
    temporary: "temporary",
    changed: "changed target",
    unsupported: "unsupported",
  };
  const details = [...counts]
    .map(([reason, count]) => `${count} ${label[reason]}`)
    .join(", ");
  return `Workspace “${name}” restored; skipped ${plan.skipped.length} session${plan.skipped.length === 1 ? "" : "s"} (${details}).`;
}
