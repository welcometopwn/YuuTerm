import { test } from "node:test";
import assert from "node:assert/strict";
import {
  addWorkspace,
  captureWorkspace,
  fitSidebar,
  normalizeWorkspace,
  parseWorkspaces,
  planRestore,
  readWorkspaces,
  removeWorkspace,
  renameWorkspace,
  replaceWorkspace,
  restoreSummary,
  serializeWorkspaces,
  targetSignature,
  workspaceName,
  workspacesStorageKey,
  writeWorkspaces,
  WORKSPACE_LIMIT,
  WORKSPACE_NAME_LIMIT,
  WORKSPACE_STORAGE_LIMIT,
  WORKSPACE_TAB_LIMIT,
  type SavedWorkspace,
  type WorkspaceSnapshot,
} from "../ui/saved-workspaces.ts";
import { blankProfile, type Profile } from "../ui/types.ts";

const ID_A = "0b6d0c3e-8a3c-4f57-9d27-4c1d1fb6c001";
const ID_B = "0b6d0c3e-8a3c-4f57-9d27-4c1d1fb6c002";
const uuid = (n: number) =>
  `00000000-0000-4000-8000-${n.toString(16).padStart(12, "0")}`;
const profile = (id: number, patch: Partial<Profile> = {}): Profile => ({
  ...blankProfile(),
  id,
  name: `Fixture ${id}`,
  host: `fixture-${id}.invalid`,
  username: "fixture",
  ...patch,
});
const profiles = [1, 2, 3, 4].map((id) => profile(id));
const snapshot = (
  patch: Partial<WorkspaceSnapshot> = {},
): WorkspaceSnapshot => ({
  open: [1, 2, 3, 4],
  panes: [3, 1, 4, 2],
  layout: 4,
  focused: 2,
  splits: { two: 0.3, four: 0.6, left: 0.25, right: 0.7 },
  sidebarOpen: false,
  sidebarWidth: 420,
  ...patch,
});
const memory = () => {
  const data = new Map<string, string>();
  return {
    data,
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => void data.set(key, value),
  };
};

test("a captured workspace survives storage and restores tabs, panes, focus, splits and sidebar", () => {
  const saved = captureWorkspace(
    ID_A,
    "  Quad\tview ",
    snapshot(),
    profiles,
    5,
  );
  assert.equal(saved.name, "Quad view");
  assert.deepEqual(
    saved.tabs.map((t) => t.profileId),
    [1, 2, 3, 4],
  );
  const storage = memory();
  writeWorkspaces(storage, [saved]);
  assert.ok(storage.data.has(workspacesStorageKey));
  const [loaded] = readWorkspaces(storage);
  assert.deepEqual(loaded, saved);
  const plan = planRestore(loaded, { profiles, open: [], lives: [] });
  assert.deepEqual(plan.open, [1, 2, 3, 4]);
  assert.deepEqual(plan.panes, [3, 1, 4, 2]);
  assert.equal(plan.layout, 4);
  assert.equal(plan.focused, 2);
  assert.deepEqual(plan.splits, {
    two: 0.3,
    four: 0.6,
    left: 0.25,
    right: 0.7,
  });
  assert.equal(plan.sidebarOpen, false);
  assert.equal(plan.sidebarWidth, 420);
  assert.deepEqual(plan.connect, [1, 2, 3, 4]);
  assert.deepEqual(plan.skipped, []);
});

test("restore keeps unrelated tabs and reuses live sessions without reconnecting them", () => {
  const all = [...profiles, profile(7), profile(8)];
  const saved = captureWorkspace(
    ID_A,
    "Pair",
    snapshot({
      open: [2, 1],
      panes: [2, 1, null, null],
      layout: 2,
      focused: 1,
    }),
    all,
    1,
  );
  const plan = planRestore(saved, {
    profiles: all,
    open: [7, 1, 8],
    lives: [
      { profileId: 1, finished: false },
      { profileId: 2, finished: true },
      { profileId: 7, finished: false },
    ],
  });
  assert.deepEqual(plan.open, [7, 8, 2, 1]);
  assert.deepEqual(plan.panes.slice(0, 2), [2, 1]);
  assert.equal(plan.focused, 1);
  assert.deepEqual(plan.connect, [2]);
  const again = planRestore(saved, {
    profiles: all,
    open: plan.open,
    lives: [
      { profileId: 1, finished: false },
      { profileId: 2, finished: false },
      { profileId: 7, finished: false },
    ],
  });
  assert.deepEqual(again.open, plan.open);
  assert.deepEqual(again.panes, plan.panes);
  assert.deepEqual(again.connect, []);
});

test("stale, temporary and changed targets are skipped and reported", () => {
  const saved = captureWorkspace(ID_A, "Mixed", snapshot(), profiles, 1);
  const now = [
    profile(1),
    profile(2, { host: "elsewhere.invalid" }),
    profile(3, { temporary: true }),
  ];
  const plan = planRestore(saved, { profiles: now, open: [9], lives: [] });
  assert.deepEqual(plan.restored, [1]);
  assert.deepEqual(plan.open, [9, 1]);
  assert.deepEqual(
    plan.skipped.map((s) => [s.profileId, s.reason]),
    [
      [2, "changed"],
      [3, "temporary"],
      [4, "missing"],
    ],
  );
  assert.ok(!plan.panes.includes(2) && !plan.panes.includes(4));
  assert.equal(plan.panes[plan.focused], 1);
  assert.match(restoreSummary("Mixed", plan), /skipped 3 sessions/);
  const none = planRestore(saved, { profiles: [], open: [5], lives: [] });
  assert.deepEqual(none.restored, []);
  assert.deepEqual(none.connect, []);
  assert.match(restoreSummary("Mixed", none), /none of its sessions/);
});

test("target signatures change with the endpoint but not with cosmetic fields", () => {
  const base = profile(1);
  const sign = (p: Profile, all: Profile[] = profiles) =>
    targetSignature(p, all);
  assert.equal(
    sign(base),
    sign({ ...base, name: "Renamed", icon: "x", group: "G" }),
  );
  for (const changed of [
    { host: "other.invalid" },
    { port: 2222 },
    { username: "other" },
    { protocol: "Telnet" as const },
    { gateways: [{ kind: "Saved" as const, profile_id: 2 }] },
  ])
    assert.notEqual(sign(base), sign({ ...base, ...changed }));
  assert.match(sign(base), /^[0-9a-f]{16}$/);
});

test("target signatures include authentication settings and the SSH config path", () => {
  const base = profile(1);
  const sign = (p: Profile) => targetSignature(p, profiles);
  for (const ssh of [
    { auth: "KeyFile" as const },
    { key_file: "C:/keys/other" },
    { identity_fingerprint: "SHA256:other" },
    { agent_pipe: "\\\\.\\pipe\\other" },
    { config_host: "alias" },
    { config_file: "C:/ssh/other_config" },
  ])
    assert.notEqual(
      sign(base),
      sign({ ...base, ssh: { ...base.ssh, ...ssh } }),
      JSON.stringify(ssh),
    );
});

test("saved gateways are resolved, so a changed or replaced jump host changes the signature", () => {
  const hop = profile(2, { host: "jump.invalid" });
  const target = profile(1, {
    gateways: [{ kind: "Saved", profile_id: 2 }],
  });
  const before = targetSignature(target, [target, hop]);
  assert.equal(
    before,
    targetSignature(target, [target, { ...hop, name: "J" }]),
  );
  for (const replaced of [
    { ...hop, host: "other-jump.invalid" },
    { ...hop, port: 2200 },
    { ...hop, username: "other" },
    { ...hop, ssh: { ...hop.ssh, auth: "KeyFile" as const } },
    { ...hop, ssh: { ...hop.ssh, config_file: "C:/ssh/jump" } },
  ])
    assert.notEqual(before, targetSignature(target, [target, replaced]));
  assert.notEqual(before, targetSignature(target, [target]));
  const manual = (patch: Record<string, unknown>) =>
    targetSignature(
      profile(1, {
        gateways: [
          {
            kind: "Manual",
            host: "jump.invalid",
            port: 22,
            username: "fixture",
            auth: "WindowsAgent",
            key_file: "",
            agent_pipe: "",
            identity_fingerprint: "",
            ...patch,
          },
        ],
      }),
      profiles,
    );
  assert.notEqual(manual({}), manual({ auth: "KeyFile" }));
  assert.notEqual(manual({}), manual({ key_file: "C:/keys/jump" }));
  const saved = captureWorkspace(
    ID_A,
    "Jumped",
    snapshot({ open: [1], panes: [1, null, null, null], layout: 1 }),
    [target, hop],
    1,
  );
  const plan = planRestore(saved, {
    profiles: [target, { ...hop, host: "other-jump.invalid" }],
    open: [],
    lives: [],
  });
  assert.deepEqual(plan.skipped, [{ profileId: 1, reason: "changed" }]);
});

test("RDP, VNC and Telnet restore skip a changed SSH gateway", () => {
  for (const protocol of ["Rdp", "Vnc", "Telnet"] as const) {
    const target = profile(1, {
      protocol,
      gateways: [{ kind: "Saved", profile_id: 2 }],
    });
    const hop = profile(2);
    const saved = captureWorkspace(
      ID_A,
      "Routed",
      snapshot({ open: [1] }),
      [target, hop],
      1,
    );
    const plan = planRestore(saved, {
      profiles: [target, { ...hop, host: "other-jump.invalid" }],
      open: [],
      lives: [],
    });
    assert.deepEqual(plan.connect, []);
    assert.deepEqual(plan.skipped, [{ profileId: 1, reason: "changed" }]);
  }
});

test("a reused profile ID with other authentication is treated as a changed target", () => {
  const saved = captureWorkspace(ID_A, "Reuse", snapshot(), profiles, 1);
  const reused = profiles.map((p) =>
    p.id === 4
      ? { ...profile(4), ssh: { ...p.ssh, auth: "Password" as const } }
      : p,
  );
  const plan = planRestore(saved, { profiles: reused, open: [], lives: [] });
  assert.deepEqual(plan.skipped, [{ profileId: 4, reason: "changed" }]);
});

test("restored sidebar width fits the current window", () => {
  const saved = captureWorkspace(
    ID_A,
    "Wide",
    snapshot({ sidebarWidth: 1800 }),
    profiles,
    1,
  );
  const at = (viewportWidth?: number) =>
    planRestore(saved, { profiles, open: [], lives: [], viewportWidth })
      .sidebarWidth;
  assert.equal(at(), 1800);
  assert.equal(at(3840), 1800);
  assert.equal(at(1000), 840);
  assert.equal(at(300), 200);
  assert.equal(at(Number.NaN), 1800);
  assert.equal(fitSidebar(150, 1000), 200);
});

test("capturing ignores quick-connect and closed profiles and refuses empty workspaces", () => {
  const all = [...profiles, profile(5, { temporary: true })];
  const saved = captureWorkspace(
    ID_A,
    "Without quick",
    snapshot({ open: [5, 1, 99], panes: [5, 1, 99, null], focused: 0 }),
    all,
    1,
  );
  assert.deepEqual(
    saved.tabs.map((t) => t.profileId),
    [1],
  );
  assert.deepEqual(saved.panes, [null, 1, null, null]);
  assert.equal(saved.focused, 1);
  assert.throws(
    () => captureWorkspace(ID_A, "Empty", snapshot({ open: [5] }), all, 1),
    /at least one saved session/,
  );
  assert.throws(
    () => captureWorkspace(ID_A, "  \n ", snapshot(), all, 1),
    /name/,
  );
  assert.throws(
    () => captureWorkspace("not-a-uuid", "X", snapshot(), all, 1),
    /ID/,
  );
});

test("save, update, rename and delete keep identities and refuse duplicate names", () => {
  const a = captureWorkspace(ID_A, "Alpha", snapshot(), profiles, 1);
  const b = captureWorkspace(
    ID_B,
    "Beta",
    snapshot({ open: [1], panes: [1, null, null, null], layout: 1 }),
    profiles,
    2,
  );
  let list = addWorkspace(addWorkspace([], a), b);
  assert.throws(
    () => addWorkspace(list, { ...b, id: uuid(9), name: "alpha" }),
    /already exists/,
  );
  assert.throws(() => addWorkspace(list, b), /already exists/);
  const changed = captureWorkspace(
    uuid(77),
    "ignored",
    snapshot({ layout: 2, panes: [4, 3, null, null] }),
    profiles,
    3,
  );
  list = replaceWorkspace(list, ID_A, changed);
  assert.equal(list[0].id, ID_A);
  assert.equal(list[0].name, "Alpha");
  assert.equal(list[0].layout, 2);
  assert.throws(
    () => renameWorkspace(list, ID_B, "ALPHA", 4),
    /already exists/,
  );
  list = renameWorkspace(list, ID_B, " Gamma ", 4);
  assert.equal(list[1].name, "Gamma");
  assert.equal(list[1].id, ID_B);
  assert.throws(
    () => replaceWorkspace(list, uuid(55), changed),
    /no longer exists/,
  );
  list = removeWorkspace(list, ID_A);
  assert.deepEqual(
    list.map((w) => w.id),
    [ID_B],
  );
});

test("storage is versioned and bounded; damaged entries are dropped without failing", () => {
  const good = captureWorkspace(ID_A, "Good", snapshot(), profiles, 1);
  for (const text of [
    null,
    "{",
    "[]",
    "null",
    JSON.stringify({ version: 2, workspaces: [good] }),
    JSON.stringify({ version: 1, workspaces: "x" }),
    " ".repeat(WORKSPACE_STORAGE_LIMIT + 1),
  ])
    assert.deepEqual(parseWorkspaces(text), []);
  assert.deepEqual(
    readWorkspaces({
      getItem() {
        throw Error("storage unavailable");
      },
    }),
    [],
  );
  const mixed = parseWorkspaces(
    JSON.stringify({
      version: 1,
      workspaces: [
        good,
        { ...good },
        { ...good, id: "../../etc" },
        { ...good, id: ID_B, name: "\n\t" },
        { ...good, id: uuid(3), tabs: [] },
        { ...good, id: uuid(4), tabs: [{ profileId: -1, signature: "x" }] },
      ],
    }),
  );
  assert.deepEqual(
    mixed.map((w) => w.id),
    [ID_A],
  );
  const many = Array.from({ length: WORKSPACE_LIMIT + 5 }, (_, i) => ({
    ...good,
    id: uuid(i + 1),
    name: `W${i}`,
  }));
  assert.equal(
    parseWorkspaces(JSON.stringify({ version: 1, workspaces: many })).length,
    WORKSPACE_LIMIT,
  );
  assert.throws(() => serializeWorkspaces(many as SavedWorkspace[]), /At most/);
  const full = many.slice(0, WORKSPACE_LIMIT) as SavedWorkspace[];
  assert.throws(
    () => addWorkspace(full, { ...good, id: uuid(999), name: "One more" }),
    /At most/,
  );
});

test("individual workspaces normalize sizes, layouts, panes and names", () => {
  const signature = "0123456789abcdef";
  const tabs = Array.from({ length: WORKSPACE_TAB_LIMIT + 10 }, (_, i) => ({
    profileId: i + 1,
    signature,
  }));
  const w = normalizeWorkspace({
    id: ID_A.toUpperCase(),
    name: "x".repeat(500),
    updated: -4,
    tabs: [...tabs, { profileId: 1, signature }],
    panes: [1, 1, 999, "2", 5, 6],
    layout: 3,
    focused: 3,
    splits: { two: 5, four: -1, left: Number.NaN, right: 0.4 },
    sidebarOpen: "no",
    sidebarWidth: 1e9,
  })!;
  assert.equal(w.id, ID_A);
  assert.equal(w.name.length, WORKSPACE_NAME_LIMIT);
  assert.equal(w.updated, 0);
  assert.equal(w.tabs.length, WORKSPACE_TAB_LIMIT);
  assert.deepEqual(w.panes, [1, null, null, null]);
  assert.equal(w.layout, 1);
  assert.equal(w.focused, 0);
  assert.deepEqual(w.splits, { two: 0.9, four: 0.1, left: 0.5, right: 0.4 });
  assert.equal(w.sidebarOpen, true);
  assert.equal(w.sidebarWidth, 3000);
  assert.equal(workspaceName("a\u0000b\u009fc"), "a b c");
  assert.throws(
    () =>
      captureWorkspace(
        ID_A,
        "Many",
        snapshot({ open: tabs.map((t) => t.profileId) }),
        tabs.map((t) => profile(t.profileId)),
        1,
      ),
    /at most/,
  );
});
