import { invoke } from "@tauri-apps/api/core";
import type { Bootstrap, Profile } from "./types";
import { sshAuthLabel } from "./SessionTransfer";
import { applyChrome, themes } from "./themes";
type Until = (
  f: () => boolean | Promise<boolean>,
  name: string,
) => Promise<void>;
const button = (text: string) =>
  Array.from(document.querySelectorAll<HTMLButtonElement>("button")).find(
    (b) => b.textContent?.trim() === text,
  )!;
const menuWith = (until: Until) => async (text: string) => {
  document
    .querySelector<HTMLButtonElement>(
      '[aria-label="Session import, export and sync"]',
    )!
    .click();
  await until(() => !!button(text), `Session menu offers ${text}`);
  const entries = Array.from(
    document.querySelectorAll('[role="menu"] [role="menuitem"]'),
    (b) => b.textContent?.trim(),
  );
  if (
    entries.length !== 3 ||
    !entries.includes("Import") ||
    !entries.includes("Export") ||
    !entries.includes("Sync")
  )
    throw Error(
      "Session transfer menu must contain exactly Import, Export and Sync",
    );
  button(text).click();
};

export async function checkTransfer(
  ids: number[],
  until: (f: () => boolean | Promise<boolean>, name: string) => Promise<void>,
  checks: string[],
) {
  const menu = menuWith(until);
  button("Sessions").click();
  await until(
    () =>
      !!document.querySelector(
        '[aria-label="Session import, export and sync"]',
      ),
    "Session transfer menu appears in the sidebar",
  );
  const before = (await invoke<Bootstrap>("bootstrap")).prefs;
  await menu("Export");
  await until(
    () =>
      !!document.querySelector('dialog[aria-label="Export"]') &&
      button("Full backup")?.getAttribute("aria-checked") === "true",
    "Export opens one dialog with the full backup preselected",
  );
  button("Full backup").focus();
  button("Full backup").dispatchEvent(
    new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }),
  );
  await until(
    () =>
      document.activeElement === button("Sessions only") &&
      button("Sessions only").tabIndex === 0,
    "Arrow key selects and focuses the metadata-only export",
  );
  await until(
    () =>
      document
        .querySelector('dialog[aria-label="Export"]')
        ?.textContent?.includes("readable JSON file") === true,
    "Export explains private metadata before writing a file",
  );
  button("Cancel").click();
  await until(
    () => !document.querySelector("dialog[open]"),
    "Cancel dismisses export review",
  );
  if (
    JSON.stringify((await invoke<Bootstrap>("bootstrap")).prefs) !==
    JSON.stringify(before)
  )
    throw new Error("Export cancel changed preferences");
  checks.push("Export cancel preserves all saved preferences");
  await menu("Export");
  await until(
    () => !!button("Choose file and passphrase"),
    "Encrypted backup export opens a review before any file or password prompt",
  );
  const review = document.querySelector('dialog[aria-label="Export"]')!;
  const text = review.textContent ?? "";
  if (
    !text.includes("at least 12 characters") ||
    !text.includes("enter it twice") ||
    !text.includes("YuuTerm dialog") ||
    !text.includes("SSH key passphrases") ||
    !button("Choose file and passphrase") ||
    review.querySelector("input")
  )
    throw new Error("Encrypted backup review is incomplete or collects input");
  // WebView2 completes the capture asynchronously. Keep the dialog painted.
  await new Promise((resolve) => setTimeout(resolve, 300));
  await invoke("capture_still", { name: "encrypted-backup" });
  await new Promise((resolve) => setTimeout(resolve, 1500));
  button("Cancel").click();
  await until(
    () => !document.querySelector("dialog[open]"),
    "Cancel dismisses encrypted backup review",
  );
  if (
    JSON.stringify((await invoke<Bootstrap>("bootstrap")).prefs) !==
    JSON.stringify(before)
  )
    throw new Error("Encrypted backup cancel changed preferences");
  checks.push(
    "Encrypted backup review explains the YuuTerm passphrase prompt, collects nothing and cancels cleanly",
  );
  if (
    sshAuthLabel("Password") !== "Password" ||
    sshAuthLabel("KeyFile") !== "Private key file" ||
    sshAuthLabel("WindowsAgent") !== "Windows SSH agent"
  )
    throw new Error("Import preview mislabels SSH authentication");
  checks.push("Import preview labels SSH password authentication as Password");
  await invoke("capture_backup_import");
  await menu("Import");
  await until(
    () => !!document.querySelector('dialog[aria-label="Import backup"]'),
    "The single import entry recognizes the synthetic backup",
  );
  const confirm = document.querySelector<HTMLInputElement>(
    'dialog input[type="checkbox"]',
  )!;
  const restore = button("Import backup");
  if (
    !restore?.disabled ||
    !confirm ||
    confirm.checked ||
    !document
      .querySelector('[aria-label="Passwords to restore"]')
      ?.textContent?.includes("1 saved password") ||
    document.querySelectorAll(".session-import-list details").length !==
      before.profiles.length
  )
    throw new Error("Missing encrypted backup confirmation or counts");
  const settings = document.querySelectorAll<HTMLInputElement>(
    'dialog input[type="checkbox"]',
  )[1];
  if (!settings || settings.checked)
    throw Error("Settings restore must be explicit");
  settings.click();
  if (!restore.disabled)
    throw Error("Settings choice bypassed password confirmation");
  confirm.click();
  await until(
    () => !restore.disabled,
    "Only explicit confirmation enables backup import",
  );
  button("Cancel").click();
  await until(
    () => !document.querySelector("dialog[open]"),
    "Cancel discards the backup preview",
  );
  if (
    JSON.stringify((await invoke<Bootstrap>("bootstrap")).prefs) !==
    JSON.stringify(before)
  )
    throw new Error("Backup preview changed preferences");
  checks.push(
    "Cancelling a confirmed backup preview preserves all original sessions",
  );
  await menu("Export");
  await until(() => !!button("Sessions only"), "Export offers sessions only");
  button("Sessions only").click();
  await until(() => !!button("Export file"), "Export confirmation is explicit");
  button("Export file").click();
  await until(
    () => !document.querySelector("dialog[open]"),
    "Export writes the actual isolated JSON file",
  );
  const probe = await invoke<{ token: number; format: string }>(
    "profiles_import_preview",
  );
  const moba = probe.format === "MobaXterm";
  const external = ["Royal TS", "mRemoteNG"].includes(probe.format);
  const additions = moba ? 5 : external ? 4 : 0;
  await invoke("profiles_import_cancel", { token: probe.token });
  await menu("Import");
  await until(
    () =>
      document.querySelectorAll(".session-import-list details").length ===
      additions,
    "Actual import file is parsed into reviewed additions",
  );
  if (external) {
    const preview = document.querySelector("dialog[open]")!.textContent!;
    if (
      !preview.includes("Team / Lab") ||
      !preview.includes(probe.format) ||
      preview.includes("fixture-secret")
    )
      throw new Error("Unexpected external session preview");
    await new Promise((resolve) => setTimeout(resolve, 350));
    await invoke("capture_still", {
      name: probe.format === "Royal TS" ? "royal-import" : "mremote-import",
    });
    await new Promise((resolve) => setTimeout(resolve, 1500));
    checks.push(
      "External preview shows the source and nested group without passwords",
    );
  }
  if (!moba && !external) {
    await until(
      () => !!document.querySelector('[aria-label="Duplicate import entries"]'),
      "Exported existing sessions are reported as duplicates",
    );
    const apply = document.querySelector<HTMLButtonElement>(
      "dialog button.primary",
    );
    if (!apply?.disabled)
      throw new Error("Duplicate-only import can be applied");
    checks.push(
      "Round-trip import skips existing bookmarks without creating copies",
    );
    return;
  }
  if (moba) {
    if (
      document.querySelectorAll('[aria-label="Skipped import entries"] p')
        .length !== 4
    )
      throw new Error("Unsupported/malformed MobaXterm entries disappeared");
    checks.push(
      "MobaXterm preview includes all five protocols and four explicit rejected entries",
    );
  }
  document
    .querySelector<HTMLButtonElement>('dialog [aria-label="Close dialog"]')!
    .click();
  await until(
    () => !document.querySelector("dialog[open]"),
    "Close discards import preview",
  );
  if (
    JSON.stringify((await invoke<Bootstrap>("bootstrap")).prefs) !==
    JSON.stringify(before)
  )
    throw new Error("Import preview changed preferences");
  checks.push("Import review and close leave existing preferences unchanged");
  await menu("Import");
  await until(
    () => !!document.querySelector('dialog[aria-label="Import sessions"]'),
    "Import review can be reopened",
  );
  const apply = Array.from(
    document.querySelectorAll<HTMLButtonElement>("dialog button"),
  ).find((b) => b.textContent?.trim() === "Import sessions")!;
  apply.click();
  await until(
    async () =>
      !document.querySelector("dialog[open]") &&
      (await invoke<Bootstrap>("bootstrap")).prefs.profiles.length ===
        4 + additions,
    "Confirm appends reviewed sessions without replacing originals",
  );
  const after = (await invoke<Bootstrap>("bootstrap")).prefs;
  if (moba) {
    const icon = after.profiles[4].icon;
    if (!icon?.startsWith("data:image/png;base64,"))
      throw new Error("Embedded MobaXterm PNG icon was lost on apply");
    const image = new Image();
    image.src = icon;
    await image.decode();
    if (image.naturalWidth !== 1 || image.naturalHeight !== 1)
      throw new Error("Imported synthetic PNG dimensions changed");
    checks.push(
      "Embedded MobaXterm PNG survives apply and decodes in the native WebView",
    );
  }
  if (
    JSON.stringify(after.profiles.slice(0, 4)) !==
    JSON.stringify(before.profiles)
  )
    throw new Error("Original bookmarks were modified");
  if (
    after.profiles
      .slice(4)
      .some(
        (p) =>
          p.id <= 4 ||
          (!moba && !external && !p.name.endsWith(" (imported)")) ||
          p.logging.enabled ||
          p.logging.file,
      )
  )
    throw new Error("Imported profiles lack fresh identity or logging reset");
  checks.push(
    "Originals are unchanged; additions have fresh IDs, distinct names and disabled logging",
  );
  if (
    ids.some((id) => !document.querySelector(`[data-live-id="${id}"]`)) ||
    document.querySelectorAll(".terminal-host").length !== 4
  )
    throw new Error("Import started or replaced live sessions");
  checks.push(
    "All four original live sessions survive; no imported session auto-connects",
  );
  const first = await invoke<{ token: number; profiles: Profile[] }>(
    "profiles_import_preview",
  );
  const second = await invoke<{ token: number; profiles: Profile[] }>(
    "profiles_import_preview",
  );
  let rejected = false;
  try {
    await invoke("profiles_import_apply", { token: first.token });
  } catch {
    rejected = true;
  }
  if (!rejected) throw new Error("Stale import review was accepted");
  checks.push("An older server-side review token cannot be applied");
  await invoke("profiles_import_cancel", { token: second.token });
  rejected = false;
  try {
    await invoke("profiles_import_apply", { token: second.token });
  } catch {
    rejected = true;
  }
  if (
    !rejected ||
    (await invoke<Bootstrap>("bootstrap")).prefs.profiles.length !==
      4 + additions
  )
    throw new Error("Cancelled preview was applied");
  checks.push("Cancelled review cannot be replayed and changes no bookmarks");
  await menu("Import");
  await until(
    () =>
      document.querySelectorAll(".session-import-list details").length === 0 &&
      document
        .querySelector('[aria-label="Duplicate import entries"]')
        ?.textContent?.includes(`${additions} duplicate`) === true,
    "Repeated import skips every already imported session",
  );
  if (
    !document.querySelector<HTMLButtonElement>("dialog button.primary")
      ?.disabled
  )
    throw new Error("Repeated import remains enabled");
  checks.push(
    "Duplicate-only review disables Import and preserves existing bookmarks",
  );
}

export async function checkSync(ids: number[], until: Until, checks: string[]) {
  const menu = menuWith(until);
  if (document.querySelector("dialog[open]")) button("Cancel").click();
  await until(
    () => !document.querySelector("dialog[open]"),
    "Import review closes before sync",
  );
  const pending = await invoke<Bootstrap>("bootstrap");
  await menu("Sync");
  await until(
    () => !!button("Choose folder and passphrase"),
    "Sync explains the shared folder before setup",
  );
  await invoke("capture_still", { name: "sync-setup" });
  await new Promise((resolve) => setTimeout(resolve, 1000));
  button("WebDAV server").click();
  await until(
    () =>
      !!document.querySelector('dialog input[type="url"]') &&
      button("Sign in and set passphrase")?.disabled === true &&
      !document.querySelector('dialog input[type="password"]'),
    "WebDAV setup needs an address and collects no password in the page",
  );
  await invoke("capture_still", { name: "sync-webdav" });
  await new Promise((resolve) => setTimeout(resolve, 1000));
  button("Shared folder").click();
  await until(
    () => !!button("Choose folder and passphrase"),
    "Setup returns to the shared folder",
  );
  button("Choose folder and passphrase").click();
  await until(
    () =>
      document
        .querySelector('[aria-label="To this PC"]')
        ?.textContent?.includes("Example NAS") === true &&
      !!document.querySelector('[aria-label="To the other PCs"]'),
    "Sync previews both directions from an encrypted file",
  );
  if (
    (await invoke<Bootstrap>("bootstrap")).prefs.profiles.length !==
    pending.prefs.profiles.length
  )
    throw new Error("Sync preview changed sessions");
  const refused = await invoke("sync_set_automatic", { enabled: true }).then(
    () => false,
    () => true,
  );
  if (!refused) throw Error("Automatic sync bypassed the first manual review");
  await invoke("capture_still", { name: "sync-preview" });
  await new Promise((resolve) => setTimeout(resolve, 1000));
  button("Apply and sync").click();
  await until(
    () =>
      document
        .querySelector('dialog [role="status"]')
        ?.textContent?.includes("Sync finished") === true,
    "Sync applies the preview and publishes this PC",
  );
  const synced = (await invoke<Bootstrap>("bootstrap")).prefs.profiles;
  if (
    synced.length !== pending.prefs.profiles.length + 1 ||
    !synced.some((p) => p.name === "Example NAS")
  )
    throw new Error("Sync did not add the remote session once");
  button("Sync now").click();
  await until(
    () =>
      document
        .querySelector('dialog [role="status"]')
        ?.textContent?.includes("up to date") === true,
    "A second sync finds nothing to change",
  );
  const automatic = () =>
    document.querySelector<HTMLInputElement>(
      ".sync-dialog input[type=checkbox]",
    );
  const syncStatus = () =>
    invoke<{ automatic: boolean; last_sync: number }>("sync_status");
  if (automatic()?.checked || (await syncStatus()).automatic)
    throw Error("Automatic sync must be opt-in");
  automatic()!.click();
  await until(
    () => automatic()?.checked === true && !automatic()?.disabled,
    "Automatic sync is enabled on this PC",
  );
  const baseline = (await syncStatus()).last_sync;
  await until(() => {
    const dialog = document.querySelector<HTMLElement>(".sync-dialog");
    const location = dialog?.querySelector(".sync-path");
    const action = dialog?.querySelector(".dialog-actions .primary");
    return (
      !!dialog &&
      !!location &&
      !!action &&
      dialog.scrollWidth <= dialog.clientWidth &&
      location.scrollWidth <= location.clientWidth &&
      action.getBoundingClientRect().right <=
        dialog.getBoundingClientRect().right
    );
  }, "Sync location and actions fit without horizontal scrolling");
  const dialog = document.querySelector<HTMLElement>(".sync-dialog")!;
  const location = dialog.querySelector<HTMLElement>(".sync-location")!;
  const chrome = document.documentElement.style.cssText;
  const rgb = (hex: string) =>
    `rgb(${[1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)).join(", ")})`;
  try {
    dialog.style.width = "320px";
    for (const theme of themes) {
      applyChrome(theme);
      if (
        getComputedStyle(dialog).backgroundColor !== rgb(theme.ui.chrome) ||
        getComputedStyle(location).backgroundColor !== rgb(theme.ui.side) ||
        dialog.scrollWidth > dialog.clientWidth ||
        location.scrollWidth > location.clientWidth
      ) {
        throw Error(`Sync layout or palette mismatch for ${theme.id}`);
      }
    }
  } finally {
    document.documentElement.style.cssText = chrome;
    dialog.style.removeProperty("width");
  }
  checks.push(`Compact sync dialog fits all ${themes.length} themes`);
  await invoke("capture_still", { name: "sync-automatic" });
  await new Promise((resolve) => setTimeout(resolve, 1000));
  document
    .querySelector<HTMLButtonElement>(
      ".sync-dialog .dialog-actions button:last-child",
    )!
    .click();
  await until(
    () => !document.querySelector("dialog[open]"),
    "Sync closes before background work",
  );
  await new Promise((resolve) => setTimeout(resolve, 9000));
  await until(
    async () => (await syncStatus()).last_sync > baseline,
    "Automatic encrypted sync completes without a dialog",
  );
  await until(
    () =>
      document
        .querySelector(".session-list")
        ?.textContent?.includes("Studio NAS") === true,
    "The background sync shows a rename delivered by another device",
  );
  await menu("Sync");
  await until(
    () => automatic()?.checked === true,
    "Sync remembers the local opt-in",
  );
  automatic()!.click();
  await until(
    async () =>
      automatic()?.checked === false && !(await syncStatus()).automatic,
    "Automatic sync can be disabled without disconnecting",
  );
  const disabled = await invoke("sync_preview", { automatic: true }).then(
    () => false,
    () => true,
  );
  if (!disabled) throw Error("An automatic check ran after opt-out");
  button("Stop syncing").click();
  await until(
    () =>
      document
        .querySelector("dialog[open]")
        ?.textContent?.includes("Stop syncing on this PC?") === true,
    "Stopping asks first",
  );
  button("Stop syncing").click();
  await until(
    () => !!button("Choose folder and passphrase"),
    "Stopping returns to setup and keeps sessions",
  );
  if (
    (await invoke<Bootstrap>("bootstrap")).prefs.profiles.length !==
      synced.length ||
    ids.some((id) => !document.querySelector(`[data-live-id="${id}"]`))
  )
    throw new Error("Stopping sync changed sessions");
}
