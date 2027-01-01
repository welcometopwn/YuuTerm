import { WebglAddon } from "@xterm/addon-webgl";

// In @xterm/addon-webgl 0.19.0 the renderer does not register its blink
// manager for disposal. Changing cursorBlink alone misses a DECSCUSR override.
// Remove this workaround when the upstream renderer owns the timer.
export class TerminalWebglAddon extends WebglAddon {
  override dispose() {
    const renderer = (
      this as WebglAddon & {
        _renderer?: { _cursorBlinkStateManager?: { dispose(): void } };
      }
    )._renderer;
    try {
      renderer?._cursorBlinkStateManager?.dispose();
    } finally {
      super.dispose();
    }
  }
}
