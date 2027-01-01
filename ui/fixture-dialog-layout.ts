import { invoke } from "@tauri-apps/api/core";
import { themes } from "./themes";
export async function checkDialogLayout(
  until: (f: () => boolean | Promise<boolean>, name: string) => Promise<void>,
  keepOpen: "settings" | "session",
) {
  const pause = () => new Promise((r) => setTimeout(r, 80));
  const input = (field: HTMLInputElement, value: string) => {
    Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    )!.set!.call(field, value);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const still = async (name: string) => {
    await new Promise((resolve) => setTimeout(resolve, 300));
    await invoke("capture_still", { name });
    await new Promise((resolve) => setTimeout(resolve, 450));
  };
  const dialog = () => document.querySelector<HTMLElement>("dialog[open]");
  const orderedActions = (save: string) => {
    const buttons = dialog()?.querySelectorAll<HTMLButtonElement>(
      ":scope > .dialog-actions button",
    );
    return (
      !!buttons &&
      buttons.length === 2 &&
      buttons[0].textContent === save &&
      buttons[1].textContent === "Cancel" &&
      buttons[0].getBoundingClientRect().right <=
        buttons[1].getBoundingClientRect().left
    );
  };
  const fits = () => {
    const d = dialog();
    return !!d && d.scrollWidth <= d.clientWidth + 1;
  };
  const box = (el: Element | null | undefined) => el!.getBoundingClientRect();

  document
    .querySelector<HTMLButtonElement>('button[aria-label="Settings"]')!
    .click();
  await until(
    () => !!document.getElementById("settings-tab-appearance"),
    "Settings open",
  );
  await until(() => {
    const nav = document.querySelector(".settings-sidebar");
    const choices = document.querySelectorAll(".theme-choices button");
    return (
      !!nav &&
      choices.length === 4 &&
      box(nav).right <= box(choices[0]).left &&
      box(choices[3]).top === box(choices[0]).top &&
      document.querySelectorAll(".theme-colors code").length === 4 &&
      box(document.querySelector(".terminal-preview")).bottom <=
        box(choices[0]).top &&
      box(document.querySelector(".terminal-defaults")).bottom <=
        box(document.querySelector(".preferences > .dialog-actions")).top
    );
  }, "Sidebar, four color palettes and the terminal preview fit above the footer");
  await until(
    () => orderedActions("Save settings"),
    "Save settings appears before Cancel",
  );
  const toggle = document.querySelector<HTMLButtonElement>(
    ".palette-heading button",
  )!;
  const cards = () => [
    ...document.querySelectorAll<HTMLButtonElement>(".theme-choices button"),
  ];
  const selected = () =>
    cards().find((card) => card.getAttribute("aria-pressed") === "true")
      ?.dataset.theme;
  const key = (el: Element, key: string) =>
    el.dispatchEvent(
      new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }),
    );
  const palettes = cards();
  palettes[1].click();
  await until(
    () =>
      selected() === "catppuccin-mocha" &&
      document.querySelector(".preview-caption span")?.textContent ===
        "Catppuccin Mocha",
    "Palette selection updates the terminal preview",
  );
  toggle.click();
  await until(() => {
    const choices = cards();
    return (
      toggle.getAttribute("aria-expanded") === "true" &&
      choices.length === themes.length &&
      themes.every((t) =>
        choices.some(
          (c) =>
            c.dataset.theme === t.id &&
            c.querySelector("code") &&
            c.textContent?.includes(t.label),
        ),
      ) &&
      choices.every(
        (c) =>
          c.scrollWidth <= c.clientWidth + 1 &&
          box(c).bottom <=
            box(document.querySelector(".preferences > .dialog-actions")).top,
      )
    );
  }, "The expanded gallery shows a terminal card for every theme above the footer");
  if (keepOpen === "settings") {
    await still("theme-gallery");
    for (const [tab, label, name] of [
      ["files", "Editor for remote files", "remote-file-settings"],
      ["notifications", "Errors duration", "message-settings"],
    ]) {
      document.getElementById(`settings-tab-${tab}`)!.click();
      await pause();
      document
        .querySelector(`[aria-label="${label}"]`)!
        .scrollIntoView({ block: "center" });
      await still(name);
    }
    document.getElementById("settings-tab-appearance")!.click();
    await pause();
  }
  const gallery = cards();
  const bounds = box(gallery.at(-1));
  const longest = gallery.find(
    (c) => c.dataset.theme === "catppuccin-macchiato",
  )!;
  longest.click();
  await until(
    () =>
      selected() === longest.dataset.theme &&
      box(gallery.at(-1)).bottom === bounds.bottom,
    "A long theme name and its selection marker fit without moving the card rows",
  );
  gallery[1].click();
  await pause();
  gallery[1].focus();
  key(gallery[1], "ArrowDown");
  await until(
    () =>
      document.activeElement === gallery[5] &&
      selected() === "catppuccin-mocha",
    "ArrowDown moves one row without changing the selected theme",
  );
  key(gallery[5], "End");
  const last = gallery.at(-1)!;
  await until(
    () => document.activeElement === last,
    "End focuses the final theme",
  );
  last.click();
  await until(
    () =>
      selected() === last.dataset.theme &&
      cards().length === themes.length &&
      document.querySelector(".preview-caption span")?.textContent ===
        themes.find((t) => t.id === last.dataset.theme)?.label,
    "Selecting a gallery theme updates the live preview and keeps the gallery open",
  );
  key(last, "Escape");
  await until(
    () =>
      cards().length === 4 &&
      selected() === last.dataset.theme &&
      document.activeElement === toggle &&
      toggle.getAttribute("aria-expanded") === "false",
    "Escape collapses the gallery, keeping the selection visible and returning focus",
  );
  toggle.click();
  await until(
    () => cards().length === themes.length && selected() === last.dataset.theme,
    "Reopening the gallery preserves the selection",
  );
  toggle.click();
  await until(
    () => cards().length === 4,
    "Show fewer restores the compact row",
  );
  palettes[0].click();
  await until(
    () => palettes[0].getAttribute("aria-pressed") === "true",
    "Selecting the original theme resets the swatch",
  );
  const search = document.querySelector<HTMLInputElement>(
    '[aria-label="Find a setting"]',
  )!;
  input(search, "ssh keepalive");
  await until(
    () => document.querySelectorAll(".settings-results button").length === 1,
    "Settings search finds a matching field",
  );
  document
    .querySelector<HTMLButtonElement>(".settings-results button")!
    .click();
  await until(
    () =>
      document.activeElement?.getAttribute("aria-label") ===
      "SSH keepalive seconds",
    "Opening a search result selects its section and focuses the field",
  );
  const general = document.getElementById("settings-panel-general")!;
  if (keepOpen === "settings") {
    document.getElementById("settings-tab-general")!.focus();
    await pause();
    await still("settings-general");
  }
  await until(
    () => general.scrollHeight <= general.clientHeight + 1,
    "General fits the desktop viewport",
  );
  document
    .getElementById("settings-tab-general")!
    .dispatchEvent(
      new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true }),
    );
  await until(
    () => document.activeElement?.id === "settings-tab-appearance",
    "ArrowUp selects the previous section",
  );
  const preview = () =>
    document.querySelector<HTMLElement>(".terminal-preview")!;
  const size = document.querySelector<HTMLInputElement>(
    'input[aria-label="Default terminal font size"]',
  )!;
  input(size, "20");
  await until(
    () => getComputedStyle(preview()).fontSize === "20px",
    "The terminal preview follows the font size before Save",
  );
  document
    .querySelectorAll<HTMLButtonElement>(".cursor-choices button")[1]
    .click();
  await until(
    () => !!document.querySelector(".terminal-preview-cursor.underline.blink"),
    "The preview shows the chosen cursor style, blinking by default",
  );
  for (const name of [
    "general",
    "files",
    "notifications",
    "highlighting",
    "statistics",
    "commands",
    "about",
  ]) {
    document.getElementById(`settings-tab-${name}`)!.click();
    await pause();
    const panel = document.getElementById(`settings-panel-${name}`)!;
    if (name === "statistics" && keepOpen === "settings")
      await still("statistics-global");
    if (name === "notifications" && keepOpen === "settings")
      await still("notifications");
    if (!fits() || panel.scrollWidth > panel.clientWidth + 1)
      throw Error(`Settings ${name} scrolls horizontally`);
  }
  await until(() => true, "No settings section scrolls horizontally");
  const before = box(dialog());
  document.getElementById("settings-tab-commands")!.click();
  await pause();
  Array.from(
    document.querySelectorAll<HTMLButtonElement>(".command-set button"),
  )
    .find((b) => b.textContent?.startsWith("RDP remote tools"))!
    .click();
  await until(() => {
    const names = Array.from(
      document.querySelectorAll(
        "#settings-panel-commands .command-category strong",
      ),
    ).map((i) => i.textContent ?? "");
    const after = box(dialog());
    return (
      names.includes("Services") &&
      names.includes("Event log") &&
      Math.abs(after.top - before.top) < 1 &&
      Math.abs(after.height - before.height) < 1 &&
      Math.abs(after.width - before.width) < 1
    );
  }, "Settings list the Windows remote-tools commands without the dialog moving");
  document.getElementById("settings-tab-appearance")!.click();
  await pause();
  if (keepOpen === "settings") {
    document
      .querySelectorAll<HTMLButtonElement>(".cursor-choices button")[0]
      .click();
    input(size, "15");
    palettes[1].click();
    await pause();
    const appearance = document.getElementById("settings-panel-appearance")!;
    await until(
      () =>
        appearance.scrollHeight <= appearance.clientHeight + 1 &&
        selected() === "catppuccin-mocha",
      "Appearance fits with the selected theme and a 15 px font",
    );
    return;
  }
  document
    .querySelector<HTMLButtonElement>(
      'dialog[open] [aria-label="Close dialog"]',
    )!
    .click();
  await until(() => !dialog(), "Settings close");

  Array.from(document.querySelectorAll<HTMLButtonElement>(".side-tabs button"))
    .find((b) => b.textContent?.trim() === "Sessions")!
    .click();
  await pause();
  document.querySelector<HTMLElement>(".session-row")!.dispatchEvent(
    new MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
      clientX: 100,
      clientY: 200,
    }),
  );
  await pause();
  Array.from(document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'))
    .find((b) => b.textContent?.trim() === "Edit session")!
    .click();
  await until(() => {
    const cards = document.querySelectorAll(
      "#session-panel-connection > .settings-card",
    );
    return (
      cards.length === 2 &&
      cards[0].querySelector("legend")?.textContent === "Session" &&
      cards[1].querySelector("legend")?.textContent === "Server" &&
      Array.from(cards[1].querySelectorAll("label")).some((l) =>
        l.textContent?.startsWith("Authentication"),
      ) &&
      Math.abs(box(cards[0]).top - box(cards[1]).top) < 2 &&
      box(cards[1]).left > box(cards[0]).right
    );
  }, "The SSH editor shows Session and Server (with sign-in) side by side");
  for (const name of [
    "gateway",
    "x11",
    "terminal",
    "statistics",
    "connection",
  ]) {
    document.getElementById(`session-tab-${name}`)!.click();
    await pause();
    const panel = document.getElementById("session-panel-" + name)!;
    if (name === "statistics") {
      const mode = (text: string) =>
        Array.from(
          panel.querySelectorAll<HTMLButtonElement>(".stats-mode button"),
        ).find((b) => b.textContent === text)!;
      await until(
        () => mode("Global").getAttribute("aria-pressed") === "true",
        "Session inherits statistics",
      );
      await still("statistics-inherited");
      mode("Custom").click();
      await pause();
      await still("statistics-session");
      const grip = panel.querySelector<HTMLButtonElement>(".stats-grip")!;
      key(grip, "ArrowRight");
      await until(
        () =>
          panel
            .querySelector(".stats-preview > span")
            ?.classList.contains("stat-cpu") === true,
        "Moving a metric reorders the preview",
      );
      mode("Global").click();
      await pause();
    }
    if (name === "gateway") {
      const gatewayButton = (label: string) =>
        Array.from(panel.querySelectorAll<HTMLButtonElement>("button")).find(
          (b) => (b.ariaLabel ?? b.textContent?.trim()) === label,
        )!;
      gatewayButton("Add gateway").click();
      await until(
        () => !!panel.querySelector(".gateway-row > small"),
        "A saved session can be added as gateway",
      );
      await still("session-gateways");
      gatewayButton("Remove gateway 1").click();
      await pause();
      const method = (label: string) =>
        Array.from(
          panel.querySelectorAll<HTMLButtonElement>(".route-options button"),
        ).find((b) => b.textContent === label)!;
      method("Proxy").click();
      await pause();
      const proxy = panel.querySelector<HTMLSelectElement>(
        '[aria-label="Proxy type"]',
      )!;
      const select = async (value: string) => {
        proxy.value = value;
        proxy.dispatchEvent(new Event("change", { bubbles: true }));
        await pause();
      };
      await select("Socks5");
      const port = () =>
        panel.querySelector<HTMLInputElement>(".port-field input")?.value;
      await until(() => port() === "1080", "SOCKS5 uses its default port");
      input(
        panel.querySelector<HTMLInputElement>('[aria-label="Proxy host"]')!,
        "proxy.example.org",
      );
      await pause();
      await select("HttpConnect");
      await until(
        () =>
          port() === "8080" &&
          panel.querySelector(".gateway-path")?.textContent?.split(" → ")[1] ===
            "proxy.example.org:8080",
        "HTTP CONNECT keeps the host and updates the route",
      );
      await still("proxy-route");
      method("Direct").click();
      await pause();
      await until(
        () => !panel.querySelector(".gateway-path"),
        "Clearing the proxy restores a direct route",
      );
    }
    if (!fits() || panel.scrollWidth > panel.clientWidth + 1)
      throw Error(`Session ${name} scrolls horizontally`);
  }
  await until(() => true, "No session section scrolls horizontally");
  const connection = document.getElementById("session-panel-connection")!;
  const find = async (query: string) => {
    const fieldSearch = document.querySelector<HTMLInputElement>(
      '[aria-label="Find a field"]',
    )!;
    input(fieldSearch, query);
    await until(
      () => !!document.querySelector(".settings-results button"),
      "Session search finds " + query,
    );
    fieldSearch.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await pause();
  };
  const signIn = connection.querySelector<HTMLSelectElement>(
    'select:has(option[value="WindowsAgent"])',
  )!;
  signIn.value = "WindowsAgent";
  signIn.dispatchEvent(new Event("change", { bubbles: true }));
  await pause();
  await find("named pipe");
  const advanced = connection.querySelector("details")!;
  await until(
    () => advanced.open && advanced.contains(document.activeElement),
    "Session search opens the advanced SSH fields and focuses the match",
  );
  advanced.open = false;
  await find("session font size");
  const override = document.querySelector<HTMLInputElement>(
    '[aria-label="Session font size"]',
  )!;
  await until(
    () => document.activeElement === override && !!preview(),
    "Session search opens Terminal and focuses the override",
  );
  const original = override.value;
  input(override, "16");
  await until(
    () => getComputedStyle(preview()).fontSize === "16px",
    "Terminal sample follows the session override",
  );
  await still("session-terminal");
  input(override, original);
  document.getElementById("session-tab-connection")!.click();
  await pause();
  const summary = connection.querySelector<HTMLElement>(".session-summary")!;
  const summaryFits = () =>
    summary.clientHeight > 0 &&
    box(summary).bottom <= box(connection.querySelector("fieldset")).top &&
    summary.scrollHeight <= summary.clientHeight + 1 &&
    Array.from(summary.children).every((child) => {
      const rect = box(child);
      return (
        !rect.height ||
        (rect.top >= box(summary).top && rect.bottom <= box(summary).bottom)
      );
    });
  const protocol = connection.querySelector<HTMLSelectElement>(
    ".protocol-field select",
  )!;
  const baseline = box(dialog());
  await until(
    () => orderedActions("Save session"),
    "Save session appears before Cancel",
  );
  const footer = dialog()!.querySelector(".dialog-actions")!;
  for (const [value, count] of [
    ["Rdp", 2],
    ["Vnc", 2],
    ["Telnet", 3],
    ["Serial", 2],
    ["Local", 2],
    ["Ssh", 5],
  ] as const) {
    protocol.value = value;
    protocol.dispatchEvent(new Event("change", { bubbles: true }));
    await pause();
    await until(
      () =>
        document.querySelector(".session-protocol")?.textContent ===
          value.toUpperCase() &&
        document.querySelectorAll(".settings-sidebar [role=tab]").length ===
          count &&
        connection.scrollWidth <= connection.clientWidth + 1 &&
        fits() &&
        box(dialog()).height === baseline.height &&
        box(footer).bottom <= baseline.bottom &&
        !!dialog()!.querySelector(".warning") ===
          (value === "Telnet" || value === "Serial"),
      value + " keeps the editor size, fields, warnings and footer aligned",
    );
    connection.style.maxHeight = "420px";
    await until(
      summaryFits,
      value + " keeps the full summary at reduced height",
    );
    connection.style.removeProperty("max-height");
    if (value === "Vnc") {
      input(
        connection.querySelector<HTMLInputElement>(
          'input[placeholder="A name you recognize"]',
        )!,
        "Support desktop",
      );
      await pause();
      const [view, resize, clipboard] =
        connection.querySelectorAll<HTMLInputElement>(".vnc-settings input");
      resize.click();
      await pause();
      view.click();
      await until(
        () =>
          view.checked &&
          resize.disabled &&
          !resize.checked &&
          clipboard.disabled,
        "View-only VNC disables remote changes",
      );
      connection.scrollTop = 0;
      await until(
        () => box(clipboard).bottom <= box(footer).top,
        "All VNC controls fit above the footer",
      );
      await still("vnc-settings");
      view.click();
      await until(
        () => !resize.disabled && resize.checked && !clipboard.disabled,
        "Leaving view-only restores the chosen resize preference",
      );
      const auth = connection.querySelector<HTMLSelectElement>(
        'select:has(option[value="Plain"])',
      )!;
      auth.value = "Vnc";
      auth.dispatchEvent(new Event("change", { bubbles: true }));
      await until(
        () =>
          !Array.from(connection.querySelectorAll("label")).some(
            (l) => l.textContent?.trim() === "Username",
          ),
        "VNC password mode hides the unused username",
      );
    }
    if (value === "Serial") {
      const device = connection.querySelector<HTMLInputElement>(
        'input[list="serial-ports"]',
      )!;
      const refresh =
        connection.querySelector<HTMLButtonElement>(".refresh-ports")!;
      const rate = connection.querySelector<HTMLSelectElement>(
        ".serial-fields select",
      )!;
      const selectRate = (v: string) => {
        rate.value = v;
        rate.dispatchEvent(new Event("change", { bubbles: true }));
      };
      input(
        connection.querySelector<HTMLInputElement>(
          'input[placeholder="A name you recognize"]',
        )!,
        "Serial console",
      );
      await pause();
      input(device, "com7");
      await pause();
      selectRate("custom");
      await pause();
      const custom = connection.querySelector<HTMLInputElement>(
        '.serial-fields input[type="number"]',
      )!;
      input(custom, "250000");
      await until(
        () =>
          custom.value === "250000" &&
          rate.value === "custom" &&
          custom.validity.valid &&
          connection.scrollWidth <= connection.clientWidth + 1,
        "Custom baud rates remain editable without horizontal overflow",
      );
      selectRate("9600");
      await until(
        () =>
          rate.value === "9600" &&
          !custom.isConnected &&
          Math.abs(box(device).bottom - box(refresh).bottom) < 2 &&
          box(device).right <= box(refresh).left,
        "Standard baud rates replace custom input and COM refresh aligns with the device",
      );
      connection.scrollTop = 0;
      await still("serial-device");
      refresh.click();
      await until(
        () =>
          !refresh.disabled &&
          device.value === "COM7" &&
          !!summary.textContent?.includes("9600 baud · 8N1"),
        "Refreshing ports preserves the manual COM device",
      );
    }
    if (value === "Rdp") {
      input(
        connection.querySelector<HTMLInputElement>(
          'input[placeholder="A name you recognize"]',
        )!,
        "Desktop preview",
      );
      await find("ssh port");
      const sshPort = document.activeElement as HTMLInputElement;
      await until(
        () =>
          sshPort.closest("label")?.textContent?.trim() === "SSH port" &&
          sshPort.value === "22",
        "RDP remote tools default to SSH port 22",
      );
      const desktopPort =
        connection.querySelector<HTMLInputElement>(".port input")!;
      input(sshPort, "2222");
      await pause();
      await until(
        () => sshPort.value === "2222" && desktopPort.value === "3389",
        "Changing the SSH port leaves the RDP port unchanged",
      );
      await find("ssh user name");
      const toolsUser = document.activeElement as HTMLInputElement;
      input(toolsUser, "Local Admin");
      const autoTools = connection.querySelector<HTMLInputElement>(
        '[aria-label="Connect remote tools automatically"]',
      )!;
      autoTools.click();
      await until(
        () => toolsUser.value === "Local Admin" && autoTools.checked,
        "Remote tools accept their own user name and automatic connection",
      );
      toolsUser.scrollIntoView({ block: "center" });
      await still("rdp-tools-account");
      const quality = Array.from(
        connection.querySelectorAll<HTMLSelectElement>(
          ".remote-desktop select",
        ),
      ).find((s) => s.value === "Automatic")!;
      quality.value = "Vpn";
      quality.dispatchEvent(new Event("change", { bubbles: true }));
      const drives =
        connection.querySelector<HTMLDetailsElement>(".rdp-drives")!;
      const share = () =>
        drives.querySelector<HTMLInputElement>('[aria-label="Share drive C"]');
      await until(
        () =>
          !!share() &&
          !drives.querySelector("input:checked") &&
          !!drives.querySelector("summary")?.textContent?.includes("none"),
        "Local drives are listed and none is shared by default",
      );
      drives.open = true;
      share()!.click();
      await until(
        () =>
          quality.value === "Vpn" &&
          !!drives.querySelector("summary")?.textContent?.includes("C:") &&
          connection.scrollWidth <= connection.clientWidth + 1,
        "A single drive and a quality profile can be chosen without overflow",
      );
      drives.scrollIntoView({ block: "center" });
      await still("rdp-drives");
      share()!.click();
      drives.open = false;
      await find("windows key");
      await until(
        () =>
          document.activeElement
            ?.closest("label")
            ?.textContent?.includes("Windows key combinations") === true,
        "RDP search focuses keyboard routing",
      );
      connection.scrollTop = 0;
      await pause();
      await until(
        () =>
          box(document.activeElement).bottom <= box(footer).top &&
          box(connection.querySelector(".session-summary")).top >=
            box(connection).top,
        "RDP keyboard routing and the session summary fit above the footer together",
      );
      await until(
        () =>
          !connection.querySelector(".rdp-certificate") &&
          !!connection.querySelector(".remote-desktop .hint"),
        "An RDP draft converted from SSH does not query the saved SSH profile for a certificate",
      );
      await still("session-rdp");
      const exceptions =
        connection.querySelector<HTMLDetailsElement>(".rdp-shortcuts")!;
      exceptions.open = true;
      await until(
        summaryFits,
        "Expanded RDP shortcuts preserve the full summary",
      );
      const routes = exceptions.querySelectorAll("select");
      routes[1].value = "Local";
      routes[1].dispatchEvent(new Event("change", { bubbles: true }));
      await until(
        () =>
          routes[1].value === "Local" &&
          !exceptions.querySelector("button")!.disabled,
        "An individual RDP shortcut can override the session setting",
      );
      const taskView = exceptions.querySelector<HTMLInputElement>("input")!;
      taskView.click();
      await until(
        () => taskView.checked,
        "Win+Tab can stay local while the Windows-key group remains remote",
      );
      taskView.scrollIntoView({ block: "nearest" });
      await still("rdp-shortcuts");
      exceptions.querySelector("button")!.click();
      await until(
        () =>
          !taskView.checked &&
          Array.from(routes).every((route) => !route.value),
        "Reset restores inherited routing for all shortcuts",
      );
      exceptions.open = false;
    }
  }
  input(
    connection.querySelector<HTMLInputElement>(
      'input[placeholder="A name you recognize"]',
    )!,
    "Development",
  );
  input(
    connection.querySelector<HTMLInputElement>(
      ".protocol-field + label input",
    )!,
    "dev.example.org",
  );
  await until(
    () =>
      connection.querySelector(".session-summary > div > span")?.textContent ===
      "dev.example.org · 22",
    "Connection summary follows an unsaved endpoint change",
  );
  input(
    connection.querySelector<HTMLInputElement>(
      'input[placeholder="SHA256:…"]',
    )!,
    "",
  );
  connection.scrollTop = 0;
  await pause();
  await until(
    () =>
      connection.querySelector<HTMLInputElement>(
        'input[placeholder="SHA256:…"]',
      )?.value === "",
    "Capture omits the public fingerprint in the unsaved draft",
  );
}
