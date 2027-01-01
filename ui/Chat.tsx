import { useEffect, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import {
  Plus,
  Send,
  Square,
  Star,
  X,
  RefreshCw,
  Heart,
  Pencil,
  PanelRightClose,
} from "lucide-react";
import type { AiStatus } from "./ai-access";
import "./chat.css";
import { AddProvider } from "./ChatProvider";
import {
  apiProvider,
  initial,
  readProfiles,
  profilesKey,
  readFavorites,
  favoritesKey,
  sameEndpoint,
  type Profile,
} from "./chat-default";

import {
  choice,
  claudeAliases,
  claudeVersions,
  defaultKey,
  providers,
  readDefault,
  type Provider,
  type Choice,
} from "./chat-default";

function ModelPicker({
  profile,
  favorites,
  favorite,
  toggleFavorite,
  refresh,
  lists,
  onLoaded,
  provider,
  port,
  model,
  disabled,
  change,
}: {
  profile?: Profile;
  favorites: string[];
  favorite: boolean;
  toggleFavorite: () => void;
  refresh: number;
  lists: ReadonlyMap<string, string[]>;
  onLoaded: (endpoint: string, models: string[]) => void;
  provider: Provider;
  port: number;
  model: string;
  disabled: boolean;
  change: (model: string) => void;
}) {
  const cli = provider === "claude" || provider === "codex";
  const endpoint =
    profile?.id ?? (provider === "local" ? "local:" + port : provider);
  const ids = lists.get(endpoint) ?? [];
  const claude = provider === "claude";
  const known = claude
    ? claudeVersions.has(model) || claudeAliases.includes(model)
    : ids.includes(model);
  const label = (id: string) =>
    provider === "anthropic" ? (claudeVersions.get(id) ?? id) : id;
  const [loading, setLoading] = useState(false);
  const [result, setResult] = useState("");
  const [error, setError] = useState("");
  const [custom, setCustom] = useState(false);
  const cannotLoad =
    disabled ||
    loading ||
    (provider === "local" &&
      (!Number.isInteger(port) || port < 1 || port > 65535));
  const attempt = useRef(0);
  async function load() {
    const current = ++attempt.current;
    setResult("");
    setLoading(true);
    setError("");
    try {
      const models = await invoke<string[]>("chat_models", {
        provider: apiProvider(provider, profile),
        port: provider === "local" ? port : 0,
      });
      if (current !== attempt.current) return;
      onLoaded(endpoint, [...new Set(models)]);
      setResult("Connected · " + models.length + " models");
    } catch (e) {
      if (current === attempt.current) setError(String(e));
    } finally {
      if (current === attempt.current) setLoading(false);
    }
  }
  useEffect(() => {
    if (profile && !disabled && (!lists.has(endpoint) || refresh)) void load();
  }, [profile?.id, refresh]);
  return (
    <>
      <div className="chat-model-picker">
        <select
          aria-label="Chat model"
          title={model || "Choose a model"}
          value={model}
          disabled={disabled}
          onChange={(e) => {
            const action = e.target.selectedOptions[0]?.dataset.action;
            if (action === "load") void load();
            else if (action === "custom") setCustom(true);
            else {
              setCustom(false);
              change(e.target.value);
            }
          }}
        >
          <option value="" disabled={!cli}>
            {cli ? "CLI default" : "Choose model"}
          </option>
          {!!favorites.length && (
            <optgroup label="Favorites">
              {favorites.map((id) => (
                <option key={id} value={id}>
                  ♥ {label(id)}
                </option>
              ))}
            </optgroup>
          )}
          {model && !known && !favorites.includes(model) && (
            <option value={model}>{label(model)}</option>
          )}
          {claude ? (
            <>
              <optgroup label="Pinned versions">
                {Array.from(claudeVersions)
                  .filter(([id]) => !favorites.includes(id))
                  .map(([id, name]) => (
                    <option key={id} value={id}>
                      {name}
                    </option>
                  ))}
              </optgroup>
              <optgroup label="Claude Code aliases">
                {claudeAliases
                  .filter((id) => !favorites.includes(id))
                  .map((id) => (
                    <option key={id} value={id}>
                      {id[0].toUpperCase() + id.slice(1)} · Auto
                    </option>
                  ))}
              </optgroup>
            </>
          ) : (
            ids
              .filter((id) => !favorites.includes(id))
              .map((id) => (
                <option key={id} value={id}>
                  {label(id)}
                </option>
              ))
          )}
          {provider !== "claude" && !ids.length && (
            <option data-action="load" disabled={cannotLoad}>
              {provider === "codex"
                ? "Load cached Codex models…"
                : "Load models from provider…"}
            </option>
          )}
          <option data-action="custom">Enter model ID…</option>
        </select>
        {provider !== "claude" && (
          <button
            className="icon"
            title={
              provider === "codex"
                ? "Load cached Codex models"
                : "Load models from provider"
            }
            aria-label="Load models"
            disabled={cannotLoad}
            onClick={() => void load()}
          >
            <RefreshCw size={14} />
          </button>
        )}
        <button
          className="icon"
          title={custom ? "Close model editor" : "Enter model ID"}
          aria-pressed={custom}
          disabled={disabled}
          onClick={() => setCustom(!custom)}
        >
          <Pencil />
        </button>
        <button
          className="icon"
          aria-label="Favorite model"
          title={favorite ? "Remove from favorites" : "Add to favorites"}
          aria-pressed={favorite}
          disabled={!model.trim() || disabled}
          onClick={toggleFavorite}
        >
          <Heart fill={favorite ? "currentColor" : "none"} />
        </button>
      </div>
      {custom && (
        <input
          autoFocus
          aria-label="Model ID"
          value={model}
          placeholder={cli ? "CLI default" : "Model ID"}
          maxLength={160}
          disabled={disabled}
          onChange={(e) => change(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === "Escape") setCustom(false);
          }}
        />
      )}
      {profile && (
        <div className="chat-model">
          <button disabled={cannotLoad} onClick={() => void load()}>
            Test connection
          </button>
          <small role="status">{result}</small>
        </div>
      )}
      {loading && <small role="status">Loading models…</small>}
      {error && <small role="alert">{error}</small>}
    </>
  );
}

type Line = [role: "user" | "assistant" | "tool" | "error", text: string];
const fresh = (defaults: Choice) => ({
  ...defaults,
  id: crypto.randomUUID(),
  title: "",
  lines: [] as Line[],
  draft: "",
  ids: [] as number[],
});
export function Chat({
  ai,
  name,
  open,
  setOpen,
}: {
  open: boolean;
  setOpen: (open: boolean) => void;
  ai: AiStatus;
  name: (id: number) => string;
}) {
  const [lists, setLists] = useState(() => new Map<string, string[]>());
  const [profiles, setProfiles] = useState(readProfiles);
  const [favorites, setFavorites] = useState(readFavorites);
  const [refresh, setRefresh] = useState(0);
  const [deleting, setDeleting] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [defaults, setDefaults] = useState(readDefault);
  const [threads, setThreads] = useState(() => [fresh(defaults)]);
  const [saveError, setSaveError] = useState("");
  const tabs = useRef<HTMLDivElement>(null);
  const [index, setIndex] = useState(0);
  const thread = threads[index];
  const { provider, model, port, lines, draft, ids } = thread;
  const [running, setRunning] = useState<string | null>(null);
  const busy = running === thread.id;
  const profile = profiles.find((p) => p.id === thread.profile);
  const adding = provider === "custom" && !profile;
  const config = adding ? null : choice(thread);
  const favoriteModels = favorites
    .filter((f) => sameEndpoint(f, thread))
    .map((f) => f.model);
  const favorite = favoriteModels.includes(model.trim());
  function saveFavorites(next: Choice[]) {
    localStorage.setItem(favoritesKey, JSON.stringify(next));
    setFavorites(next);
  }
  function toggleFavorite() {
    if (!config?.model) return;
    try {
      saveFavorites(
        favorite
          ? favorites.filter(
              (f) => !sameEndpoint(f, config) || f.model !== config.model,
            )
          : [...favorites, config],
      );
      setSaveError("");
    } catch {
      setSaveError("Cannot save favorites on this PC.");
    }
  }
  function addProfile(p: Profile) {
    try {
      const next = [...profiles, p];
      localStorage.setItem(profilesKey, JSON.stringify(next));
      setProfiles(next);
      patch({ profile: p.id, model: "", ids: [] });
    } catch {
      setSaveError("Cannot save provider on this PC.");
    }
  }
  const inUse = threads.some(
    (t) => t.profile === profile?.id && (t.lines.length || t.id === running),
  );
  async function removeProfile() {
    if (!profile || inUse || deleting) return;
    if (!removing) {
      setRemoving(true);
      return;
    }
    try {
      setDeleting(true);
      await invoke("chat_key", {
        provider: apiProvider(provider, profile),
        port: 0,
        remove: true,
      });
      const next = profiles.filter((p) => p.id !== profile.id);
      if (defaults.profile === profile.id) {
        localStorage.removeItem(defaultKey);
        setDefaults(initial);
      }
      saveFavorites(favorites.filter((f) => f.profile !== profile.id));
      localStorage.setItem(profilesKey, JSON.stringify(next));
      setProfiles(next);
      setThreads((old) =>
        old.map((t) =>
          t.profile === profile.id
            ? { ...t, ...initial, profile: undefined, ids: [] }
            : t,
        ),
      );
    } catch (e) {
      setSaveError(String(e));
    } finally {
      setDeleting(false);
    }
  }
  const isDefault =
    config?.provider === defaults.provider &&
    config.profile === defaults.profile &&
    config.model === defaults.model &&
    config.port === defaults.port;
  function saveDefault() {
    if (!config) return;
    try {
      localStorage.setItem(defaultKey, JSON.stringify(config));
      setDefaults(config);
      setSaveError("");
    } catch {
      setSaveError("Cannot save the default on this PC.");
    }
  }
  function closeTab(i: number) {
    if (threads[i].id === running) return;
    const rest = threads.filter((_, n) => n !== i);
    setThreads(rest.length ? rest : [fresh(defaults)]);
    setIndex(
      i < index ? index - 1 : Math.min(index, Math.max(0, rest.length - 1)),
    );
  }
  useEffect(() => {
    if (open)
      tabs.current
        ?.querySelector('[aria-selected="true"]')
        ?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [thread.id, open, index]);
  const [keyNotice, setKeyNotice] = useState("");
  const [forget, setForget] = useState(false);
  useEffect(() => {
    setKeyNotice("");
    setForget(false);
    setRemoving(false);
    setSaveError("");
    setRefresh(0);
  }, [provider, port, thread.id, profile?.id]);
  async function manageKey(remove: boolean) {
    if (remove && !forget) {
      setForget(true);
      return;
    }
    setForget(false);
    try {
      const saved = await invoke<boolean>("chat_key", {
        provider: apiProvider(provider, profile),
        port: provider === "local" ? port : 0,
        remove,
      });
      if (saved && profile && !remove) setRefresh((n) => n + 1);
      setKeyNotice(
        saved ? (remove ? "Saved key removed." : "Key saved on this PC.") : "",
      );
    } catch (e) {
      setKeyNotice(String(e));
    }
  }
  const box = useRef<HTMLTextAreaElement>(null);
  const log = useRef<HTMLDivElement>(null);
  const selected = ai.shares.filter((s) => ids.includes(s.id));
  useEffect(() => {
    const active = new Set(ai.shares.map((s) => s.id));
    setThreads((old) =>
      old.map((t) =>
        t.ids.some((id) => !active.has(id))
          ? { ...t, ids: t.ids.filter((id) => active.has(id)) }
          : t,
      ),
    );
  }, [ai.shares]);
  const patch = (changes: Partial<typeof thread>) =>
    setThreads((old) =>
      old.map((t) => (t.id === thread.id ? { ...t, ...changes } : t)),
    );
  const append = (line: Line) =>
    setThreads((old) =>
      old.map((t) =>
        t.id === thread.id ? { ...t, lines: [...t.lines, line].slice(-64) } : t,
      ),
    );
  useEffect(() => {
    const show = (event: Event) => {
      setOpen(true);
      const text = (event as CustomEvent<string>).detail;
      if (text)
        setThreads((old) =>
          old.map((t, i) =>
            i === index
              ? { ...t, draft: (t.draft + "\n" + text).trim().slice(0, 16000) }
              : t,
          ),
        );
      if (open) box.current?.focus();
    };
    window.addEventListener("open-chat", show);
    return () => window.removeEventListener("open-chat", show);
  }, [index, open, setOpen]);
  useEffect(() => {
    if (open) box.current?.focus();
  }, [open]);
  useEffect(() => {
    if (log.current) log.current.scrollTop = log.current.scrollHeight;
  }, [lines, open, busy]);
  const cli = provider === "claude" || provider === "codex";
  const ready = !deleting && !running && draft.trim() && config;
  async function send() {
    if (!ready) return;
    const message: Line = ["user", draft.trim()];
    const history = [
      ...lines.filter(([role]) => role === "assistant" || role === "user"),
      message,
    ].slice(-24);
    while (history.length > 1 && JSON.stringify(history).length > 45000)
      history.shift();
    const progress = new Channel<string>();
    progress.onmessage = (text) => append(["tool", text]);
    setRunning(thread.id);
    patch({
      draft: "",
      title: thread.title || draft.trim().split("\n")[0].slice(0, 64),
    });
    append(message);
    try {
      const answer = await invoke<string>("chat_send", {
        turn: {
          provider: apiProvider(provider, profile),
          model,
          port: provider === "local" ? port : 0,
          sessions: selected.map((s) => s.id),
          history,
        },
        progress,
      });
      append(["assistant", answer]);
    } catch (e) {
      append(["error", String(e)]);
    } finally {
      setRunning(null);
    }
  }
  if (!open) return null;
  return (
    <aside className="chat-pane" aria-label="AI chat">
      <div className="chat-heading">
        <div
          className="chat-tabs"
          ref={tabs}
          role="tablist"
          aria-label="Chats"
          onWheel={(e) => {
            if (!e.deltaX && tabs.current) tabs.current.scrollLeft += e.deltaY;
          }}
        >
          {threads.map((t, i) => {
            const title = t.title || "Chat " + (i + 1);
            return (
              <div
                key={t.id}
                className={"chat-tab" + (i === index ? " active" : "")}
              >
                <button
                  role="tab"
                  id={"chat-" + t.id}
                  aria-selected={i === index}
                  tabIndex={i === index ? 0 : -1}
                  title={title}
                  onClick={() => setIndex(i)}
                  onKeyDown={(e) => {
                    const next =
                      e.key === "ArrowRight"
                        ? (i + 1) % threads.length
                        : e.key === "ArrowLeft"
                          ? (i + threads.length - 1) % threads.length
                          : e.key === "Home"
                            ? 0
                            : e.key === "End"
                              ? threads.length - 1
                              : null;
                    if (next === null) return;
                    e.preventDefault();
                    setIndex(next);
                    document
                      .getElementById("chat-" + threads[next].id)
                      ?.focus();
                  }}
                >
                  {running === t.id ? "● " : ""}
                  {title}
                </button>
                <button
                  title="Close chat"
                  aria-label={"Close " + title}
                  disabled={running === t.id}
                  onClick={() => closeTab(i)}
                >
                  <X size={12} />
                </button>
              </div>
            );
          })}
        </div>
        <button
          className="icon"
          title="New chat"
          disabled={threads.length >= 12}
          onClick={() => {
            setThreads([...threads, fresh(defaults)]);
            setIndex(threads.length);
            requestAnimationFrame(() => box.current?.focus());
          }}
        >
          <Plus />
        </button>
        <button
          className="icon"
          title="Hide chat"
          onClick={() => setOpen(false)}
        >
          <PanelRightClose />
        </button>
      </div>
      <div className="chat-model">
        <select
          aria-label="Chat provider"
          value={profile?.id ?? provider}
          disabled={deleting || busy || !!lines.length}
          title="Start a new chat to change provider"
          onChange={(e) => {
            const selected = profiles.find((p) => p.id === e.target.value);
            patch({
              provider: selected ? "custom" : (e.target.value as Provider),
              profile: selected?.id,
              model: "",
              ids: [],
            });
          }}
        >
          {!!profiles.length && (
            <optgroup label="My providers">
              {profiles.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </optgroup>
          )}
          {Object.entries(providers).map(([v, n]) => (
            <option key={v} value={v}>
              {v === "custom" ? "+ Add OpenAI compatible provider…" : n}
            </option>
          ))}
        </select>
        <button
          className="icon chat-default"
          title={
            isDefault ? "Default for new chats" : "Set as default for new chats"
          }
          aria-label="Set as default for new chats"
          aria-pressed={isDefault}
          disabled={!config}
          onClick={saveDefault}
        >
          <Star fill={isDefault ? "currentColor" : "none"} />
        </button>
      </div>
      {saveError && <small role="alert">{saveError}</small>}
      {adding ? (
        <AddProvider key={thread.id} profiles={profiles} save={addProfile} />
      ) : (
        <>
          {profile && <small>{profile.base}</small>}
          <ModelPicker
            profile={profile}
            favorites={favoriteModels}
            favorite={favorite}
            toggleFavorite={toggleFavorite}
            refresh={refresh}
            lists={lists}
            onLoaded={(endpoint, models) =>
              setLists((previous) => {
                const next = new Map(previous);
                next.set(endpoint, models);
                if (next.size > 12) next.delete(next.keys().next().value!);
                return next;
              })
            }
            key={thread.id + (profile?.id ?? provider) + port}
            provider={provider}
            port={port}
            model={model}
            disabled={busy}
            change={(model) => patch({ model })}
          />
          {provider === "local" && (
            <label>
              127.0.0.1{" "}
              <input
                aria-label="Local port"
                type="number"
                min={1}
                max={65535}
                value={port || ""}
                disabled={deleting || busy || !!lines.length}
                onChange={(e) => patch({ port: Number(e.target.value) })}
              />
            </label>
          )}
          {!cli && (
            <details className="chat-keys">
              <summary>API key{profile ? " & provider" : ""}</summary>
              <p>Stored in Windows Credential Manager for this endpoint.</p>
              <button
                disabled={deleting || busy}
                onClick={() => void manageKey(false)}
              >
                Set key
              </button>{" "}
              <button
                disabled={deleting || busy}
                onClick={() => void manageKey(true)}
              >
                {forget ? "Confirm removal" : "Forget key"}
              </button>
              {profile && (
                <p>
                  {inUse ? (
                    "Close chats using this provider before removing it."
                  ) : (
                    <button onClick={() => void removeProfile()}>
                      {removing
                        ? "Confirm removal of provider and key"
                        : "Remove provider"}
                    </button>
                  )}
                </p>
              )}
              {keyNotice && <p role="status">{keyNotice}</p>}
            </details>
          )}
        </>
      )}
      <div className="chat-log" ref={log} role="log">
        {!lines.length && (
          <div className="chat-start">
            <strong>Ask about your terminal</strong>
            <p>
              Select text in the terminal and choose “Add to chat”, or type a
              question below.
            </p>
            <p>
              {cli
                ? "Uses your signed-in CLI."
                : provider === "local"
                  ? "Uses the local /v1/chat/completions endpoint."
                  : provider === "custom"
                    ? "Use API key & provider to set your key."
                    : "Set an API key above or use " +
                      provider.toUpperCase() +
                      "_API_KEY."}{" "}
              YuuTerm keeps chats in memory until you close the window.
            </p>
          </div>
        )}
        {lines.map(([role, text], i) =>
          role === "tool" ? (
            <details key={i}>
              <summary>
                {text.split("\n")[0].slice(0, 55) || "Tool result"}
              </summary>
              {text}
            </details>
          ) : (
            <div key={i} className={"chat-line " + role}>
              <small>
                {role === "user"
                  ? "You"
                  : role === "error"
                    ? "Request stopped"
                    : (profile?.name ?? providers[provider])}
              </small>
              {text}
            </div>
          ),
        )}
        {busy && <small>Working…</small>}
      </div>
      <div className="chat-shares">
        {ai.shares.map((s) => (
          <button
            key={s.id}
            disabled={busy}
            aria-pressed={ids.includes(s.id)}
            onClick={() =>
              patch({
                ids: ids.includes(s.id)
                  ? ids.filter((i) => i !== s.id)
                  : [...ids, s.id],
              })
            }
          >
            @{name(s.id)} · #{s.id}
            {s.permissions.commands === "bypass" ? " · Bypass" : ""}
          </button>
        ))}
      </div>
      <small>
        {selected.length
          ? "Selected sessions and tool results go to " +
            (profile?.name ?? providers[provider]) +
            "."
          : "No SSH access selected. Share a session via AI to add it here."}
      </small>
      <div className="chat-compose">
        <textarea
          ref={box}
          aria-label="Message"
          value={draft}
          maxLength={16000}
          placeholder="Ask a question…"
          onChange={(e) => patch({ draft: e.target.value })}
          onKeyDown={(e) => {
            if (
              e.key === "Enter" &&
              !e.shiftKey &&
              !e.nativeEvent.isComposing
            ) {
              e.preventDefault();
              void send();
            }
          }}
        />
        {busy ? (
          <button
            className="icon"
            title="Stop response"
            onClick={() => void invoke("chat_stop")}
          >
            <Square size={16} />
          </button>
        ) : (
          <button
            className="icon"
            title={
              running ? "Wait for the other chat to finish" : "Send message"
            }
            disabled={!ready}
            onClick={() => void send()}
          >
            <Send size={16} />
          </button>
        )}
      </div>
    </aside>
  );
}
