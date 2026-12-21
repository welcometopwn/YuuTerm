import { invoke } from "@tauri-apps/api/core";
import {
  clampSplit,
  readWorkspaceLayout,
  splitBounds,
  type SplitRatios,
} from "./workspace-layout";

type Key = keyof SplitRatios;
type Until = (
  f: () => boolean | Promise<boolean>,
  name: string,
) => Promise<void>;

const tolerance = 0.015;
const near = (a: number, b: number, within = tolerance) =>
  Math.abs(a - b) <= within;
const frames = () =>
  new Promise<void>((resolve) =>
    requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
  );

export async function checkSplits(
  ids: number[],
  until: Until,
  checks: string[],
) {
  const workspace = () => document.querySelector<HTMLElement>(".workspace")!;
  const pane = (index: number) =>
    document.querySelector<HTMLElement>(
      `.workspace .pane[data-pane-index="${index}"]`,
    );
  const rect = (index: number) => pane(index)!.getBoundingClientRect();
  const handle = (key: Key) =>
    document.querySelector<HTMLElement>(`[data-split="${key}"]`);
  const order = () => workspace().dataset.panes ?? "";
  const stored = () => readWorkspaceLayout(localStorage).splits;
  const layoutKey = async (key: string, layout: number) => {
    document
      .querySelector(".pane.focused .xterm-helper-textarea, body")!
      .dispatchEvent(
        new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }),
      );
    await until(
      () => workspace().classList.contains(`layout-${layout}`),
      `${key} selects ${layout} panes`,
    );
    await frames();
  };
  const measured = (key: Key) => {
    const box = workspace().getBoundingClientRect();
    if (key === "two" || key === "four")
      return ((rect(0).right + rect(1).left) / 2 - box.left) / box.width;
    const [top, bottom] = key === "left" ? [0, 2] : [1, 3];
    return ((rect(top).bottom + rect(bottom).top) / 2 - box.top) / box.height;
  };
  const axis = (key: Key) => (key === "two" || key === "four" ? "x" : "y");
  const extent = (key: Key) => {
    const box = workspace().getBoundingClientRect();
    return axis(key) === "x" ? box.width : box.height;
  };
  const center = (element: Element) => {
    const box = element.getBoundingClientRect();
    return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
  };
  const pointer = (
    target: Element,
    type: string,
    x: number,
    y: number,
    buttons: number,
  ) =>
    target.dispatchEvent(
      new PointerEvent(type, {
        bubbles: true,
        cancelable: true,
        composed: true,
        pointerId: 1,
        pointerType: "mouse",
        isPrimary: true,
        button: type === "pointermove" ? -1 : 0,
        buttons,
        clientX: x,
        clientY: y,
      }),
    );
  const press = async (target: Element, x: number, y: number) => {
    if (!target.contains(document.elementFromPoint(x, y)))
      throw new Error(
        `The ${target.getAttribute("data-split") ?? "pane title"} handle is covered`,
      );
    pointer(target, "pointerdown", x, y, 1);
    await frames();
  };
  const move = async (target: Element, x: number, y: number) => {
    pointer(target, "pointermove", x, y, 1);
    await frames();
  };
  const offset = (key: Key, pixels: number) =>
    axis(key) === "x" ? { x: pixels, y: 0 } : { x: 0, y: pixels };
  const drag = async (key: Key, pixels: number, end = "pointerup") => {
    const target = handle(key)!;
    const start = center(target);
    const delta = offset(key, pixels);
    await press(target, start.x, start.y);
    await move(target, start.x + delta.x / 2, start.y + delta.y / 2);
    await move(target, start.x + delta.x, start.y + delta.y);
    pointer(target, end, start.x + delta.x, start.y + delta.y, 0);
    await frames();
  };
  const settle = async (key: Key, value: number, name: string) => {
    await until(
      () => near(measured(key), value) && near(stored()[key], value),
      name,
    );
  };
  const dragTo = async (key: Key, value: number) => {
    const target = clampSplit(value, extent(key), axis(key));
    await drag(key, (target - measured(key)) * extent(key));
    await settle(key, target, `${key} split moves to ${target.toFixed(2)}`);
  };
  const heights = () => [0, 1, 2, 3].map((index) => rect(index).height);

  await layoutKey("F3", 4);
  await until(
    () =>
      [0, 1, 2, 3].every((index) => pane(index)?.offsetParent) &&
      ids.every((id) => document.querySelector(`[data-live-id="${id}"]`)) &&
      document.querySelectorAll(".terminal-host").length === 4,
    "Four live SSH panes are indexed in row-major order",
  );
  if (
    !(["four", "left", "right"] as Key[]).every((key) => handle(key)) ||
    handle("two")?.offsetParent
  )
    throw new Error("F3 does not expose exactly its three split handles");
  {
    const [a, b, c, d] = [0, 1, 2, 3].map(rect);
    if (
      !near(a.top, b.top, 0.5) ||
      !near(c.top, d.top, 0.5) ||
      a.right > b.left ||
      c.right > d.left ||
      a.bottom > c.top ||
      b.bottom > d.top
    )
      throw new Error("Four panes are not arranged in row-major order");
  }
  for (const key of ["four", "left", "right"] as Key[])
    if (!near(measured(key), clampSplit(stored()[key], extent(key), axis(key))))
      throw new Error(`Rendered ${key} split ignores the stored ratio`);
  checks.push(
    "F3 shows three split handles and renders the stored ratios in row-major panes",
  );

  const fourStart = measured("four");
  await drag("four", 120);
  const fourMoved = clampSplit(
    fourStart + 120 / extent("four"),
    extent("four"),
    "x",
  );
  await settle("four", fourMoved, "Dragging the vertical F3 split resizes");
  {
    const [a, b, c, d] = [0, 1, 2, 3].map(rect);
    if (!near(a.width, c.width, 1.5) || !near(b.width, d.width, 1.5))
      throw new Error("F3 columns do not share one vertical split");
  }
  checks.push(
    "Dragging the F3 vertical split by 120 px resizes both rows and persists",
  );

  for (const [key, still] of [
    ["left", [1, 3]],
    ["right", [0, 2]],
  ] as [Key, number[]][]) {
    const before = heights();
    const start = measured(key);
    const other = key === "left" ? "right" : "left";
    const otherStart = stored()[other];
    const pixels = key === "left" ? 90 : -90;
    await drag(key, pixels);
    await settle(
      key,
      clampSplit(start + pixels / extent(key), extent(key), "y"),
      `Dragging the ${key} split resizes its column`,
    );
    const after = heights();
    if (still.some((index) => !near(after[index], before[index], 1)))
      throw new Error(`Dragging the ${key} split moved the other column`);
    if (stored()[other] !== otherStart)
      throw new Error(`Dragging the ${key} split changed the ${other} ratio`);
  }
  if (near(measured("left"), measured("right"), 0.05))
    throw new Error("Left and right row splits are not independent");
  checks.push(
    "Left and right row splits move independently and persist separately",
  );

  for (const key of ["four", "left"] as Key[]) {
    const size = extent(key);
    const [low, high] = splitBounds(size, axis(key));
    await drag(key, -size);
    await settle(key, low, `${key} split stops at its lower bound`);
    await drag(key, size);
    await settle(key, high, `${key} split stops at its upper bound`);
  }
  {
    const smallest = Math.min(...[0, 1, 2, 3].map((i) => rect(i).width));
    const lowest = Math.min(rect(0).height, rect(2).height);
    if (smallest < 238 || lowest < 118)
      throw new Error(
        `Pane shrank below minimum size: ${smallest}x${lowest} px`,
      );
  }
  checks.push(
    "Extreme drags stop at 240 px columns and 120 px rows without crossing",
  );
  await drag("right", extent("right"));
  const narrow = pane(3)!;
  const disconnect = narrow.querySelector('[aria-label="Disconnect"]')!;
  if (
    disconnect.getBoundingClientRect().right > rect(3).right + 1 ||
    narrow.querySelector(".terminal-host")!.getBoundingClientRect().height < 35
  )
    throw new Error(
      "Narrowest pane clips the toolbar or crowds out the terminal",
    );
  checks.push("Small panes keep the disconnect button and terminal visible");

  for (const key of ["four", "left", "right"] as Key[]) {
    const target = handle(key)!;
    pointer(target, "pointerdown", center(target).x, center(target).y, 1);
    pointer(target, "pointerup", center(target).x, center(target).y, 0);
    target.dispatchEvent(
      new MouseEvent("dblclick", {
        bubbles: true,
        cancelable: true,
        button: 0,
        detail: 2,
        clientX: center(target).x,
        clientY: center(target).y,
      }),
    );
    await settle(key, 0.5, `Double-click resets the ${key} split`);
  }
  checks.push("Double-clicking each F3 split restores equal halves");

  for (const key of ["four", "left"] as Key[]) {
    const target = handle(key)!;
    target.focus();
    if (document.activeElement !== target)
      throw new Error(`The ${key} split cannot take keyboard focus`);
    const [grow, shrink] =
      axis(key) === "x"
        ? ["ArrowRight", "ArrowLeft"]
        : ["ArrowDown", "ArrowUp"];
    const start = measured(key);
    const keydown = (name: string) =>
      target.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: name,
          bubbles: true,
          cancelable: true,
        }),
      );
    keydown(grow);
    await until(
      () => measured(key) > start + 0.005 && stored()[key] > start + 0.005,
      `${grow} grows the ${key} split`,
    );
    keydown(shrink);
    keydown(shrink);
    await until(
      () => measured(key) < start - 0.005 && stored()[key] < start - 0.005,
      `${shrink} shrinks the ${key} split`,
    );
    keydown(grow);
    await settle(key, start, `Arrow keys return the ${key} split`);
  }
  checks.push(
    "Arrow keys move focused vertical and horizontal splits and persist",
  );

  {
    const before = measured("four");
    const saved = stored().four;
    const target = handle("four")!;
    const start = center(target);
    await press(target, start.x, start.y);
    await move(target, start.x + 60, start.y);
    await move(target, start.x + 150, start.y);
    await until(
      () => measured("four") > before + 0.05,
      "The split follows the pointer during a drag",
    );
    pointer(target, "pointercancel", start.x + 150, start.y, 0);
    await settle("four", before, "Pointer cancel rolls the split back");
    if (stored().four !== saved)
      throw new Error("Pointer cancel persisted the abandoned split");
    pointer(target, "pointermove", start.x - 200, start.y, 0);
    pointer(target, "pointerup", start.x - 200, start.y, 0);
    await frames();
    if (!near(measured("four"), before) || stored().four !== saved)
      throw new Error("Events after pointer cancel moved the split");
  }
  checks.push(
    "Pointer cancel restores the previous split and later events are ignored",
  );
  {
    const target = handle("left")!;
    const start = center(target);
    const before = stored().left;
    await press(target, start.x, start.y);
    await move(target, start.x, start.y + 110);
    window.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", cancelable: true }),
    );
    pointer(target, "pointerup", start.x, start.y + 110, 0);
    await settle(
      "left",
      before,
      "Escape cancels an active drag without saving",
    );
  }

  await dragTo("four", 0.42);
  await dragTo("left", 0.35);
  await dragTo("right", 0.62);
  const f3 = stored();
  await layoutKey("F2", 2);
  if (
    !handle("two")?.offsetParent ||
    (["four", "left", "right"] as Key[]).some(
      (key) => handle(key)?.offsetParent,
    )
  )
    throw new Error("F2 does not expose exactly its one split handle");
  if (!near(measured("two"), clampSplit(f3.two, extent("two"), "x")))
    throw new Error("F2 inherited the F3 column split");
  await dragTo("two", 0.66);
  await layoutKey("F3", 4);
  for (const key of ["four", "left", "right"] as Key[])
    if (
      !near(measured(key), clampSplit(f3[key], extent(key), axis(key))) ||
      stored()[key] !== f3[key]
    )
      throw new Error(`Changing the F2 split altered the F3 ${key} split`);
  await layoutKey("F2", 2);
  if (!near(measured("two"), stored().two) || !near(stored().two, 0.66))
    throw new Error("F2 split was not kept across a layout switch");
  checks.push(
    "F2 and F3 keep independent persisted column splits across layout switches",
  );

  await layoutKey("F3", 4);
  {
    const ratios = stored();
    const panesBefore = order().split(",");
    const sections = [0, 1, 2, 3].map((index) => pane(index)!);
    const hosts = sections.map((section) =>
      section.querySelector(".terminal-host")!,
    );
    const liveIds = sections.map((section) => section.dataset.liveId);
    const source = sections[0].querySelector<HTMLElement>(".pane-title")!;
    const from = center(source);
    const to = center(sections[3].querySelector(".pane-title")!);
    await press(source, from.x, from.y);
    await move(source, from.x + 12, from.y + 12);
    await move(source, (from.x + to.x) / 2, (from.y + to.y) / 2);
    await move(source, to.x, to.y);
    pointer(source, "pointerup", to.x, to.y, 0);
    await until(() => {
      const now = order().split(",");
      return (
        now[0] === panesBefore[3] &&
        now[3] === panesBefore[0] &&
        now[1] === panesBefore[1] &&
        now[2] === panesBefore[2]
      );
    }, "Dragging a pane title onto another pane swaps them");
    await frames();
    if (
      pane(0)!.dataset.liveId !== liveIds[3] ||
      pane(3)!.dataset.liveId !== liveIds[0] ||
      pane(0) !== sections[3] ||
      pane(3) !== sections[0] ||
      pane(0)!.querySelector(".terminal-host") !== hosts[3] ||
      pane(3)!.querySelector(".terminal-host") !== hosts[0] ||
      hosts.some((host) => !host.isConnected) ||
      document.querySelectorAll(".terminal-host").length !== 4
    )
      throw new Error("Pane swap replaced live terminal DOM nodes");
    if (JSON.stringify(stored()) !== JSON.stringify(ratios))
      throw new Error("Pane swap changed the split ratios");
    checks.push(
      "Dragging a pane title swaps panes and keeps the live terminal DOM nodes",
    );
  }

  await dragTo("four", 0.58);
  await dragTo("left", 0.6);
  await dragTo("right", 0.4);
  await frames();
  await new Promise((resolve) => setTimeout(resolve, 300));
  await invoke("capture_still", { name: "split-panes" });
  await new Promise((resolve) => setTimeout(resolve, 1500));
  checks.push("Unequal F3 splits are captured as split-panes");

  const tabOrder = () =>
    [...document.querySelectorAll<HTMLElement>(".tabs .tab[data-tab-id]")].map(
      (tab) => tab.dataset.tabId!,
    );
  const tab = (id: string) =>
    document.querySelector<HTMLElement>(`.tabs .tab[data-tab-id="${id}"]`)!;
  const tabsBefore = tabOrder();
  const panesBefore = order();
  const activeBefore =
    document.querySelector<HTMLElement>(".tabs .tab.active")?.dataset.tabId;
  const hostsBefore = [...document.querySelectorAll(".terminal-host")];
  if (tabsBefore.length < 3) throw new Error("Tab reorder needs three tabs");
  const dragTab = async (id: string, x: number, end: string) => {
    const label = tab(id).querySelector("button")!;
    const from = center(label);
    await press(label, from.x, from.y);
    await move(label, (from.x + x) / 2, from.y);
    await move(label, x, from.y);
    const indicated = !!document.querySelector(
      ".tabs .tab.drop-before, .tabs .tab.drop-after",
    );
    pointer(label, end, x, from.y, 0);
    await frames();
    return indicated;
  };
  const third = tab(tabsBefore[2]).getBoundingClientRect();
  if (!(await dragTab(tabsBefore[0], third.right - 4, "pointercancel")))
    throw new Error("Tab drag shows no drop indicator");
  if (tabOrder().join() !== tabsBefore.join())
    throw new Error("Cancelled tab drag changed the order");
  {
    const label = tab(tabsBefore[0]).querySelector("button")!;
    const from = center(label);
    await press(label, from.x, from.y);
    await move(label, third.right - 4, from.y);
    window.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", cancelable: true }),
    );
    await frames();
    pointer(label, "pointerup", third.right - 4, from.y, 0);
    await frames();
    if (
      tabOrder().join() !== tabsBefore.join() ||
      document.querySelector(".tabs .tab.drop-before, .tabs .tab.drop-after")
    )
      throw new Error("Escape did not cancel the tab drag");
  }
  await dragTab(tabsBefore[0], third.right - 4, "pointerup");
  const moved = [
    tabsBefore[1],
    tabsBefore[2],
    tabsBefore[0],
    ...tabsBefore.slice(3),
  ];
  await until(
    () => tabOrder().join() === moved.join(),
    "Dragging a tab past its neighbours reorders the tab strip",
  );
  if (
    order() !== panesBefore ||
    document.querySelector<HTMLElement>(".tabs .tab.active")?.dataset.tabId !==
      activeBefore ||
    hostsBefore.some((host) => !host.isConnected) ||
    document.querySelector(".tabs .tab.dragging, .tabs .tab.drop-before")
  )
    throw new Error("Tab reorder disturbed panes, focus or terminals");
  const first = tab(tabsBefore[1]).getBoundingClientRect();
  await dragTab(tabsBefore[0], first.left + 4, "pointerup");
  await until(
    () => tabOrder().join() === tabsBefore.join(),
    "Dragging the tab back to the start restores the order",
  );
  checks.push(
    "Dragging tabs reorders the strip with a drop indicator, cancel and Escape keep the order and panes, focus and live terminals stay",
  );

  const marked = tabsBefore[2];
  async function tabAction(label: string) {
    tab(marked).dispatchEvent(
      new MouseEvent("contextmenu", {
        bubbles: true,
        cancelable: true,
        clientX: 480,
        clientY: 75,
      }),
    );
    const find = () =>
      [
        ...document.querySelectorAll<HTMLButtonElement>(".context-menu button"),
      ].find((b) => (b.getAttribute("aria-label") ?? b.textContent) === label);
    await until(() => !!find(), "Tab menu offers " + label);
    find()!.click();
  }
  await tabAction("Pin tab");
  await until(
    () => tabOrder()[0] === marked && !tab(marked).querySelector(".tab-close"),
    "Pinning moves a tab to the front and hides its close button",
  );
  tab(marked).dispatchEvent(
    new MouseEvent("auxclick", { bubbles: true, button: 1 }),
  );
  await tabAction("Teal tab");
  await until(
    () =>
      tab(marked).style.getPropertyValue("--tab-color") === "#65d9d4" &&
      order() === panesBefore,
    "Tab color survives pinning and middle click preserves the panes",
  );
  tab(marked).dispatchEvent(
    new MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
      clientX: 390,
      clientY: 75,
    }),
  );
  await until(
    () =>
      !!document.querySelector(".tab-swatches") &&
      !document
        .querySelector(".context-menu")
        ?.textContent?.includes("Show session"),
    "Tab palette opens without a redundant Show session entry",
  );
  await new Promise((resolve) => setTimeout(resolve, 300));
  await invoke("capture_still", { name: "tab-colors" });
  await new Promise((resolve) => setTimeout(resolve, 600));
  document
    .querySelector<HTMLElement>(".context-menu")!
    .dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
    );
  await frames();
  await tabAction("Unpin tab");
  await until(
    () =>
      !!tab(marked).querySelector(".tab-close") &&
      tabOrder().join() === tabsBefore.join(),
    "Unpinning restores the original position",
  );
  await tabAction("Reset tab color");
  await until(
    () => !tab(marked).style.getPropertyValue("--tab-color"),
    "Reset removes the color",
  );
  await tabAction("Edit session");
  await until(
    () => !!document.querySelector('.session-editor [aria-label="Purple"]'),
    "Session editor offers tab colors",
  );
  const purple = document.querySelector<HTMLButtonElement>(
    '.session-editor [aria-label="Purple"]',
  )!;
  const previous = purple.previousElementSibling as HTMLButtonElement;
  previous.focus();
  previous.dispatchEvent(
    new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }),
  );
  await until(
    () =>
      document.activeElement === purple &&
      purple.tabIndex === 0 &&
      previous.tabIndex === -1,
    "Arrow keys move the single color tab stop",
  );
  await new Promise((resolve) => setTimeout(resolve, 300));
  await invoke("capture_still", { name: "editor-tab-color" });
  await new Promise((resolve) => setTimeout(resolve, 600));
  [...document.querySelectorAll<HTMLButtonElement>("dialog button")]
    .find((b) => b.textContent?.trim() === "Save session")!
    .click();
  await until(
    () =>
      tab(marked).style.getPropertyValue("--tab-color") === "#c4a4ff" &&
      !document.querySelector("dialog[open]"),
    "Saving the editor applies the tab color",
  );
  await tabAction("Reset tab color");
  await until(
    () => !tab(marked).style.getPropertyValue("--tab-color"),
    "Reset removes the editor color",
  );
  const waiting = tabOrder().find(
    (id) => !tab(id).classList.contains("active"),
  )!;
  const waitingLive = Number(
    document.querySelector<HTMLElement>(`.pane[data-profile-id="${waiting}"]`)!
      .dataset.liveId,
  );
  const typeInto = (text: string) =>
    invoke("session_input", {
      id: waitingLive,
      bytes: Array.from(new TextEncoder().encode(text)),
    });
  await typeInto("\x07");
  await until(
    () => tab(waiting).dataset.attention === "bell",
    "A bell in a background tab marks that tab",
  );
  const firstBell = tab(waiting).querySelector(".tab-attention");
  await new Promise((resolve) => setTimeout(resolve, 1100));
  await typeInto("\x07");
  await until(
    () => tab(waiting).querySelector(".tab-attention") !== firstBell,
    "A later bell restarts the background tab animation",
  );
  await typeInto("\r\n[sudo] password for fixture: ");
  await until(
    () =>
      tab(waiting).dataset.attention === "input" &&
      !!tab(waiting).querySelector('[aria-label="Waiting for input"]'),
    "A password question in a background tab marks it as waiting for input",
  );
  await new Promise((resolve) => setTimeout(resolve, 300));
  await invoke("capture_still", { name: "tab-attention" });
  await new Promise((resolve) => setTimeout(resolve, 600));
  if (document.querySelector(".tab.active[data-attention]"))
    throw Error("The active tab must not be marked");
  tab(waiting).querySelector<HTMLButtonElement>("button")!.click();
  await until(
    () => !tab(waiting).dataset.attention,
    "Opening the marked tab clears the mark",
  );
  tab(activeBefore ?? tabsBefore[0])
    .querySelector<HTMLButtonElement>("button")!
    .click();
  // Force overflow independent of the test monitor width and font metrics.
  const strip = document.querySelector<HTMLElement>(".tabs")!;
  const previousWidth = strip.style.maxWidth;
  strip.style.maxWidth = "200px";
  try {
    await until(
      () => strip.scrollWidth > strip.clientWidth,
      "Narrow tab strip overflows",
    );
    strip.scrollLeft = 0;
    const wheel = (ctrlKey: boolean) =>
      new WheelEvent("wheel", {
        bubbles: true,
        cancelable: true,
        deltaY: 60,
        ctrlKey,
      });
    if (!strip.dispatchEvent(wheel(true)) || strip.scrollLeft)
      throw Error("Zoom gesture intercepted");
    if (strip.dispatchEvent(wheel(false)) || !strip.scrollLeft)
      throw Error("Wheel failed to scroll tabs");
    const firstTab = tab(tabsBefore[0]);
    const lastTab = tab(tabsBefore.at(-1)!);
    lastTab.querySelector<HTMLButtonElement>("button")!.click();
    await until(
      () =>
        lastTab.classList.contains("active") &&
        lastTab.getBoundingClientRect().right <=
          strip.getBoundingClientRect().right + 1,
      "Selecting a hidden tab reveals its right edge",
    );
    await new Promise((resolve) => setTimeout(resolve, 300));
    await invoke("capture_still", { name: "tab-overflow" });
    await new Promise((resolve) => setTimeout(resolve, 600));
    firstTab.querySelector<HTMLButtonElement>("button")!.click();
    await until(
      () => firstTab.classList.contains("active") && strip.scrollLeft < 1,
      "Selecting the first tab reveals its left edge",
    );
    if (tabOrder().join() !== tabsBefore.join())
      throw Error("Scrolling changed tab order");
    checks.push(
      "Wheel scrolls overflowing tabs and leaves zoom gestures alone",
    );
  } finally {
    strip.style.maxWidth = previousWidth;
    tab(activeBefore ?? tabsBefore[0])
      .querySelector<HTMLButtonElement>("button")!
      .click();
  }
  const last = pane(3)!.dataset.profileId;
  document
    .querySelector<HTMLButtonElement>(
      `[aria-label="Close SSH fixture ${last}"]`,
    )!
    .click();
  await until(
    () => !!pane(3)?.querySelector(".pane-connections"),
    "Closing one tab exposes a vacant destination",
  );
  await drag("four", extent("four"));
  await drag("right", extent("right"));
  const choice = pane(3)!.querySelector<HTMLButtonElement>(
    ".pane-connections button",
  )!;
  const to = center(choice);
  if (!choice.contains(document.elementFromPoint(to.x, to.y)))
    throw new Error("Empty pane chooser cannot be clicked at the minimum size");
  const source = pane(0)!;
  const address = source.querySelector<HTMLElement>(".pane-bar .endpoint")!;
  const from = center(address);
  await press(address, from.x, from.y);
  await move(address, to.x, to.y);
  pointer(address, "pointerup", to.x, to.y, 0);
  await until(
    () =>
      pane(3) === source &&
      !!pane(0)?.querySelector(".pane-connections") &&
      document.querySelectorAll(".terminal-host").length === 3,
    "Dragging an address into the smallest empty pane moves the session without opening another",
  );
  await dragTo("four", 0.58);
  await dragTo("right", 0.4);
  await until(
    () => !!document.querySelector('[aria-label="Reopen closed tab"]'),
    "A closed tab offers a reopen action",
  );
  window.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "T",
      ctrlKey: true,
      shiftKey: true,
      cancelable: true,
    }),
  );
  await until(
    () =>
      pane(0)?.dataset.profileId === last &&
      document.querySelectorAll(".terminal-host").length === 4 &&
      !!pane(0)?.dataset.liveId &&
      !ids.includes(Number(pane(0)?.dataset.liveId)),
    "Ctrl+Shift+T reopens the closed tab in a vacant pane with a new connection",
  );
  if (document.querySelector('[aria-label="Reopen closed tab"]'))
    throw Error("Reopen history retained an open tab");
}
