import { invoke } from "@tauri-apps/api/core";

export async function checkRdpExtras() {
  const checks: string[] = [];
  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
  const connected = async () => {
    const id = Number(
      document.querySelector<HTMLElement>("[data-rdp-id]")?.dataset.rdpId,
    );
    if (!id) return false;
    const status = await invoke<{ connected: boolean }>("rdp_session", {
      id,
      action: "status",
      bounds: null,
      scale: 100,
    });
    return status.connected;
  };
  const until = async (
    test: () => Promise<boolean> | boolean,
    name: string,
    ms: number,
  ) => {
    const end = Date.now() + ms;
    while (Date.now() < end) {
      if (await Promise.resolve(test()).catch(() => false)) {
        checks.push(name);
        return;
      }
      await sleep(250);
    }
    throw Error(name);
  };
  const saveKey = () =>
    [...document.querySelectorAll<HTMLButtonElement>("button")]
      .find((b) => b.textContent?.trim() === "Trust and save")
      ?.click();
  try {
    await until(connected, "RDP connected", 60000);
    await until(
      () => !!document.querySelector(".rdp-tools"),
      "Remote tools opened without a click",
      10000,
    );
    await until(
      () => {
        saveKey();
        return !!document.querySelector(".rdp-tools .dot.connected");
      },
      "Remote tools signed in without a prompt",
      45000,
    );
    await sleep(50000);
    await until(connected, "RDP stayed connected", 1000);
    await invoke("capture_report", { checks, passed: true });
  } catch (error) {
    checks.push(`FAILED: ${String(error)}`);
    await invoke("capture_report", { checks, passed: false });
  }
}
