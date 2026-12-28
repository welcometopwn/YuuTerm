import { useRef, useState } from "react";
import { Check, ChevronDown, Minus, Plus } from "lucide-react";
import { themes, type Theme } from "./themes";
import { xtermDefaults } from "./TerminalPreview";

export function Toggle({
  label,
  name = label,
  hint,
  value,
  onChange,
}: {
  label: string;
  name?: string;
  hint?: string;
  value: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="preference-row" data-setting={label} data-keywords={name}>
      <span>
        {label}
        {hint && <small>{hint}</small>}
      </span>
      <input
        type="checkbox"
        role="switch"
        aria-label={name}
        checked={value}
        onChange={(e) => onChange(e.target.checked)}
      />
    </label>
  );
}

export function NoticeDuration({
  label,
  hint,
  value,
  onChange,
}: {
  label: string;
  hint: string;
  value: number | null;
  onChange: (secs: number | null) => void;
}) {
  const choices = [3, 5, 10, 30, 60];
  if (value && !choices.includes(value)) choices.push(value);
  return (
    <label
      className="preference-row"
      data-setting={label}
      data-keywords="message notification toast duration seconds hide"
    >
      <span>
        {label}
        <small>{hint}</small>
      </span>
      <select
        aria-label={`${label} duration`}
        value={value ?? "keep"}
        onChange={(e) =>
          onChange(e.target.value === "keep" ? null : Number(e.target.value))
        }
      >
        <option value={0}>Hide</option>
        {choices.map((secs) => (
          <option key={secs} value={secs}>
            {secs} seconds
          </option>
        ))}
        <option value="keep">Until closed</option>
      </select>
    </label>
  );
}

export function ThemePicker({
  theme,
  onChange,
}: {
  theme: Theme;
  onChange: (id: string) => void;
}) {
  const toggle = useRef<HTMLButtonElement>(null);
  const [expanded, setExpanded] = useState(false);
  const featured = ["neutral", "catppuccin-mocha", "tokyo-night", "nord"];
  if (!expanded && !featured.includes(theme.id)) featured[3] = theme.id;
  const visible = featured.map((id) => themes.find((item) => item.id === id)!);
  if (expanded) visible.push(...themes.filter((t) => !featured.includes(t.id)));
  return (
    <div
      data-setting="Color theme"
      data-keywords={themes.map((t) => t.label).join(" ")}
      onKeyDown={(e) => {
        if (expanded && e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          setExpanded(false);
          toggle.current?.focus();
        }
      }}
    >
      <div className="palette-heading">
        <h3 id="theme-heading">Color theme</h3>
        <button
          ref={toggle}
          type="button"
          aria-expanded={expanded}
          aria-controls="theme-choices"
          onClick={() => setExpanded(!expanded)}
        >
          {expanded ? "Show fewer" : `All ${themes.length} themes`}{" "}
          <ChevronDown size={15} aria-hidden />
        </button>
      </div>
      <div
        id="theme-choices"
        className="theme-choices"
        role="group"
        aria-labelledby="theme-heading"
        onKeyDown={(e) => {
          const cards = Array.from(e.currentTarget.querySelectorAll("button"));
          const index = cards.indexOf(e.target as HTMLButtonElement);
          if (index < 0) return;
          const columns = getComputedStyle(
            e.currentTarget,
          ).gridTemplateColumns.split(" ").length;
          const next = new Map([
            ["ArrowLeft", index - 1],
            ["ArrowRight", index + 1],
            ["ArrowUp", index - columns],
            ["ArrowDown", index + columns],
            ["Home", 0],
            ["End", cards.length - 1],
          ]).get(e.key);
          if (next !== undefined) {
            e.preventDefault();
            cards[next]?.focus();
          }
        }}
      >
        {visible.map((t) => {
          const id = t.id;
          const active = id === theme.id;
          const color = (key: keyof typeof xtermDefaults) =>
            t.terminal[key] ?? xtermDefaults[key];
          return (
            <button
              key={id}
              type="button"
              data-theme={id}
              aria-pressed={active}
              onClick={() => onChange(id)}
            >
              <span
                className="theme-colors"
                aria-hidden
                style={{ background: t.terminal.background }}
              >
                <code style={{ color: color("green") }}>
                  ❯ <span style={{ color: color("blue") }}>~/app</span>{" "}
                  <span style={{ color: color("magenta") }}>git</span>{" "}
                  <span style={{ color: color("yellow") }}>main</span>
                </code>
                {(["blue", "cyan", "red"] as const).map((key) => (
                  <i key={key} style={{ background: color(key) }} />
                ))}
              </span>
              <span>
                {t.label}
                {active && <Check size={15} aria-hidden />}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}

export function FontSize({
  size,
  onChange,
}: {
  size: number;
  onChange: (n: number) => void;
}) {
  return (
    <div className="preference-row" data-setting="Font size">
      <label htmlFor="settings-font-size">Font size</label>
      <div className="font-stepper">
        <button
          aria-label="Decrease font size"
          disabled={size <= 8}
          onClick={() => onChange(Math.min(size - 1, 32))}
        >
          <Minus size={16} />
        </button>
        <input
          id="settings-font-size"
          aria-label="Default terminal font size"
          type="number"
          min={8}
          max={32}
          value={size}
          onChange={(e) => onChange(Number(e.target.value))}
        />
        <button
          aria-label="Increase font size"
          disabled={size >= 32}
          onClick={() => onChange(Math.max(size + 1, 8))}
        >
          <Plus size={16} />
        </button>
      </div>
    </div>
  );
}
