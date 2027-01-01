import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Bootstrap, Preferences } from "./types";
import { retryDelay, syncInterval, type SyncPreview } from "./sync-summary";

export type SyncStatus = {
  folder: string;
  webdav: boolean;
  last_sync: number | null;
  automatic: boolean;
};
export type SyncApplied = {
  prefs: Preferences;
  status: SyncStatus;
  warning: string | null;
};

const debounce = 10_000;

export function useAutomaticSync(
  ready: boolean,
  prefs: Preferences,
  setPrefs: (prefs: Preferences) => void,
  notify: (message: string) => void,
) {
  const [enabled, setEnabled] = useState(false);
  const [problem, setProblem] = useState("");
  const [checking, setChecking] = useState(false);
  const running = useRef(false);
  const failures = useRef(0);
  const received = useRef<Preferences | null>(null);
  const lastProblem = useRef("");
  const update = useCallback((status: SyncStatus | null) => {
    setEnabled(!!status?.automatic);
    failures.current = 0;
    lastProblem.current = "";
    setProblem("");
  }, []);

  useEffect(() => {
    if (!ready) return;
    let live = true;
    void invoke<SyncStatus | null>("sync_status")
      .then((status) => {
        if (live) update(status);
      })
      .catch(() => {
        if (live) notify("Cannot read sync settings. Open Sync for details.");
      });
    return () => {
      live = false;
    };
  }, [ready, notify, update]);

  useEffect(() => {
    if (!enabled || !ready) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    const schedule = (delay: number) => {
      clearTimeout(timer);
      if (live) timer = setTimeout(tick, delay);
    };
    const editing = () => !!document.querySelector("dialog[open]");
    const report = (message: string) => {
      if (message && message !== lastProblem.current)
        notify(
          "Automatic sync needs attention. Open Saved sessions → … → Sync.",
        );
      lastProblem.current = message;
      setProblem(message);
    };
    const tick = async () => {
      if (running.current || editing()) return schedule(debounce);
      running.current = true;
      setChecking(true);
      let next = syncInterval;
      try {
        const preview = await invoke<SyncPreview>("sync_preview", {
          automatic: true,
        });
        // A manual dialog or a new local edit takes priority over a slow read.
        if (!live || editing()) {
          next = debounce;
          return;
        }
        if (preview.review_required) {
          failures.current = 0;
          report(
            preview.missing_local
              ? "This PC’s sync file is missing. Check the location before syncing again."
              : "Review pending changes with Sync now. Nothing has been applied.",
          );
          return;
        }
        const result = await invoke<SyncApplied>("sync_apply", {
          token: preview.token,
          theirs: [],
        });
        if (preview.incoming.length) {
          // A local edit may have completed while WebDAV was publishing.
          const latest = await invoke<Bootstrap>("bootstrap");
          // Avoid downloading every encrypted file again just because this
          // sync refreshed the UI. A concurrent local save still gets a turn.
          if (JSON.stringify(latest.prefs) === JSON.stringify(result.prefs))
            received.current = latest.prefs;
          setPrefs(latest.prefs);
        }
        if (result.warning) next = retryDelay(++failures.current);
        else failures.current = 0;
        report(result.warning ?? "");
      } catch (e) {
        if (live) {
          next = retryDelay(++failures.current);
          report(String(e));
        }
      } finally {
        running.current = false;
        setChecking(false);
        schedule(next);
      }
    };
    const online = () => {
      if (failures.current && !running.current) schedule(debounce);
    };
    window.addEventListener("online", online);
    schedule(
      prefs === received.current
        ? failures.current
          ? retryDelay(failures.current)
          : syncInterval
        : debounce,
    );
    return () => {
      live = false;
      window.removeEventListener("online", online);
      clearTimeout(timer);
    };
  }, [enabled, ready, prefs, notify, setPrefs]);

  return { update, problem, checking };
}
