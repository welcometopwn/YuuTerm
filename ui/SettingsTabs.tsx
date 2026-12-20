import type { LucideIcon } from "lucide-react";

export function SettingsTabs({
  prefix,
  label,
  tabs,
  labels,
  icons,
  vertical = false,
  value,
  onChange,
}: {
  prefix: string;
  label: string;
  tabs: readonly string[];
  labels?: Record<string, string>;
  icons?: Record<string, LucideIcon>;
  vertical?: boolean;
  value: string;
  onChange: (tab: string) => void;
}) {
  return (
    <div
      className="settings-tabs"
      role="tablist"
      aria-label={label}
      aria-orientation={vertical ? "vertical" : "horizontal"}
    >
      {tabs.map((name, index) => {
        const Icon = icons?.[name];
        return (
          <button
            key={name}
            role="tab"
            id={`${prefix}-tab-${name}`}
            aria-controls={`${prefix}-panel-${name}`}
            aria-selected={value === name}
            tabIndex={value === name ? 0 : -1}
            onClick={() => onChange(name)}
            onKeyDown={(e) => {
              const next =
                e.key === "ArrowRight" || (vertical && e.key === "ArrowDown")
                  ? tabs[(index + 1) % tabs.length]
                  : e.key === "ArrowLeft" || (vertical && e.key === "ArrowUp")
                    ? tabs[(index + tabs.length - 1) % tabs.length]
                    : e.key === "Home"
                      ? tabs[0]
                      : e.key === "End"
                        ? tabs[tabs.length - 1]
                        : null;
              if (next) {
                e.preventDefault();
                onChange(next);
                document.getElementById(`${prefix}-tab-${next}`)?.focus();
              }
            }}
          >
            {Icon && <Icon aria-hidden size={17} strokeWidth={1.75} />}
            {labels?.[name] ?? name[0].toUpperCase() + name.slice(1)}
          </button>
        );
      })}
    </div>
  );
}
