import { test } from "node:test";
import assert from "node:assert/strict";
import { autoKey, copyRoute, type Route } from "../ui/network-presets.ts";

test("applying a route copies settings without saved password identities", () => {
  const route: Route = {
    wireguard: "Lab",
    proxy: {
      kind: "Socks5",
      host: "proxy.test",
      port: 1080,
      authenticate: true,
    },
    gateways: [
      { kind: "Saved", profile_id: 2 },
      {
        kind: "Manual",
        host: "gateway.test",
        username: "tester",
        port: 22,
        auth: "Password",
        credential_id: "private-reference",
        agent_pipe: "",
        identity_fingerprint: "",
        key_file: "",
      },
    ],
  };
  const copy = copyRoute(route);
  assert.equal(copy.wireguard, "Lab");
  assert.equal(JSON.stringify(copy).includes("private-reference"), false);
  assert.deepEqual(copy.gateways?.[0], route.gateways?.[0]);
  copy.proxy!.host = "new.test";
  assert.equal(route.proxy?.host, "proxy.test");
  assert.deepEqual(copyRoute({}), {
    wireguard: undefined,
    proxy: undefined,
    gateways: [],
  });
});

test("automatic tunnel activation is per Windows service name", () => {
  assert.equal(autoKey("LAB"), autoKey("lab"));
  assert.notEqual(autoKey("office"), autoKey("lab"));
});
