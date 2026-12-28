import { invoke } from "@tauri-apps/api/core";

type Until = (
  p: () => boolean | Promise<boolean>,
  label: string,
) => Promise<void>;

export async function checkBehavior(until: Until, checks: string[]) {
  const pane = () =>
    document.querySelector<HTMLElement>('.pane[data-profile-id="1"]')!;
  const dialogButton = (text: string) =>
    Array.from(
      document.querySelectorAll<HTMLButtonElement>("dialog[open] button"),
    ).find((b) => b.textContent?.trim() === text)!;
  const sideTab = (text: string) =>
    Array.from(
      document.querySelectorAll<HTMLButtonElement>(".side-tabs button"),
    ).find((b) => b.textContent?.trim() === text)!;
  const general = (label: string) =>
    document.querySelector<HTMLInputElement>(
      `:is(#settings-panel-general, #settings-panel-files) input[aria-label="${label}"]`,
    )!;
  const openGeneral = async () => {
    document
      .querySelector<HTMLButtonElement>('[aria-label="Settings"]')!
      .click();
    await until(
      () => !!document.querySelector("#settings-tab-general"),
      "Settings open",
    );
    document.querySelector<HTMLButtonElement>("#settings-tab-general")!.click();
    await until(
      () =>
        !!general("SSH keepalive seconds") &&
        !document.querySelector<HTMLElement>("#settings-panel-general")!.hidden,
      "General settings show connection options",
    );
  };
  const setChecked = (label: string, value: boolean) => {
    if (general(label).checked !== value) general(label).click();
  };
  const setKeepalive = (value: string) => {
    const input = general("SSH keepalive seconds");
    Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    )!.set!.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const save = async (label: string) => {
    dialogButton("Save settings").click();
    await until(() => !document.querySelector("dialog[open]"), label);
  };
  const reconnect = async () => {
    const previous = Number(pane().dataset.liveId);
    await invoke("session_disconnect", { id: previous });
    await until(
      () => !!pane().querySelector("button.connect"),
      "Disconnect exposes reconnect",
    );
    pane().querySelector<HTMLButtonElement>("button.connect")!.click();
    await until(
      () =>
        Number(pane().dataset.liveId) !== previous &&
        !!pane().querySelector(".dot.connected"),
      "Reconnect connects a new session",
    );
  };

  await openGeneral();
  for (const label of [
    "Show remote files when an SSH session connects",
    "Paste with right-click",
    "Confirm pastes with line breaks",
  ])
    if (!general(label)) throw new Error(`Missing setting: ${label}`);
  if (
    !general("Show remote files when an SSH session connects").checked ||
    !general("Confirm pastes with line breaks").checked ||
    general("Connect SFTP only when Files is opened").checked ||
    general("SSH keepalive seconds").value !== "30"
  )
    throw new Error("Behavior defaults are not shown");
  setKeepalive("3");
  await until(
    () =>
      !!document
        .querySelector("dialog[open]")
        ?.textContent?.includes("SSH keepalive must be 0 (off) or 5–3600"),
    "An out-of-range keepalive is reported",
  );
  setKeepalive("15");
  setChecked("Show remote files when an SSH session connects", false);
  setChecked("Connect SFTP only when Files is opened", true);
  setChecked("Ask before closing a tab with an active connection", true);
  await save("Behavior settings are saved");
  await openGeneral();
  if (
    general("Show remote files when an SSH session connects").checked ||
    !general("Connect SFTP only when Files is opened").checked ||
    !general("Ask before closing a tab with an active connection").checked ||
    general("SSH keepalive seconds").value !== "15"
  )
    throw new Error("Saved behavior settings were not kept");
  dialogButton("Cancel").click();
  await until(() => !document.querySelector("dialog[open]"), "Settings close");
  checks.push(
    "General settings show behavior defaults, reject an invalid keepalive and keep saved choices",
  );

  sideTab("Sessions").click();
  await reconnect();
  await new Promise((resolve) => setTimeout(resolve, 800));
  if (!sideTab("Sessions").classList.contains("selected"))
    throw new Error("SSH connect switched to Files although disabled");
  checks.push(
    "With the Files option off, an SSH connect keeps the Sessions sidebar",
  );

  sideTab("Files").click();
  await until(
    () => document.querySelectorAll(".file-row[data-name]").length > 0,
    "Opening Files connects SFTP on demand and lists the home directory",
  );
  checks.push("On-demand SFTP connects and lists files when Files is opened");

  const tab = document.querySelector<HTMLElement>(
    '.tabs .tab[data-tab-id="1"]',
  )!;
  tab.querySelector<HTMLButtonElement>(".tab-close")!.click();
  await until(
    () =>
      !!document
        .querySelector("dialog[open]")
        ?.textContent?.includes("is still connected"),
    "Closing a connected tab asks first",
  );
  dialogButton("Cancel").click();
  await until(
    () =>
      !document.querySelector("dialog[open]") &&
      !!document.querySelector('.tabs .tab[data-tab-id="1"]') &&
      !!pane().querySelector(".dot.connected"),
    "Cancel keeps the tab and its connection",
  );
  checks.push(
    "Closing a connected tab asks first and Cancel keeps the session",
  );

  await openGeneral();
  setKeepalive("30");
  setChecked("Show remote files when an SSH session connects", true);
  setChecked("Connect SFTP only when Files is opened", false);
  setChecked("Ask before closing a tab with an active connection", false);
  await save("Behavior defaults are restored");
}
