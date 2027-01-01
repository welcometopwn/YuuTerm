import { invoke } from "@tauri-apps/api/core";
import type { AiStatus } from "./ai-access";

export async function checkAiAccess(
  until: (p: () => boolean | Promise<boolean>, label: string) => Promise<void>,
  checks: string[],
) {
  const pane = () =>
    document.querySelector<HTMLElement>('.pane[data-profile-id="1"]')!;
  const dialog = () =>
    [...document.querySelectorAll<HTMLElement>("dialog[open]")].at(-1);
  const button = (text: string) =>
    [...(dialog()?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find(
      (b) => b.textContent?.trim() === text,
    );
  const still = async (name: string) => {
    await new Promise((r) => setTimeout(r, 250));
    await invoke("capture_still", { name });
    await new Promise((r) => setTimeout(r, 1200));
  };
  const opener = () =>
    pane().querySelector<HTMLButtonElement>('button[aria-label="AI access"]');
  const asked = (command: string) =>
    dialog()?.querySelector(".ai-command")?.textContent === command;

  await until(() => !!pane(), "Session pane is open");
  if (opener()) throw Error("AI access is offered before it is turned on");
  document
    .querySelector<HTMLButtonElement>('button[aria-label="Settings"]')!
    .click();
  await until(
    () => !!document.getElementById("settings-tab-ai"),
    "Settings list AI access",
  );
  document.getElementById("settings-tab-ai")!.click();
  const toggle = document.querySelector<HTMLInputElement>(
    "#settings-panel-ai input[role=switch]",
  )!;
  if (toggle.checked) throw Error("AI access must be off by default");
  toggle.click();
  await until(
    () =>
      !!document
        .querySelector("#settings-panel-ai pre")
        ?.textContent?.includes("yuuterm-mcp.exe"),
    "Settings show the tool setup",
  );
  await still("ai-settings");
  button("Save settings")!.click();
  await until(() => !!opener() && !dialog(), "AI button appears after saving");
  await new Promise((r) => setTimeout(r, 1500));
  opener()!.click();
  await until(() => !!button("Share session"), "Sharing asks first");
  const mode = () =>
    dialog()?.querySelector<HTMLSelectElement>(".ai-command-mode select")!;
  const choose = (value: string) => {
    mode().value = value;
    mode().dispatchEvent(new Event("change", { bubbles: true }));
  };
  if (mode().value !== "ask") throw Error("Unexpected default command policy");
  await still("ai-share");
  const toggleRead = async (name: string) => {
    dialog()!.querySelector<HTMLInputElement>(`input[name="${name}"]`)!.click();
    await new Promise((resolve) => setTimeout(resolve, 50));
  };
  choose("off");
  await toggleRead("files");
  await toggleRead("statistics");

  button("Share session")!.click();
  await until(
    () => !!document.querySelector('.tab[data-tab-id="1"] .tab-ai'),
    "The shared tab is marked",
  );
  const latestDone = async (action: string) => {
    const latest = (await invoke<AiStatus>("ai_status")).shares[0]?.activity[0];
    return (
      latest?.action === action &&
      latest.result !== "Reading" &&
      latest.result !== "Running" &&
      latest.result !== "Waiting for you"
    );
  };
  await until(() => latestDone("Read terminal"), "Terminal-only sharing works");
  opener()!.click();
  await until(() => !!mode(), "Edit permissions");
  await toggleRead("files");
  await toggleRead("statistics");
  choose("bypass");
  await until(
    () => !!dialog()?.querySelector(".ai-always"),
    "Bypass mode warns before saving",
  );
  await still("ai-permissions");
  button("Save permissions")!.click();
  await until(
    () => latestDone("Run command"),
    "Bypass mode works before the first approval",
  );
  if (dialog()) throw Error("Bypass mode prompted");
  opener()!.click();
  await until(() => !!mode(), "Return to approval mode");
  choose("ask");
  await until(() => !!button("Save permissions"), "Command policy can change");
  button("Save permissions")!.click();
  await until(() => asked("fixture-run allowed"), "First command asks");
  if (document.activeElement !== button("Deny"))
    throw Error("Deny must have the focus");
  await still("ai-approval");
  button("Allow")!.click();
  await until(() => asked("fixture-run denied"), "Second command asks again");
  button("Deny")!.click();
  await until(() => asked("fixture-run cancelled"), "Third command asks");
  await until(
    () => asked("fixture-run always") || !dialog(),
    "A cancelled request disappears",
  );
  await until(() => asked("fixture-run always"), "Fourth command asks");
  dialog()!.querySelector<HTMLInputElement>("input[type=checkbox]")!.click();
  await until(
    () => !!dialog()?.querySelector(".warning"),
    "Allowing everything shows a warning",
  );
  button("Allow")!.click();
  await until(() => !dialog(), "Approval closes");
  await until(async () => {
    const status = await invoke<AiStatus>("ai_status");
    const latest = status.shares[0]?.activity[0];
    return latest?.detail === "fixture-run hang" && latest.result === "Running";
  }, "Later commands run without asking");
  if (dialog()) throw Error("An allowed session asked again");
  opener()!.click();
  await until(
    () =>
      !!dialog()?.querySelector(".ai-always") &&
      (dialog()?.querySelectorAll(".ai-activity li").length ?? 0) >= 9,
    "Activity lists every request",
  );
  await still("ai-activity");
  button("Stop sharing")!.click();
  await until(
    () => !dialog() && !document.querySelector(".tab-ai"),
    "Stop sharing removes the mark",
  );
  await new Promise((r) => setTimeout(r, 2500));
  const chat = document.querySelector<HTMLButtonElement>(
    '.workspace-actions [aria-label="AI chat"]',
  )!;
  chat.click();
  await until(
    () => !!document.querySelector(".chat-pane textarea"),
    "Chat opens beside the terminal",
  );
  await until(
    () => chat.getAttribute("aria-pressed") === "true",
    "Chat toggle shows the active panel",
  );
  if (document.querySelector(".chat-shares button"))
    throw Error("Revoked share visible in chat");
  const bar = chat.closest<HTMLElement>(".workspace-bar")!;
  try {
    for (const width of [160, 320, 620]) {
      bar.style.width = width + "px";
      const bounds = bar.getBoundingClientRect();
      for (const action of bar.querySelectorAll(
        ".top-actions > button, .workspace-actions > button, .view-menu > summary",
      )) {
        const rect = action.getBoundingClientRect();
        if (
          rect.left < bounds.left ||
          rect.right > bounds.right ||
          rect.bottom > bounds.bottom ||
          !rect.width
        )
          throw Error("Toolbar action clipped at " + width + "px");
      }
    }
    checks.push("Toolbar buttons fit at 160, 320 and 620 px");
  } finally {
    bar.style.removeProperty("width");
  }
  chat.click();
  await until(
    () =>
      !document.querySelector(".chat-pane") &&
      chat.getAttribute("aria-pressed") === "false",
    "Toolbar hides chat and clears its highlight",
  );
  window.dispatchEvent(
    new CustomEvent("open-chat", {
      detail: "How can I check free disk space on this server?",
    }),
  );
  await until(
    () =>
      document
        .querySelector<HTMLTextAreaElement>(".chat-pane textarea")
        ?.value.includes("disk space") === true,
    "Selection stays in the draft",
  );
  await until(
    () => chat.getAttribute("aria-pressed") === "true",
    "Terminal selection activates the chat toggle",
  );
  const picker = document.querySelector<HTMLSelectElement>(
    '[aria-label="Chat model"]',
  )!;
  for (const [id, title] of [
    ["claude-opus-5-5", "Opus 5.5"],
    ["claude-sonnet-5-6", "Sonnet 5.6"],
    ["claude-sonnet-5-5", "Sonnet 5.5"],
    ["claude-opus-5-6", "Opus 5.6"],
  ]) {
    picker.value = id;
    picker.dispatchEvent(new Event("change", { bubbles: true }));
    await until(
      () =>
        picker.title === id && picker.selectedOptions[0]?.textContent === title,
      "Claude Code selects " + title,
    );
  }
  document.querySelector<HTMLButtonElement>(".chat-default")!.click();
  const { readDefault } = await import("./chat-default");
  await until(
    () => readDefault().model === "claude-opus-5-6",
    "Star preserves the pinned Claude model ID",
  );
  await still("chat-native");
  picker.value = picker.querySelector<HTMLOptionElement>(
    'option[data-action="custom"]',
  )!.value;
  picker.dispatchEvent(new Event("change", { bubbles: true }));
  await until(
    () => !!document.querySelector('[aria-label="Model ID"]'),
    "Enter a custom model ID",
  );
  if (!picker.isConnected)
    throw new Error("Custom entry removed the model dropdown");
  picker.value = "opus";
  picker.dispatchEvent(new Event("change", { bubbles: true }));
  await until(
    () =>
      picker.title === "opus" &&
      !document.querySelector('[aria-label="Model ID"]'),
    "Return to the list directly",
  );
  opener()!.click();
  await until(
    () => !!button("Share session"),
    "Share the loopback session for chat",
  );
  choose("ask");
  button("Share session")!.click();
  const share = () =>
    document.querySelector<HTMLButtonElement>(".chat-shares button");
  await until(() => !!share(), "Shared session is available for chat");
  const provider = document.querySelector<HTMLSelectElement>(
    '[aria-label="Chat provider"]',
  )!;
  function setField(label: string, value: string) {
    const el = document.querySelector<HTMLInputElement | HTMLTextAreaElement>(
      '[aria-label="' + label + '"]',
    )!;
    const setter = Object.getOwnPropertyDescriptor(
      Object.getPrototypeOf(el),
      "value",
    )!.set!;
    setter.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
  }
  const port = await invoke<number>("capture_chat_port");

  const control = (label: string) =>
    document.querySelector<HTMLButtonElement>(
      '.chat-pane button[aria-label="' + label + '"]',
    )!;
  const model = () =>
    document.querySelector<HTMLSelectElement>('[aria-label="Chat model"]')!;
  provider.value = "custom";
  provider.dispatchEvent(new Event("change", { bubbles: true }));
  await until(
    () => !!document.querySelector(".chat-provider"),
    "Custom provider form",
  );
  const fields = document.querySelectorAll<HTMLInputElement>(
    ".chat-provider input",
  );
  for (const [i, value] of [
    "Example API",
    "https://api.example.org/v1",
  ].entries()) {
    Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    )!.set!.call(fields[i], value);
    fields[i].dispatchEvent(new Event("input", { bubbles: true }));
  }
  await until(
    () => !!document.querySelector(".chat-provider button:enabled"),
    "Valid custom API base",
  );
  document.querySelector<HTMLButtonElement>(".chat-provider button")!.click();
  await until(
    () => !!model()?.querySelector('option[value="alternate"]'),
    "Automatically list models for a compatible profile",
  );
  document
    .querySelector<HTMLButtonElement>(".chat-model button:not(.icon)")!
    .click();
  await until(
    () =>
      !!document
        .querySelector(".chat-model [role=status]")
        ?.textContent?.includes("Connected"),
    "Test compatible model endpoint",
  );
  model().value = "fixture";
  model().dispatchEvent(new Event("change", { bubbles: true }));
  await until(() => !control("Favorite model").disabled, "Favorite control");
  control("Favorite model").click();
  await until(
    () => !!model().querySelector('optgroup[label="Favorites"]'),
    "Favorite model group",
  );
  control("Set as default for new chats").click();
  await until(
    () =>
      readDefault().profile === provider.value &&
      readDefault().model === "fixture",
    "Restore custom provider default",
  );
  document.querySelector<HTMLElement>(".chat-keys summary")!.click();
  await still("chat-compatible-native");
  document.querySelector<HTMLElement>(".chat-keys summary")!.click();
  provider.value = "local";
  provider.dispatchEvent(new Event("change", { bubbles: true }));
  await until(
    () => !!document.querySelector('[aria-label="Local port"]'),
    "Local model controls",
  );
  if (model().querySelector('optgroup[label="Favorites"]'))
    throw new Error("Favorites leaked across providers");
  share()!.click();
  setField("Local port", String(port));
  const tabs = () =>
    document.querySelectorAll<HTMLButtonElement>('.chat-tabs [role="tab"]');
  await until(
    () => !control("Load models").disabled,
    "Model list is available",
  );
  model().value = model().querySelector<HTMLOptionElement>(
    'option[data-action="load"]',
  )!.value;
  model().dispatchEvent(new Event("change", { bubbles: true }));
  await until(
    () => Array.from(model().options).some((o) => o.value === "fixture"),
    "Discover local model IDs without sending a message",
  );
  model().value = "fixture";
  model().dispatchEvent(new Event("change", { bubbles: true }));
  await until(
    () => !control("Set as default for new chats").disabled,
    "Selected model can be saved",
  );
  control("Set as default for new chats").click();
  await until(
    () =>
      control("Set as default for new chats").getAttribute("aria-pressed") ===
      "true",
    "Default model saved",
  );
  if (readDefault().model !== "fixture" || readDefault().port !== port)
    throw Error("Saved default did not reload");
  setField("Message", "Run fixture-run allowed and explain the result.");
  await until(
    () =>
      !!document.querySelector(
        '.chat-pane button[title="Send message"]:enabled',
      ),
    "Message ready",
  );
  if (provider.value !== "local") throw Error("Expected local provider");
  document
    .querySelector<HTMLButtonElement>(
      '.chat-pane button[title="Send message"]',
    )!
    .click();
  await until(
    () => asked("fixture-run allowed"),
    "Chat requires permission for the command",
  );
  button("Allow")!.click();
  document
    .querySelector<HTMLButtonElement>('.chat-heading [title="New chat"]')!
    .click();
  await until(
    () =>
      tabs().length === 2 &&
      tabs()[1].getAttribute("aria-selected") === "true" &&
      model().value === "fixture" &&
      Array.from(model().options).some((o) => o.value === "alternate") &&
      provider.value === "local" &&
      share()?.getAttribute("aria-pressed") === "false",
    "New tab uses saved provider and model without SSH access",
  );
  setField("Message", "Separate draft");
  await until(
    () => !tabs()[0].textContent?.includes("●"),
    "Background chat completes",
  );
  if (document.querySelector(".chat-line"))
    throw Error("Background reply went to the wrong tab");
  tabs()[0].click();
  await until(
    () =>
      !!document
        .querySelector(".chat-line.assistant")
        ?.textContent?.includes("exit code 3"),
    "Chat displays the answer",
  );
  await still("chat-tool-native");
  tabs()[1].click();
  await until(
    () =>
      document.querySelector<HTMLTextAreaElement>(".chat-pane textarea")
        ?.value === "Separate draft",
    "Tab keeps its draft",
  );
  document
    .querySelector<HTMLButtonElement>('.chat-tab.active [title="Close chat"]')!
    .click();
  await until(
    () =>
      tabs().length === 1 && !!document.querySelector(".chat-line.assistant"),
    "Closing a tab returns to the original conversation",
  );
  opener()!.click();
  await until(() => !!button("Stop sharing"), "Stop the chat share");
  button("Stop sharing")!.click();
  await until(() => !share(), "Chat removes revoked sessions");
  document
    .querySelector<HTMLButtonElement>('.chat-pane [title="Hide chat"]')!
    .click();
  await until(
    () =>
      !document.querySelector(".chat-pane") &&
      chat.getAttribute("aria-pressed") === "false",
    "Chat closes and resets its toggle",
  );
  [...document.querySelectorAll<HTMLButtonElement>("button")]
    .find((b) => b.textContent?.trim() === "Sessions")!
    .click();
  const { createRoot } = await import("react-dom/client");
  const { createElement } = await import("react");
  const { Network } = await import("./Network");
  const { blankProfile } = await import("./types");
  const { presets, savePresets } = await import("./network-presets");
  const original = presets();
  const host = document.createElement("dialog");
  document.body.append(host);
  const root = createRoot(host);
  let profile = {
    ...blankProfile(),
    wireguard: "Old",
    proxy: {
      kind: "Socks5" as const,
      host: "proxy.example.org",
      port: 1080,
      authenticate: false,
    },
  };
  const render = () =>
    root.render(
      createElement(Network, {
        profile,
        onChange: (route) => {
          Object.assign(profile, route);
          render();
        },
      }),
    );
  host.showModal();
  render();
  try {
    const tunnel = () =>
      document.querySelector<HTMLInputElement>(
        '[aria-label="WireGuard tunnel"]',
      )!;
    await until(
      () => !!tunnel()?.checkVisibility(),
      "WireGuard settings visible",
    );
    setField("WireGuard tunnel", "YuuTerm-Fixture");
    await until(() => !!button("Check status"), "WireGuard controls available");
    button("Check status")!.click();
    await until(
      () => !!document.querySelector('.network-settings [role="status"]'),
      "Windows service status displayed",
    );
    document.querySelector<HTMLDetailsElement>(
      ".network-settings details",
    )!.open = true;
    setField("Network profile name", "Test network");
    await until(
      () => button("Save profile")?.disabled === false,
      "Network profile ready",
    );
    button("Save profile")!.click();
    await until(
      () => !!document.querySelector('[aria-label="Apply network profile"]'),
      "Saved preset selector visible",
    );
    const preset = document.querySelector<HTMLSelectElement>(
      '[aria-label="Apply network profile"]',
    )!;
    await until(
      () => preset.options.length === 2,
      "Local network profile saved",
    );
    setField("WireGuard tunnel", "");
    await until(() => !tunnel().value, "Cleared tunnel for test");
    preset.value = "Test network";
    preset.dispatchEvent(new Event("change", { bubbles: true }));
    await until(
      () => tunnel().value === "YuuTerm-Fixture",
      "Applying a local network profile restores the tunnel",
    );
    await until(
      () =>
        document.querySelector<HTMLInputElement>('[aria-label="Proxy host"]')
          ?.value === "proxy.example.org",
      "Legacy tunnel retains the proxy",
    );
    document
      .querySelector<HTMLButtonElement>(
        ".network-settings details .form-row:last-child button",
      )!
      .click();
    await until(() => !preset.isConnected, "Removed local network profile");
  } finally {
    root.unmount();
    host.remove();
    savePresets(original);
  }
  savePresets([...original, { name: "Legacy", wireguard: "Old" }]);
  await until(
    () => !!document.querySelector(".session-row button.edit"),
    "Saved sessions visible",
  );
  document
    .querySelector<HTMLButtonElement>(".session-row button.edit")!
    .click();
  await until(
    () => !!document.getElementById("session-tab-gateway"),
    "Gateway tab available",
  );
  document.getElementById("session-tab-gateway")!.click();
  const method = (label: string) =>
    Array.from(
      document.querySelectorAll<HTMLButtonElement>(".route-options button"),
    ).find((b) => b.textContent === label)!;
  await until(
    () =>
      method("Direct")?.getAttribute("aria-pressed") === "true" &&
      !document.querySelector(
        ".network-settings input:enabled:not(details input)",
      ),
    "Direct route hides configuration",
  );
  await still("direct-native");
  const tunnel = () =>
    document.querySelector<HTMLInputElement>('[aria-label="WireGuard tunnel"]');
  await until(
    () =>
      !method("Windows service") &&
      !tunnel() &&
      document.querySelectorAll(".route-options button").length === 3 &&
      !document.querySelector('[aria-label="Apply network profile"]'),
    "Only built-in WireGuard is offered without a legacy tunnel",
  );
  method("WireGuard").click();
  await until(
    () =>
      !!document.querySelector('[aria-label="WireGuard profile"]') &&
      !!button("Save session")?.disabled,
    "Require an explicit VPN profile",
  );
  const vpn = document.querySelector<HTMLSelectElement>(
    '[aria-label="WireGuard profile"]',
  )!;
  await until(
    () => !vpn.disabled && vpn.options.length === 2,
    "Local VPN available without a Windows service",
  );
  if (
    !vpn.options[0].hidden ||
    vpn.options[1].hidden ||
    vpn.options[1].disabled
  )
    throw new Error("The VPN menu must show only available profiles");
  vpn.selectedIndex = 1;
  vpn.dispatchEvent(new Event("change", { bubbles: true }));
  await until(
    () =>
      !tunnel() &&
      !!button("Remove VPN") &&
      !document.querySelector('[aria-label="Proxy type"]'),
    "WireGuard excludes direct proxy and Windows service",
  );
  document.querySelector<HTMLDetailsElement>(
    ".network-settings details",
  )!.open = false;
  await still("vpn-native");
  button("Remove VPN")!.click();
  await until(
    () => !!document.querySelector(".vpn-empty") && !vpn.isConnected,
    "Removing the last fixture profile leaves no empty menu",
  );
  method("Direct").click();
  await until(
    () => !document.querySelector(".vpn-picker"),
    "Leave the missing VPN route",
  );
  method("WireGuard").click();
  await until(
    () =>
      !!document
        .querySelector(".vpn-empty")
        ?.textContent?.includes("No WireGuard profiles") &&
      !document.querySelector(".vpn-picker select") &&
      !!button("Import .conf") &&
      !!button("Save session")?.disabled,
    "Offer import instead of a disabled dropdown without VPN profiles",
  );
  await still("vpn-empty-native");
  method("Proxy").click();
  await until(
    () =>
      !!document.querySelector('[aria-label="Proxy type"]') &&
      !vpn.isConnected &&
      !!button("Save session")?.disabled,
    "Switching to proxy requires a host",
  );
  method("Direct").click();
  await until(
    () =>
      !tunnel() &&
      !document.querySelector('[aria-label="Proxy type"]') &&
      !document.querySelector(".gateway-path"),
    "Explicitly choosing Direct clears the route",
  );
  button("Cancel")!.click();
  await until(() => !dialog(), "Discarded the network draft");
  savePresets(original);
  checks.push(
    "Terminal-only access, direct bypass and a return to per-command approval",
  );
  checks.push(
    "AI access is off by default, shared per session, approved per command and can be stopped",
  );
}
