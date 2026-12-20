import { useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { validWorkspaceId } from "./saved-workspaces";

export function useWorkspaceRequests(
  ready: boolean,
  handlers: {
    onRequest: (id: string) => void;
    isBlocked: () => boolean;
    onDeferred: (id: string) => void;
  },
) {
  const latest = useRef(handlers);
  latest.current = handlers;
  const readyRef = useRef(ready);
  readyRef.current = ready;
  const pending = useRef<string | null>(null);
  const deferred = useRef<string | null>(null);
  const observer = useRef<MutationObserver | null>(null);
  const subscribed = useRef<Promise<unknown> | null>(null);
  const taken = useRef(false);
  const stopWatching = () => {
    observer.current?.disconnect();
    observer.current = null;
  };
  const release = () => {
    const id = deferred.current;
    if (id === null || latest.current.isBlocked()) return;
    deferred.current = null;
    stopWatching();
    latest.current.onRequest(id);
  };
  const deliver = (id: string) => {
    if (!latest.current.isBlocked()) {
      deferred.current = null;
      stopWatching();
      latest.current.onRequest(id);
      return;
    }
    deferred.current = id;
    latest.current.onDeferred(id);
    if (!observer.current) {
      observer.current = new MutationObserver(release);
      observer.current.observe(document.body, {
        subtree: true,
        childList: true,
        attributes: true,
        attributeFilter: ["open"],
      });
    }
  };
  const request = (value: unknown) => {
    if (typeof value !== "string") return;
    const id = value.trim().toLowerCase();
    if (!validWorkspaceId(id)) {
      if (value) latest.current.onRequest("");
      return;
    }
    if (readyRef.current) deliver(id);
    else pending.current = id;
  };
  useEffect(() => {
    let active = true;
    const subscription = listen<unknown>("workspace-open", (event) => {
      if (active) request(event.payload);
    });
    subscribed.current = subscription.catch(() => {});
    return () => {
      active = false;
      stopWatching();
      void subscription.then((unlisten) => unlisten()).catch(() => {});
    };
  }, []);
  useEffect(() => {
    if (!ready) return;
    const queued = pending.current;
    pending.current = null;
    if (queued) deliver(queued);
    if (taken.current) return;
    taken.current = true;
    void (subscribed.current ?? Promise.resolve())
      .then(() => invoke<string | null>("take_workspace_request"))
      .then((id) => {
        if (id) request(id);
      })
      .catch(() => {});
  }, [ready]);
}
