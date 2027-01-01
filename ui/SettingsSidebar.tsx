import { useState } from "react";
import {
  Bell,
  Bot,
  ChartNoAxesCombined,
  Folder,
  Highlighter,
  Info,
  Palette,
  Search,
  Monitor,
  PanelsTopLeft,
  Plug,
  Route,
  Settings2,
  SlidersHorizontal,
  SquareTerminal,
  Terminal,
} from "lucide-react";
import { SettingsTabs } from "./SettingsTabs";

const icons = {
  appearance: Palette,
  general: SlidersHorizontal,
  files: Folder,
  notifications: Bell,
  highlighting: Highlighter,
  statistics: ChartNoAxesCombined,
  commands: SquareTerminal,
  ai: Bot,
  about: Info,
};
const sessionIcons = {
  connection: Plug,
  gateway: Route,
  x11: Monitor,
  terminal: SquareTerminal,
  statistics: ChartNoAxesCombined,
};
const labels: Record<string, string> = {
  ai: "AI access",
  gateway: "Gateways",
  x11: "X11",
};
const sections = Object.keys(icons);
export const sectionTitle = (name: string) =>
  labels[name] ?? name[0].toUpperCase() + name.slice(1);

type Match = { section: string; title: string; target: HTMLElement };

function findSettings(query: string, prefix: string, tabs: string[]) {
  const words = query.toLowerCase().trim().split(/\s+/);
  const hits: Match[] = [];
  const matches = (s: string) =>
    words.every((word) => s.toLowerCase().includes(word));
  for (const section of tabs) {
    const panel = document.getElementById(prefix + "-panel-" + section);
    if (!panel) continue;
    const heading = sectionTitle(section);
    if (matches(heading)) {
      hits.push({ section, title: heading, target: panel });
      continue;
    }
    const session = prefix === "session";
    for (const target of panel.querySelectorAll<HTMLElement>(
      session ? "label, .icon-picker" : "[data-setting]",
    )) {
      const field = target.querySelector("input, select, button");
      const title =
        target.dataset.setting ??
        Array.from(target.childNodes)
          .filter((node) => node.nodeType === Node.TEXT_NODE)
          .map((node) => node.textContent)
          .join("")
          .trim();
      const keywords = session
        ? [
            field?.getAttribute("aria-label"),
            target.closest("fieldset")?.querySelector("legend")?.textContent,
          ]
        : [target.dataset.keywords, target.textContent];
      if (title && matches([heading, title, ...keywords].join(" ")))
        hits.push({ section, title, target });
    }
  }
  return hits;
}

export function SettingsSidebar({
  tab,
  onSelect,
  session,
}: {
  tab: string;
  onSelect: (name: string) => void;
  session?: { title: string; tabs: string[] };
}) {
  const prefix = session ? "session" : "settings";
  const tabs = session?.tabs ?? sections;
  const searchLabel = session ? "Find a field" : "Find a setting";
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<Match[]>([]);
  const searching = !!query.trim();
  const open = (match: Match) => {
    setQuery("");
    setResults([]);
    onSelect(match.section);
    requestAnimationFrame(() => {
      const details = match.target.closest("details");
      if (details) details.open = true;
      const control =
        match.target.querySelector<HTMLElement>(
          "input:not(:disabled, [hidden]), select:not(:disabled), button[aria-pressed=true]",
        ) ??
        match.target.querySelector<HTMLElement>(
          "input:not(:disabled, [hidden]), select:not(:disabled), button:not(:disabled)",
        );
      (
        control ?? document.getElementById(prefix + "-tab-" + match.section)
      )?.focus();
      match.target.scrollIntoView({ block: "nearest" });
    });
  };
  return (
    <aside className="settings-sidebar">
      <h2>
        {session ? <PanelsTopLeft size={22} /> : <Settings2 size={22} />}
        {session?.title ?? "Settings"}
      </h2>
      <label className="settings-search">
        <Search size={16} aria-hidden />
        <input
          type="search"
          aria-label={searchLabel}
          placeholder={searchLabel}
          value={query}
          onChange={(e) => {
            const value = e.target.value;
            setQuery(value);
            setResults(value.trim() ? findSettings(value, prefix, tabs) : []);
          }}
          onKeyDown={(e) => {
            if (e.key === "Escape" && query) {
              e.preventDefault();
              e.stopPropagation();
              setQuery("");
              setResults([]);
            }
            if (e.key === "Enter" && searching && results.length) {
              e.preventDefault();
              open(results[0]);
            }
          }}
        />
      </label>
      {searching && (
        <div className="settings-results">
          {!results.length && <p role="status">No matching settings</p>}
          {results.map((match, index) => (
            <button
              key={match.section + match.title + index}
              onClick={() => open(match)}
            >
              <small>{sectionTitle(match.section)}</small>
              {match.title}
            </button>
          ))}
        </div>
      )}
      <div className="settings-navigation" hidden={searching}>
        <SettingsTabs
          prefix={prefix}
          label={session ? "Session settings sections" : "Settings sections"}
          tabs={tabs}
          labels={labels}
          icons={session ? sessionIcons : icons}
          vertical
          value={tab}
          onChange={onSelect}
        />
      </div>
      <small>
        <Terminal size={17} /> YuuTerm {__YUUTERM_VERSION__}
      </small>
    </aside>
  );
}
