// One request per user selection or return from an overlay. Placement and
// connection complete independently. Status polls must never reclaim focus.
export class RdpFocus {
  private active = false;
  private placed = false;
  private connected = false;
  private visible = false;
  private revision = 0;
  private pending = false;
  private version = 0;
  private timer?: ReturnType<typeof setTimeout>;
  private readonly allowed: () => boolean;
  private readonly focus: () => Promise<boolean | undefined>;

  constructor(
    allowed: () => boolean,
    focus: () => Promise<boolean | undefined>,
  ) {
    this.allowed = allowed;
    this.focus = focus;
  }

  cancel() {
    clearTimeout(this.timer);
    this.version++;
    this.pending = false;
  }

  select(active: boolean) {
    this.cancel();
    this.active = active;
    this.pending = active;
    this.flush();
  }

  hide() {
    this.placed = false;
    this.select(this.active);
  }

  placementComplete() {
    this.placed = true;
    this.flush();
  }

  // The control can become visible after placement. A late poll must not
  // undo newer native state, even when it arrives after the connect reply.
  status(revision: number, connected: boolean, visible: boolean) {
    if (revision <= this.revision) return false;
    this.revision = revision;
    if (this.connected && !connected) this.cancel();
    this.connected = connected;
    this.visible = visible;
    this.flush();
    return true;
  }

  private flush() {
    if (!this.pending || !this.placed || !this.connected || !this.visible)
      return;
    this.pending = false;
    const version = this.version;
    const attempt = async (retry: boolean) => {
      if (version !== this.version || !this.allowed()) return;
      // Only a native attempt that missed its target warrants another try.
      // An inactive window or another desktop owning focus returns no result.
      const focused = await this.focus().catch(() => undefined);
      if (retry && focused === false && version === this.version)
        this.timer = setTimeout(() => void attempt(false), 80);
    };
    // Let the click finish and the WebView settle its own focus first.
    this.timer = setTimeout(() => void attempt(true), 0);
  }
}
