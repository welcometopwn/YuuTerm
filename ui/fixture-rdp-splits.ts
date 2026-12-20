import { invoke } from "@tauri-apps/api/core";

type Placement = {
  connected: boolean;
  visible: boolean;
  fullscreen: boolean;
  finished: boolean;
  events: { kind: string }[];
  bounds: { x: number; y: number; width: number; height: number };
  remote_size: [number, number];
};

export async function checkRdpSplits(layout: (n: number) => void) {
  const checks: string[] = [];
  const pause = (ms: number) =>
    new Promise((resolve) => setTimeout(resolve, ms));
  const until = async (
    check: () => boolean | Promise<boolean>,
    name: string,
  ) => {
    const end = Date.now() + 30000;
    while (Date.now() < end) {
      if (await check()) {
        checks.push(name);
        return;
      }
      await pause(120);
    }
    throw new Error(name);
  };
  const query = (selector: string) =>
    document.querySelector<HTMLElement>(selector);
  const surface = () => query("[data-rdp-id]");
  const pane = (n: number) => query(`[data-pane-index="${n}"]`)!;
  const id = () => Number(surface()?.dataset.rdpId);
  const scale = Math.round(devicePixelRatio * 100);
  const action = (action: string) =>
    invoke<Placement>("rdp_session", { id: id(), action, bounds: null, scale });
  const status = () => action("status");
  const center = (el: Element) => {
    const r = el.getBoundingClientRect();
    return [r.left + r.width / 2, r.top + r.height / 2] as const;
  };
  const drag = async (el: Element, x: number, y: number, cancel = false) => {
    const [a, b] = center(el);
    const send = (
      type: string,
      clientX: number,
      clientY: number,
      buttons: number,
    ) =>
      el.dispatchEvent(
        new PointerEvent(type, {
          bubbles: true,
          cancelable: true,
          pointerType: "mouse",
          isPrimary: true,
          pointerId: 1,
          button: 0,
          buttons,
          clientX,
          clientY,
        }),
      );
    send("pointerdown", a, b, 1);
    send("pointermove", x, y, 1);
    await pause(200);
    if (cancel)
      window.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", cancelable: true }),
      );
    send("pointerup", x, y, 0);
    await pause(200);
  };
  try {
    await until(
      async () =>
        !!id() &&
        (await status()).events.some((e) => e.kind === "login_complete"),
      "Windows logon completed in the RDP pane",
    );
    const original = id();
    const placed = async (n: number) => {
      const s = await status();
      const bounds = surface()!.getBoundingClientRect();
      return (
        id() === original &&
        pane(n)?.contains(surface()) &&
        s.connected &&
        s.visible &&
        !s.fullscreen &&
        s.bounds.x === Math.round(bounds.left * devicePixelRatio) &&
        s.bounds.y === Math.round(bounds.top * devicePixelRatio) &&
        s.bounds.x + s.bounds.width ===
          Math.round(bounds.right * devicePixelRatio) &&
        s.bounds.y + s.bounds.height ===
          Math.round(bounds.bottom * devicePixelRatio) &&
        s.remote_size[0] === (s.bounds.width & ~1) &&
        s.remote_size[1] === s.bounds.height
      );
    };
    layout(2);
    await until(
      async () =>
        (await placed(0)) &&
        !!pane(1)?.querySelector(".pane-connections button"),
      "F2 keeps the native RDP bounds and resolution aligned",
    );
    pane(1)
      .querySelector<HTMLButtonElement>(".pane-connections button")!
      .click();
    await until(() => {
      const trust = [...document.querySelectorAll("dialog button")].find(
        (b) => b.textContent?.trim() === "Trust and save",
      );
      if (trust) (trust as HTMLButtonElement).click();
      return (
        !!pane(1)?.querySelector(".terminal-host") &&
        !!pane(1).querySelector(".dot.connected")
      );
    }, "A real SSH session opens beside RDP");
    const ssh = pane(1),
      terminal = ssh.querySelector(".terminal-host"),
      sshId = ssh.dataset.liveId;
    const width = surface()!.getBoundingClientRect().width;
    const resize = async (
      key: string,
      dx: number,
      dy: number,
      cancel = false,
    ) => {
      const el = query(`[data-split="${key}"]`)!;
      const [x, y] = center(el);
      await drag(el, x + dx, y + dy, cancel);
    };
    await resize("two", 90, 0);
    await until(
      async () =>
        surface()!.getBoundingClientRect().width > width + 60 &&
        (await placed(0)),
      "Dragging F2 updates the RDP control and its requested resolution",
    );
    const before = surface()!.getBoundingClientRect().width;
    await resize("two", -130, 0, true);
    await until(
      async () =>
        Math.abs(surface()!.getBoundingClientRect().width - before) < 1 &&
        (await placed(0)),
      "Escape restores the native RDP bounds",
    );
    query('[data-split="two"]')!.dispatchEvent(
      new MouseEvent("dblclick", { bubbles: true }),
    );
    await until(
      async () =>
        Math.abs(surface()!.getBoundingClientRect().width - width) < 1 &&
        (await placed(0)),
      "Double-click centers the split",
    );
    layout(4);
    await until(
      async () => !!pane(3) && (await placed(0)),
      "F3 keeps both live connections",
    );
    await resize("left", 0, 35);
    await resize("right", 0, -36);
    await until(
      async () =>
        pane(0).offsetHeight > pane(1).offsetHeight + 40 && (await placed(0)),
      "Independent row dividers resize the native control",
    );
    const move = async (from: number, to: number) => {
      const grip = pane(from).querySelector(".pane-title")!;
      const dest = pane(to).querySelector(".pane-title") ?? pane(to);
      const [x, y] = center(dest);
      await drag(grip, x, y);
    };
    await move(0, 3);
    await until(() => placed(3), "RDP moves to an empty pane");
    await move(3, 1);
    await until(
      async () => pane(3) === ssh && (await placed(1)),
      "Swapping with SSH preserves native RDP placement",
    );
    const beforeFull = JSON.stringify((await status()).bounds);
    pane(1)
      .querySelector<HTMLButtonElement>('[aria-label="Full screen"]')!
      .click();
    await until(
      async () => (await status()).fullscreen,
      "Full screen opens from the moved RDP pane",
    );
    await pause(1000);
    await action("windowed");
    await until(
      async () =>
        (await placed(1)) &&
        JSON.stringify((await status()).bounds) === beforeFull,
      "Full screen restores the original split geometry",
    );
    if (
      pane(3) !== ssh ||
      ssh.dataset.liveId !== sshId ||
      !terminal?.isConnected ||
      !ssh.querySelector(".dot.connected") ||
      (await status()).events.filter((e) => e.kind === "login_complete")
        .length !== 1
    )
      throw Error("Session identity or connectivity changed");
    checks.push(
      "RDP and SSH stayed connected with unchanged session IDs and terminal view",
    );
    await move(3, 0);
    await until(() => pane(0) === ssh, "SSH occupies the first pane");
    await action("full_screen");
    await until(
      async () => (await status()).fullscreen,
      "Full screen opens again",
    );
    layout(1);
    await until(async () => {
      const s = await status();
      return !s.visible && !s.fullscreen && s.connected;
    }, "Hiding the pane exits full screen without disconnecting");
    layout(4);
    await until(() => placed(1), "Returning to F3 restores RDP");
    await action("full_screen");
    await until(
      async () => (await status()).fullscreen,
      "Full screen opens before disconnect",
    );
    await action("disconnect");
    await until(async () => {
      const s = await status();
      return s.finished && !s.fullscreen;
    }, "Disconnect leaves full screen");
    await invoke("capture_report", { checks, passed: true });
  } catch (error) {
    checks.push(("FAILED: " + String(error)).slice(0, 390));
    const s = await status().catch(() => null);
    const r = surface()?.getBoundingClientRect();
    if (s && r)
      checks.push(
        JSON.stringify({
          pane: surface()?.closest<HTMLElement>(".pane")?.dataset.paneIndex,
          rect: [r.x, r.y, r.width, r.height],
          native: s.bounds,
          size: s.remote_size,
          visible: s.visible,
          full: s.fullscreen,
        }),
      );
    await invoke("capture_report", { checks, passed: false });
  }
}
