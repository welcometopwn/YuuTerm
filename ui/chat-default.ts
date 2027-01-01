export const providers = {
  claude: "Claude Code",
  codex: "Codex CLI",
  local: "Local · OpenAI compatible",
  custom: "OpenAI compatible…",
  openai: "OpenAI API",
  anthropic: "Anthropic API",
  gemini: "Gemini API",
};
// Pinned IDs from https://platform.claude.com/docs/en/about-claude/model-deprecations.
// Claude Code aliases stay separate so existing defaults keep following the CLI.
export const claudeAliases = ["opus", "sonnet", "haiku", "fable"];
export const claudeVersions = new Map([
  ["claude-opus-5-6", "Opus 5.6"],
  ["claude-opus-5-5", "Opus 5.5"],
  ["claude-opus-5", "Opus 5"],
  ["claude-sonnet-5-6", "Sonnet 5.6"],
  ["claude-sonnet-5-5", "Sonnet 5.5"],
  ["claude-sonnet-5", "Sonnet 5"],
  ["claude-haiku-5-5", "Haiku 5.5"],
  ["claude-fable-5-2", "Fable 5.2"],
  ["claude-fable-5-1", "Fable 5.1"],
  ["claude-fable-5", "Fable 5"],
]);
export type Provider = keyof typeof providers;
export type Choice = {
  provider: Provider;
  model: string;
  port: number;
  profile?: string;
};
export const initial: Choice = { provider: "claude", model: "", port: 47831 };
export const defaultKey = "yuuterm.chat.default.v1";

export function choice({
  provider,
  model,
  port,
  profile,
}: Choice): Choice | null {
  if (
    typeof provider !== "string" ||
    !Object.hasOwn(providers, provider) ||
    typeof model !== "string"
  )
    return null;
  model = model.trim();
  if (
    (!model && provider !== "claude" && provider !== "codex") ||
    model.startsWith("-") ||
    new TextEncoder().encode(model).length > 160
  )
    return null;
  if (
    provider === "local" &&
    (!Number.isInteger(port) || port < 1 || port > 65535)
  )
    return null;
  if (provider === "custom")
    return validId(profile)
      ? { provider, model, profile, port: initial.port }
      : null;
  return { provider, model, port: provider === "local" ? port : initial.port };
}
export function readDefault(): Choice {
  try {
    const raw = localStorage.getItem(defaultKey);
    if (raw) {
      const value = choice(JSON.parse(raw));
      if (value?.profile && !readProfiles().some((p) => p.id === value.profile))
        return initial;
      return value ?? initial;
    }
  } catch {
    /* Storage may be disabled or unreadable. */
  }
  return initial;
}

export type Profile = { id: string; name: string; base: string };
export const profilesKey = "yuuterm.chat.providers.v1";
export const favoritesKey = "yuuterm.chat.favorites.v1";
function validId(id: unknown): id is string {
  return typeof id === "string" && /^[a-f0-9]{32}$/.test(id);
}
export function normalizeBase(raw: string) {
  try {
    const url = new URL(raw.trim());
    const base = url.href.replace(/\/+$/, "");
    if (
      url.protocol === "https:" &&
      !url.username &&
      !url.password &&
      !/[?#]/.test(url.href) &&
      url.href.length <= 512 &&
      !/\/(models|chat\/completions)$/.test(base)
    )
      return url.pathname === "/" || base === url.origin
        ? url.origin + "/"
        : base;
  } catch {
    /* Invalid URL. */
  }
  return "";
}
export function readProfiles(): Profile[] {
  try {
    const items: Profile[] = JSON.parse(
      localStorage.getItem(profilesKey) ?? "[]",
    );
    return items
      .filter(
        (p) =>
          validId(p.id) &&
          typeof p.name === "string" &&
          p.name.trim() &&
          p.name.length <= 60 &&
          p.base &&
          normalizeBase(p.base) === p.base,
      )
      .map(({ id, name, base }) => ({ id, name, base }));
  } catch {
    return [];
  }
}
export function readFavorites(): Choice[] {
  try {
    const items: Choice[] = JSON.parse(
      localStorage.getItem(favoritesKey) ?? "[]",
    );
    return items.map(choice).filter((c): c is Choice => !!c?.model);
  } catch {
    return [];
  }
}
export function sameEndpoint(a: Choice, b: Choice) {
  return (
    a.provider === b.provider &&
    a.profile === b.profile &&
    (a.provider !== "local" || a.port === b.port)
  );
}
export function apiProvider(provider: Provider, profile?: Profile) {
  return provider === "custom" && profile
    ? { custom: { id: profile.id, base: profile.base } }
    : provider;
}
