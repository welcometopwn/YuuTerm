export function releaseNotes(markdown: string) {
  const groups: { title: string; items: string[] }[] = [];
  let group: (typeof groups)[number] | undefined;
  for (const raw of markdown.split("\n")) {
    const line = raw.trim();
    if (/^(?:\*\*)?Full Changelog|^> \[!NOTE\]|^Built by /i.test(line)) break;
    if (line.startsWith("#")) {
      const match =
        /^#{2,4}\s+(Security|Added|Changed|Fixed|Removed|Improved|What's Changed)\s*$/i.exec(
          line,
        );
      group = match ? { title: match[1], items: [] } : undefined;
      if (group) groups.push(group);
      continue;
    }
    if (!group || !/^[-*+]\s/.test(line)) continue;
    const item = line
      .slice(2)
      .trim()
      .replace(/\s+by @\S+ in https?:\/\/.*$/i, "")
      .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
      .replace(/https?:\/\/\S+|\*\*|`/g, "")
      .trim();
    if (item && !/^Updated dependencies:/i.test(item)) group.items.push(item);
  }
  return groups.filter((g) => g.items.length);
}
