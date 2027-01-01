import palettes from "./chrome-colors.json" with { type: "json" };
import type { ITheme } from "@xterm/xterm";

/** App chrome colors; applied as CSS custom properties on the document. */
interface Chrome {
  text: string;
  chrome: string;
  side: string;
  surface: string;
  line: string;
  muted: string;
  accent: string;
  control: string;
  controlLine: string;
  field: string;
  primary: string;
  primaryLine: string;
}

export interface Theme {
  id: string;
  label: string;
  ui: Chrome;
  terminal: ITheme;
}

/** ANSI 0–15 in xterm.js order: normal then bright. */
const ansi = (c: string[]): ITheme => {
  const names = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
  ];
  const theme: Record<string, string> = {};
  names.forEach((name, i) => {
    theme[name] = c[i];
    theme["bright" + name[0].toUpperCase() + name.slice(1)] = c[i + 8];
  });
  return theme as ITheme;
};

// Palettes follow each project's published colors (MIT or Apache-2.0); see
// docs/themes.md for sources.
export const themes: Theme[] = [
  {
    id: "neutral",
    label: "Neutral dark",
    ui: palettes["neutral"],
    terminal: {
      background: "#151619",
      foreground: "#dedfe3",
      cursor: "#c6c9d0",
      selectionBackground: "#435669",
    },
  },
  {
    id: "catppuccin-mocha",
    label: "Catppuccin Mocha",
    ui: palettes["catppuccin-mocha"],
    terminal: {
      background: "#1e1e2e",
      foreground: "#cdd6f4",
      cursor: "#f5e0dc",
      selectionBackground: "#45475a",
      ...ansi([
        "#45475a",
        "#f38ba8",
        "#a6e3a1",
        "#f9e2af",
        "#89b4fa",
        "#f5c2e7",
        "#94e2d5",
        "#bac2de",
        "#585b70",
        "#f38ba8",
        "#a6e3a1",
        "#f9e2af",
        "#89b4fa",
        "#f5c2e7",
        "#94e2d5",
        "#a6adc8",
      ]),
    },
  },
  {
    id: "catppuccin-macchiato",
    label: "Catppuccin Macchiato",
    ui: palettes["catppuccin-macchiato"],
    terminal: {
      background: "#24273a",
      foreground: "#cad3f5",
      cursor: "#f4dbd6",
      selectionBackground: "#494d64",
      ...ansi([
        "#494d64",
        "#ed8796",
        "#a6da95",
        "#eed49f",
        "#8aadf4",
        "#f5bde6",
        "#8bd5ca",
        "#b8c0e0",
        "#5b6078",
        "#ed8796",
        "#a6da95",
        "#eed49f",
        "#8aadf4",
        "#f5bde6",
        "#8bd5ca",
        "#a5adcb",
      ]),
    },
  },
  {
    id: "catppuccin-frappe",
    label: "Catppuccin Frappé",
    ui: palettes["catppuccin-frappe"],
    terminal: {
      background: "#303446",
      foreground: "#c6d0f5",
      cursor: "#f2d5cf",
      selectionBackground: "#51576d",
      ...ansi([
        "#51576d",
        "#e78284",
        "#a6d189",
        "#e5c890",
        "#8caaee",
        "#f4b8e4",
        "#81c8be",
        "#b5bfe2",
        "#626880",
        "#e78284",
        "#a6d189",
        "#e5c890",
        "#8caaee",
        "#f4b8e4",
        "#81c8be",
        "#a5adce",
      ]),
    },
  },
  {
    id: "dracula",
    label: "Dracula",
    ui: palettes["dracula"],
    terminal: {
      background: "#282a36",
      foreground: "#f8f8f2",
      cursor: "#f8f8f2",
      selectionBackground: "#44475a",
      ...ansi([
        "#21222c",
        "#ff5555",
        "#50fa7b",
        "#f1fa8c",
        "#bd93f9",
        "#ff79c6",
        "#8be9fd",
        "#f8f8f2",
        "#6272a4",
        "#ff6e6e",
        "#69ff94",
        "#ffffa5",
        "#d6acff",
        "#ff92df",
        "#a4ffff",
        "#ffffff",
      ]),
    },
  },
  {
    id: "nord",
    label: "Nord",
    ui: palettes["nord"],
    terminal: {
      background: "#2e3440",
      foreground: "#d8dee9",
      cursor: "#d8dee9",
      selectionBackground: "#434c5e",
      ...ansi([
        "#3b4252",
        "#bf616a",
        "#a3be8c",
        "#ebcb8b",
        "#81a1c1",
        "#b48ead",
        "#88c0d0",
        "#e5e9f0",
        "#4c566a",
        "#bf616a",
        "#a3be8c",
        "#ebcb8b",
        "#81a1c1",
        "#b48ead",
        "#8fbcbb",
        "#eceff4",
      ]),
    },
  },
  {
    id: "gruvbox-dark",
    label: "Gruvbox Dark",
    ui: palettes["gruvbox-dark"],
    terminal: {
      background: "#282828",
      foreground: "#ebdbb2",
      cursor: "#ebdbb2",
      selectionBackground: "#504945",
      ...ansi([
        "#282828",
        "#cc241d",
        "#98971a",
        "#d79921",
        "#458588",
        "#b16286",
        "#689d6a",
        "#a89984",
        "#928374",
        "#fb4934",
        "#b8bb26",
        "#fabd2f",
        "#83a598",
        "#d3869b",
        "#8ec07c",
        "#ebdbb2",
      ]),
    },
  },
  {
    id: "tokyo-night",
    label: "Tokyo Night",
    ui: palettes["tokyo-night"],
    terminal: {
      background: "#1a1b26",
      foreground: "#c0caf5",
      cursor: "#c0caf5",
      selectionBackground: "#33467c",
      ...ansi([
        "#15161e",
        "#f7768e",
        "#9ece6a",
        "#e0af68",
        "#7aa2f7",
        "#bb9af7",
        "#7dcfff",
        "#a9b1d6",
        "#414868",
        "#f7768e",
        "#9ece6a",
        "#e0af68",
        "#7aa2f7",
        "#bb9af7",
        "#7dcfff",
        "#c0caf5",
      ]),
    },
  },
  {
    id: "one-dark",
    label: "One Dark",
    ui: palettes["one-dark"],
    terminal: {
      background: "#282c34",
      foreground: "#abb2bf",
      cursor: "#528bff",
      selectionBackground: "#3e4451",
      ...ansi([
        "#3f4451",
        "#e06c75",
        "#98c379",
        "#e5c07b",
        "#61afef",
        "#c678dd",
        "#56b6c2",
        "#abb2bf",
        "#5c6370",
        "#e06c75",
        "#98c379",
        "#e5c07b",
        "#61afef",
        "#c678dd",
        "#56b6c2",
        "#ffffff",
      ]),
    },
  },
  {
    id: "rose-pine",
    label: "Rosé Pine",
    ui: palettes["rose-pine"],
    terminal: {
      background: "#191724",
      foreground: "#e0def4",
      cursor: "#e0def4",
      selectionBackground: "#403d52",
      ...ansi([
        "#26233a",
        "#eb6f92",
        "#31748f",
        "#f6c177",
        "#9ccfd8",
        "#c4a7e7",
        "#ebbcba",
        "#e0def4",
        "#6e6a86",
        "#eb6f92",
        "#31748f",
        "#f6c177",
        "#9ccfd8",
        "#c4a7e7",
        "#ebbcba",
        "#e0def4",
      ]),
    },
  },
  {
    id: "kanagawa",
    label: "Kanagawa",
    ui: palettes["kanagawa"],
    terminal: {
      background: "#1f1f28",
      foreground: "#dcd7ba",
      cursor: "#c8c093",
      selectionBackground: "#2d4f67",
      ...ansi([
        "#090618",
        "#c34043",
        "#76946a",
        "#c0a36e",
        "#7e9cd8",
        "#957fb8",
        "#6a9589",
        "#c8c093",
        "#727169",
        "#e82424",
        "#98bb6c",
        "#e6c384",
        "#7fb4ca",
        "#938aa9",
        "#7aa89f",
        "#dcd7ba",
      ]),
    },
  },
  {
    id: "solarized-dark",
    label: "Solarized Dark",
    ui: palettes["solarized-dark"],
    terminal: {
      background: "#002b36",
      foreground: "#839496",
      cursor: "#93a1a1",
      selectionBackground: "#073642",
      ...ansi([
        "#073642",
        "#dc322f",
        "#859900",
        "#b58900",
        "#268bd2",
        "#d33682",
        "#2aa198",
        "#eee8d5",
        "#002b36",
        "#cb4b16",
        "#586e75",
        "#657b83",
        "#839496",
        "#6c71c4",
        "#93a1a1",
        "#fdf6e3",
      ]),
    },
  },
];

/** The saved theme id wins; older settings only carry the `mocha` flag. */
export const themeFor = (id: string, mocha: boolean): Theme =>
  themes.find((t) => t.id === id) ??
  themes.find((t) => t.id === (mocha ? "catppuccin-mocha" : "neutral"))!;

export const applyChrome = (theme: Theme) => {
  const root = document.documentElement.style;
  const vars: Record<keyof Chrome, string> = {
    text: "--text",
    chrome: "--chrome",
    side: "--side",
    surface: "--surface",
    line: "--line",
    muted: "--muted",
    accent: "--accent",
    control: "--control",
    controlLine: "--control-line",
    field: "--field",
    primary: "--primary",
    primaryLine: "--primary-line",
  };
  for (const [key, name] of Object.entries(vars))
    root.setProperty(name, theme.ui[key as keyof Chrome]);
};

const textColorThemes = new WeakMap<object, Map<string, ITheme>>();
export function withTextColor(theme: ITheme, color?: string | null): ITheme {
  if (!color) return theme;
  let byColor = textColorThemes.get(theme);
  if (!byColor) textColorThemes.set(theme, (byColor = new Map()));
  let colored = byColor.get(color);
  if (!colored) byColor.set(color, (colored = { ...theme, foreground: color }));
  return colored;
}
