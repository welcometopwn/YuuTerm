import { useEffect, type CSSProperties, type ReactNode } from "react";
import { SquareTerminal } from "lucide-react";
import type { ITheme } from "@xterm/xterm";
import { fontStack, loadTerminalFont } from "./terminal-font";
import type { CursorStyle } from "./types";

type Color = "green" | "blue" | "yellow" | "red" | "cyan" | "magenta";

// xterm.js defaults for themes that leave the ANSI colors unset.
export const xtermDefaults: Record<Color, string> = {
  red: "#cd3131",
  green: "#0dbc79",
  yellow: "#e5e510",
  blue: "#2472c8",
  magenta: "#bc3fbc",
  cyan: "#11a8cd",
};

export function TerminalPreview({
  theme,
  label,
  fontFamily,
  fontSize,
  cursorStyle,
  blink,
}: {
  theme: ITheme;
  label: string;
  fontFamily: string;
  fontSize: number;
  cursorStyle: CursorStyle;
  blink: boolean;
}) {
  useEffect(() => {
    void loadTerminalFont(fontFamily);
  }, [fontFamily]);
  const c = (color: Color, text: ReactNode, bold = false) => (
    <span
      style={{
        color: theme[color] ?? xtermDefaults[color],
        fontWeight: bold ? 700 : undefined,
      }}
    >
      {text}
    </span>
  );
  const prompt = (
    <>
      {c("green", "user@server", true)} {c("blue", "~", true)} ${" "}
    </>
  );
  const style: CSSProperties = {
    background: theme.background,
    color: theme.foreground,
    fontFamily: fontStack(fontFamily),
    fontSize: Math.min(32, Math.max(8, fontSize || 14)),
  };
  return (
    <div className="preview-frame">
      <div className="preview-caption">
        <SquareTerminal size={15} aria-hidden /> Live preview
        <span>{label}</span>
      </div>
      <div
        className="terminal-preview"
        style={style}
        aria-label="Terminal preview"
      >
        <div>
          {prompt}
          {c("cyan", "git")} status --short
        </div>
        <div>
          {c("green", " M")} {" src/terminal.ts"}
        </div>
        <div>
          {c("red", "??")}
          {"  "}
          {c("blue", "themes/", true)}
        </div>
        <div>
          {prompt}
          <span
            className={`terminal-preview-cursor ${cursorStyle.toLowerCase()} ${blink ? "blink" : ""}`}
            style={{ color: theme.cursor ?? theme.foreground }}
            aria-label={`${cursorStyle} cursor${blink ? ", blinking" : ""}`}
          >
            {" "}
          </span>
        </div>
      </div>
    </div>
  );
}
