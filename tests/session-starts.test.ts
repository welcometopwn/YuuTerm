import { test } from "node:test";
import assert from "node:assert/strict";
import {
  SessionStarts,
  RDP_TOOLS_KEY,
  changesRdpTarget,
  needsRdpReconnect,
} from "../ui/session-starts.ts";
import { blankProfile } from "../ui/types.ts";

test("closing a tab invalidates starts for the desktop and its tools only", () => {
  const starts = new SessionStarts();
  const desktop = starts.begin(1)!;
  const tools = starts.begin(RDP_TOOLS_KEY + 1)!;
  const other = starts.begin(2)!;
  assert.equal(starts.begin(1), undefined);
  starts.cancel(1);
  assert.equal(desktop.current(), false);
  assert.equal(tools.current(), false);
  assert.equal(other.current(), true);
  const reopened = starts.begin(1)!;
  assert.equal(desktop.finish(), false);
  assert.equal(reopened.current(), true);
  assert.equal(reopened.finish(), true);
  assert.equal(starts.has(1), false);
});

test("closing only tools leaves the desktop request intact", () => {
  const starts = new SessionStarts();
  const desktop = starts.begin(4)!;
  const tools = starts.begin(RDP_TOOLS_KEY + 4)!;
  starts.cancel(RDP_TOOLS_KEY + 4);
  assert.equal(desktop.current(), true);
  assert.equal(tools.current(), false);
});

test("RDP target changes are distinct from presentation and clipboard edits", () => {
  const p = {
    ...blankProfile(),
    protocol: "Rdp" as const,
    host: "a.invalid",
    port: 3389,
  };
  for (const change of [
    { host: "b.invalid" },
    { username: "another" },
    { port: 3390 },
    { protocol: "Ssh" as const },
    {
      proxy: {
        kind: "Socks5" as const,
        host: "proxy.invalid",
        port: 1080,
        authenticate: false,
      },
    },
    { gateways: [{ kind: "Saved" as const, profile_id: 3 }] },
  ]) {
    assert.equal(changesRdpTarget(p, { ...p, ...change }), true);
  }
  assert.equal(
    changesRdpTarget(p, {
      ...p,
      name: "New",
      rdp: { ...p.rdp, clipboard: false },
    }),
    false,
  );
});

test("only negotiated RDP channels reconnect a running desktop", () => {
  const p = {
    ...blankProfile(),
    protocol: "Rdp" as const,
    host: "a.invalid",
    rdp: { clipboard: true, audio: "Off" as const },
  };
  const rdp = (extra: object) => ({ ...p, rdp: { ...p.rdp, ...extra } });
  assert.equal(needsRdpReconnect(p, p), false);
  assert.equal(
    needsRdpReconnect(p, rdp({ drives: [], quality: "Automatic" })),
    false,
  );
  assert.equal(
    needsRdpReconnect(
      p,
      rdp({ tools_username: "admin", tools_auto_connect: true }),
    ),
    false,
  );
  assert.equal(
    needsRdpReconnect(rdp({ drives: ["C", "D"] }), rdp({ drives: ["D", "C"] })),
    false,
  );
  assert.equal(needsRdpReconnect(rdp({ drives: ["C"] }), p), true);
  assert.equal(needsRdpReconnect(p, rdp({ quality: "Slow" })), true);
  assert.equal(needsRdpReconnect(p, rdp({ clipboard: false })), true);
  assert.equal(
    needsRdpReconnect(p, {
      ...rdp({ quality: "Slow" }),
      protocol: "Ssh" as const,
    }),
    false,
  );
});
