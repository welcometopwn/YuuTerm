import { test } from "node:test";
import assert from "node:assert/strict";
import { choice, initial } from "../ui/chat-default.ts";
test("Chat defaults retain only provider, model and the local port", () => {
  const tab = {
    provider: "local" as const,
    model: " example ",
    port: 1234,
    draft: "private",
    ids: [1],
    lines: ["history"],
  };
  assert.deepEqual(choice(tab), {
    provider: "local",
    model: "example",
    port: 1234,
  });
  assert.deepEqual(choice({ ...tab, provider: "codex", model: "" }), {
    ...initial,
    provider: "codex",
  });
});
test("Invalid models and local ports cannot be saved as defaults", () => {
  for (const port of [0, 1.5, 65536])
    assert.equal(
      choice({ ...initial, provider: "local", port, model: "test" }),
      null,
    );
  for (const model of [" ", "-option", "x".repeat(161)])
    assert.equal(choice({ ...initial, provider: "openai", model }), null);
  assert.equal(choice({ ...initial, provider: "constructor" as never }), null);
});

import {
  apiProvider,
  normalizeBase,
  sameEndpoint,
} from "../ui/chat-default.ts";
test("Compatible profiles only accept HTTPS base URLs", () => {
  assert.equal(
    normalizeBase(" https://api.example.org/v1/ "),
    "https://api.example.org/v1",
  );
  assert.equal(normalizeBase("https://example.org"), "https://example.org/");
  for (const bad of [
    "http://example.org",
    "https://user@example.org",
    "https://example.org/?token=x",
    "https://example.org/#a",
    "https://example.org/models",
    "https://example.org/v1/chat/completions/",
  ])
    assert.equal(normalizeBase(bad), "");
});
test("Model preferences and request identities stay separate for each profile", () => {
  const profile = {
    id: "a".repeat(32),
    name: "Example",
    base: "https://example.org/v1",
  };
  const a = {
    ...initial,
    provider: "custom" as const,
    profile: profile.id,
    model: "my-model",
  };
  assert.deepEqual(choice({ ...a }), a);
  assert.equal(choice({ ...a, profile: undefined }), null);
  assert.equal(sameEndpoint(a, { ...a, profile: "b".repeat(32) }), false);
  assert.deepEqual(apiProvider("custom", profile), {
    custom: { id: profile.id, base: profile.base },
  });
});
