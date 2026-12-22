import { invoke } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { readWorkspaceLayout } from "./workspace-layout";
import { updateSplit } from "./use-workspace-layout";
import {
  readWorkspaces,
  writeWorkspaces,
  workspacesStorageKey,
  WORKSPACE_LIMIT,
  type SavedWorkspace,
} from "./saved-workspaces";

type Until = (
  f: () => boolean | Promise<boolean>,
  name: string,
) => Promise<void>;

const frames = () =>
  new Promise<void>((resolve) =>
    requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
  );
const near = (a: number, b: number) => Math.abs(a - b) <= 0.001;

export async function checkRestartedWorkspace(until: Until) {
  await until(
    () =>
      !!document.querySelector(".workspace.layout-2") &&
      document.querySelectorAll(
        "section[data-live-id] .pane-title .dot.connected",
      ).length === 4 &&
      near(readWorkspaceLayout(localStorage).splits.two, 0.3),
    "Cold launch after rename reopens all four SSH connections in the saved two-pane layout",
  );
  const pair = readWorkspaces(localStorage).find((w) => w.layout === 2)!;
  const pane = (id: number) =>
    document.querySelector<HTMLElement>(`section[data-profile-id="${id}"]`);
  const [first, ...others] = pair.tabs;
  const remaining = others.map(
    ({ profileId }) => pane(profileId)!.dataset.liveId,
  );
  await invoke("capture_still", { name: "before-key-rotation" });
  await new Promise((resolve) => setTimeout(resolve, 1000));
  document
    .querySelector<HTMLButtonElement>(
      `.tab[data-tab-id="${first.profileId}"] .tab-close`,
    )!
    .click();
  await until(
    () => !pane(first.profileId),
    "Close one session after the server key rotates",
  );
  await emit("workspace-open", pair.id);
  await until(() => {
    const failed = pane(first.profileId);
    return (
      !!failed?.textContent?.includes("HOST KEY CHANGED") &&
      !!failed.querySelector(".connect") &&
      others.every(
        ({ profileId }, i) =>
          pane(profileId)?.dataset.liveId === remaining[i] &&
          !!pane(profileId)?.querySelector(".pane-title .dot.connected"),
      )
    );
  }, "Changed host key blocks one restored session while the other three stay connected");
}

export async function checkWorkspaces(
  ids: number[],
  until: Until,
  checks: string[],
) {
  const workspace = () => document.querySelector<HTMLElement>(".workspace")!;
  const layoutIs = (n: number) => workspace().classList.contains(`layout-${n}`);
  const panes = () => workspace().dataset.panes ?? "";
  const tabs = () =>
    Array.from(
      document.querySelectorAll<HTMLElement>(".tab[data-tab-id]"),
      (tab) => Number(tab.dataset.tabId),
    );
  const liveIds = () =>
    Array.from(
      document.querySelectorAll<HTMLElement>("section[data-live-id]"),
      (section) => Number(section.dataset.liveId),
    )
      .sort((a, b) => a - b)
      .join(",");
  let expectedLives = [...ids].sort((a, b) => a - b).join(",");
  const stable = (label: string) => {
    if (liveIds() !== expectedLives)
      throw Error(`${label}: live sessions changed to ${liveIds()}`);
  };
  const dialog = () =>
    document.querySelector<HTMLDialogElement>("dialog[open].workspaces-dialog");
  const row = (name: string) =>
    Array.from(
      document.querySelectorAll<HTMLLIElement>(".workspace-list li"),
    ).find((li) => li.querySelector("strong")?.textContent === name);
  const button = (label: string) => {
    const found = document.querySelector<HTMLButtonElement>(
      `dialog[open].workspaces-dialog [aria-label="${label}"]`,
    );
    if (!found) throw Error(`Missing control: ${label}`);
    return found;
  };
  const type = (input: HTMLInputElement, value: string) => {
    Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    )!.set!.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const notice = () =>
    document.querySelector(".app-notice span")?.textContent ?? "";
  const stored = () => readWorkspaces(localStorage);
  const byName = (name: string) => {
    const found = stored().find((w) => w.name === name);
    if (!found) throw Error(`Workspace ${name} was not stored`);
    return found;
  };
  const openDialog = async () => {
    if (dialog()) return;
    document
      .querySelector<HTMLButtonElement>(
        '.workspace-actions [aria-label="Saved workspaces"]',
      )!
      .click();
    await until(() => !!dialog(), "Saved workspaces dialog opens");
  };
  const closeDialog = async () => {
    dialog()?.dispatchEvent(new Event("cancel", { cancelable: true }));
    await until(() => !dialog(), "Escape closes the workspaces dialog");
  };
  const layoutKey = async (key: string, n: number) => {
    document
      .querySelector(".pane.focused .xterm-helper-textarea, body")!
      .dispatchEvent(
        new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }),
      );
    await until(() => layoutIs(n), `${key} selects ${n} panes`);
    await frames();
  };
  const saveAs = async (name: string, viaKeyboard: boolean) => {
    await openDialog();
    const input = button("Workspace name") as unknown as HTMLInputElement;
    type(input, name);
    await frames();
    if (viaKeyboard) input.form!.requestSubmit();
    else
      document
        .querySelector<HTMLButtonElement>(
          'dialog[open] .workspace-save button[type="submit"]',
        )!
        .click();
    await until(() => !!row(name), `${name} appears in the saved list`);
  };

  localStorage.removeItem(workspacesStorageKey);
  await until(
    () => layoutIs(4) && tabs().length === 4 && liveIds() === expectedLives,
    "Four isolated SSH fixtures share the four-pane workspace",
  );
  const original = tabs();
  const originalPanes = panes();

  await openDialog();
  if (!document.querySelector(".workspace-empty"))
    throw Error("Empty workspace list has no explanation");
  await saveAs("Fixture quad", true);
  const quad = byName("Fixture quad");
  if (
    quad.tabs.map((t) => t.profileId).join(",") !== original.join(",") ||
    quad.layout !== 4 ||
    quad.panes.map((p) => p ?? "").join(",") !== originalPanes
  )
    throw Error("Saved workspace does not match the visible tabs and panes");
  if (!/^[0-9a-f-]{36}$/.test(quad.id))
    throw Error("Workspace ID is not a UUID");
  checks.push(
    "Enter in the name field saves a versioned workspace with UUID, tab order, panes and layout",
  );
  await closeDialog();

  await layoutKey("F2", 2);
  updateSplit("two", 0.3);
  await until(
    () => near(readWorkspaceLayout(localStorage).splits.two, 0.3),
    "Two-pane proportion is changed before saving",
  );
  await saveAs("Fixture pair", false);
  const pair = byName("Fixture pair");
  if (pair.layout !== 2 || !near(pair.splits.two, 0.3))
    throw Error("Pair workspace lost layout or split proportion");
  checks.push("Save button stores the two-pane layout with its split ratio");

  button("Restore Fixture quad").click();
  await until(
    () => !dialog() && layoutIs(4) && panes() === originalPanes,
    "Restore returns to four panes with the saved assignment",
  );
  if (!near(readWorkspaceLayout(localStorage).splits.two, quad.splits.two))
    throw Error("Restore did not apply the saved split proportions");
  if (document.querySelector("dialog[open]"))
    throw Error("A dialog, such as broadcast, is open after restore");
  stable("Restore");
  checks.push(
    "Restore applies layout, pane assignment and split ratios while keeping all four live session IDs",
  );

  await openDialog();
  button("Create desktop shortcut for Fixture pair").click();
  await until(
    () =>
      !!dialog()
        ?.querySelector(".workspace-status")
        ?.textContent?.includes("created"),
    "Creating the shortcut succeeds",
  );
  await closeDialog();
  await until(
    () =>
      layoutIs(2) && near(readWorkspaceLayout(localStorage).splits.two, 0.3),
    "Second launch with the generated shortcut restores the pair workspace",
  );
  const afterEvent = `${panes()}|${tabs().join(",")}`;
  await emit("workspace-open", pair.id);
  await emit("workspace-open", pair.id);
  await frames();
  await frames();
  if (`${panes()}|${tabs().join(",")}` !== afterEvent)
    throw Error("Repeated workspace-open requests changed the layout");
  stable("Repeated requests");
  checks.push(
    "Repeated workspace-open events for one ID are idempotent and never start new sessions",
  );

  await emit("workspace-open", "00000000-0000-4000-8000-00000000dead");
  await until(
    () => /no longer exists/.test(notice()),
    "Unknown workspace request reports an error",
  );
  if (!layoutIs(2) || `${panes()}|${tabs().join(",")}` !== afterEvent)
    throw Error("Unknown workspace request changed the layout");
  checks.push("Unknown workspace IDs are refused without touching tabs");

  document
    .querySelector<HTMLButtonElement>(
      '.workspace-actions [aria-label="Send to terminals"]',
    )!
    .click();
  const broadcast = () =>
    document.querySelector<HTMLDialogElement>(
      'dialog[open][aria-label="Send to terminals"]',
    );
  await until(() => !!broadcast(), "Broadcast dialog opens");
  const draft = broadcast()!.querySelector<HTMLTextAreaElement>(
    '[aria-label="Text to send"]',
  )!;
  Object.getOwnPropertyDescriptor(
    HTMLTextAreaElement.prototype,
    "value",
  )!.set!.call(draft, "fixture draft");
  draft.dispatchEvent(new Event("input", { bubbles: true }));
  await frames();
  await emit("workspace-open", quad.id);
  await until(
    () => /opens after the open dialog is closed/.test(notice()),
    "A workspace request during a dialog is deferred with a notice",
  );
  await frames();
  if (
    !broadcast() ||
    draft.value !== "fixture draft" ||
    !layoutIs(2) ||
    `${panes()}|${tabs().join(",")}` !== afterEvent
  )
    throw Error("A workspace request disturbed the open broadcast dialog");
  broadcast()!.dispatchEvent(new Event("cancel", { cancelable: true }));
  await until(
    () => !broadcast() && layoutIs(4) && panes() === originalPanes,
    "The deferred workspace opens once the dialog is closed",
  );
  stable("Deferred request");
  checks.push(
    "A shortcut request while a dialog is open keeps the broadcast draft and runs after the dialog closes",
  );

  const victim = original[3];
  const victimPane = () =>
    document.querySelector<HTMLElement>(`section[data-profile-id="${victim}"]`);
  const oldLive = victimPane()!.dataset.liveId!;
  const others = expectedLives
    .split(",")
    .filter((id) => id !== oldLive)
    .join(",");
  document
    .querySelector<HTMLButtonElement>(
      `.tab[data-tab-id="${victim}"] .tab-close`,
    )!
    .click();
  await until(
    () => !victimPane() && tabs().length === 3 && liveIds() === others,
    "Closing one SSH tab ends only that connection",
  );
  await openDialog();
  button("Restore Fixture quad").click();
  await until(
    () =>
      !dialog() &&
      tabs().join(",") === original.join(",") &&
      panes() === originalPanes &&
      !!victimPane()?.dataset.liveId &&
      victimPane()!.dataset.liveId !== oldLive &&
      !!victimPane()!.querySelector(".pane-title .dot.connected"),
    "Restore reconnects the closed SSH tab in its saved pane",
  );
  const reopened = victimPane()!.dataset.liveId!;
  const now = liveIds().split(",");
  if (
    now.length !== 4 ||
    !others.split(",").every((id) => now.includes(id)) ||
    !now.includes(reopened)
  )
    throw Error("Restoring a closed tab replaced other live sessions");
  expectedLives = liveIds();
  checks.push(
    "Manual restore reconnects a closed SSH tab while the other three connections keep their IDs",
  );

  const reversed: SavedWorkspace = {
    ...quad,
    id: crypto.randomUUID(),
    name: "Fixture reversed",
    tabs: [...quad.tabs].reverse(),
  };
  writeWorkspaces(localStorage, [...stored(), reversed]);
  await emit("workspace-open", reversed.id);
  await until(
    () => tabs().join(",") === [...original].reverse().join(","),
    "Restoring applies the saved tab order",
  );
  stable("Tab order");
  checks.push("Restore applies the saved tab order");

  await openDialog();
  button("Rename Fixture pair").click();
  await until(
    () => !!document.querySelector('[aria-label="New workspace name"]'),
    "Rename opens an inline editor",
  );
  const rename = document.querySelector<HTMLInputElement>(
    '[aria-label="New workspace name"]',
  )!;
  type(rename, "  Fixture pair renamed ");
  await frames();
  rename.form!.requestSubmit();
  await until(
    () => !!row("Fixture pair renamed"),
    "Renamed workspace is listed",
  );
  if (byName("Fixture pair renamed").id !== pair.id)
    throw Error("Rename changed the workspace ID");
  checks.push("Rename keeps the workspace ID and trims the name");

  button("Update Fixture quad").click();
  await until(
    () =>
      byName("Fixture quad").layout === 4 &&
      byName("Fixture quad").tabs[0].profileId === original[3],
    "Update stores the current tab order",
  );
  if (byName("Fixture quad").id !== quad.id)
    throw Error("Update changed the workspace ID");
  checks.push("Update overwrites tabs and layout in place");

  const restores = Array.from(
    document.querySelectorAll<HTMLButtonElement>(".workspace-restore"),
  );
  restores[0].focus();
  document.querySelector(".workspace-list")!.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "ArrowDown",
      bubbles: true,
      cancelable: true,
    }),
  );
  await until(
    () => document.activeElement === restores[1],
    "Arrow keys move between saved workspaces",
  );
  checks.push("Arrow keys move focus between saved workspaces");
  await closeDialog();

  const valid = quad.tabs[0];
  const stale: SavedWorkspace = {
    ...quad,
    id: crypto.randomUUID(),
    name: "Fixture stale",
    layout: 2,
    tabs: [
      valid,
      { profileId: 987654, signature: "0123456789abcdef" },
      { profileId: quad.tabs[1].profileId, signature: "0000000000000000" },
    ],
    panes: [987654, valid.profileId, null, null],
    focused: 0,
  };
  writeWorkspaces(localStorage, [...stored(), stale]);
  await openDialog();
  if (!row("Fixture stale")?.textContent?.includes("1 of 3 sessions available"))
    throw Error("Stale workspace does not report unavailable sessions");
  button("Restore Fixture stale").click();
  await until(
    () => /skipped 2 sessions/.test(notice()) && layoutIs(2),
    "Stale workspace restores only its valid target",
  );
  if (tabs().length !== 4 || tabs().includes(987654))
    throw Error("Stale restore closed unrelated tabs or opened a missing one");
  if (!panes().split(",").slice(0, 2).includes(String(valid.profileId)))
    throw Error("Valid target is not visible after a stale restore");
  stable("Stale restore");
  checks.push(
    "Missing and changed targets are skipped with a notice; unrelated tabs and live sessions remain",
  );

  const kept = stored();
  localStorage.setItem(workspacesStorageKey, "{");
  await openDialog();
  if (!document.querySelector(".workspace-empty"))
    throw Error("Damaged workspace storage was not treated as empty");
  await closeDialog();
  const full = Array.from({ length: WORKSPACE_LIMIT }, (_, i) => ({
    ...quad,
    id: crypto.randomUUID(),
    name: `Fixture bound ${i + 1}`,
  }));
  writeWorkspaces(localStorage, full);
  await openDialog();
  type(button("Workspace name") as unknown as HTMLInputElement, "One more");
  await frames();
  if (
    !document.querySelector<HTMLButtonElement>(
      'dialog[open] .workspace-save button[type="submit"]',
    )!.disabled
  )
    throw Error(`Saving beyond ${WORKSPACE_LIMIT} workspaces is possible`);
  await closeDialog();
  writeWorkspaces(localStorage, kept);
  checks.push(
    `Damaged storage reads as empty and saving stops at ${WORKSPACE_LIMIT} workspaces`,
  );

  await openDialog();
  button("Delete Fixture reversed").click();
  await until(
    () =>
      document.activeElement?.textContent === "Cancel" &&
      document.activeElement.previousElementSibling?.textContent === "Delete",
    "Workspace deletion focuses Cancel after Delete",
  );
  document.activeElement!.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "Escape",
      bubbles: true,
      cancelable: true,
    }),
  );
  await until(
    () =>
      !!dialog() &&
      !document.querySelector(".workspace-confirm") &&
      !!row("Fixture reversed"),
    "Escape dismisses only the deletion prompt",
  );
  button("Delete Fixture reversed").click();
  await until(
    () => !!document.querySelector(".workspace-confirm .danger"),
    "Delete asks again",
  );
  document
    .querySelector<HTMLButtonElement>(".workspace-confirm .danger")!
    .click();
  await until(
    () =>
      !row("Fixture reversed") && !stored().some((w) => w.id === reversed.id),
    "Confirmed delete removes the workspace",
  );
  checks.push("Delete requires confirmation and removes only that workspace");
  if (button("Create desktop shortcut for Fixture quad").disabled)
    throw Error("Desktop shortcut action is unavailable");
  checks.push("Each workspace offers a Create desktop shortcut action");
  stable("Dialog actions");

  await closeDialog();
  await emit("workspace-open", quad.id);
  await until(
    () => layoutIs(4) && tabs().join(",") === [...original].reverse().join(","),
    "Final restore returns to the updated four-pane workspace",
  );
  stable("Final restore");
  writeWorkspaces(
    localStorage,
    stored().filter((w) => w.id !== stale.id),
  );
  await openDialog();
  button("Workspace name").focus();
  await frames();
  await new Promise((resolve) => setTimeout(resolve, 300));
  await invoke("capture_still", { name: "workspaces" });
  await new Promise((resolve) => setTimeout(resolve, 1500));
  if (!dialog()) throw Error("Workspaces dialog closed during the capture");
  await closeDialog();
}
