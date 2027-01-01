// Explorer-style selection for the file list: click, Ctrl+click, Shift+click.
export const MAX_SELECTION = 100;
export interface Selection {
  selected: string[];
  anchor: string | null;
}
export function selectEntry(
  names: string[],
  current: Selection,
  name: string,
  keys: { ctrl?: boolean; shift?: boolean },
): Selection {
  const from = current.anchor === null ? -1 : names.indexOf(current.anchor);
  if (keys.shift && from >= 0) {
    const to = names.indexOf(name);
    const range = names.slice(Math.min(from, to), Math.max(from, to) + 1);
    const base = keys.ctrl ? current.selected : [];
    const merged = names.filter((n) => base.includes(n) || range.includes(n));
    return { selected: merged.slice(0, MAX_SELECTION), anchor: current.anchor };
  }
  if (keys.ctrl) {
    const selected = current.selected.includes(name)
      ? current.selected.filter((n) => n !== name)
      : [...current.selected, name].slice(0, MAX_SELECTION);
    return {
      selected: names.filter((n) => selected.includes(n)),
      anchor: name,
    };
  }
  return { selected: [name], anchor: name };
}
export const TYPE_AHEAD_MS = 1000;
export class TypeAhead {
  private text = "";
  private at = -Infinity;
  reset() {
    this.text = "";
  }
  find(
    names: string[],
    current: string | null,
    key: string,
    now: number,
  ): string | null | undefined {
    if (now - this.at > TYPE_AHEAD_MS) this.text = "";
    if (key === " " && !this.text) return undefined;
    this.at = now;
    this.text += key.toLowerCase();
    const matching = (prefix: string) =>
      names.filter((n) => n.toLowerCase().startsWith(prefix));
    const first = [...this.text][0];
    if ([...this.text].every((c) => c === first)) {
      const matches = matching(first);
      const index = current === null ? -1 : matches.indexOf(current);
      return matches[(index + 1) % matches.length] ?? null;
    }
    const matches = matching(this.text);
    return current !== null && matches.includes(current)
      ? current
      : (matches[0] ?? null);
  }
}
