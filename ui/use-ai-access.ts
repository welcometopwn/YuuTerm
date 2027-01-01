import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { UserAttentionType, getCurrentWindow } from "@tauri-apps/api/window";
import { noAiAccess, type AiStatus } from "./ai-access";

export function useAiAccess(sessions: string, onError: (e: unknown) => void) {
  const [status, setStatus] = useState<AiStatus>(noAiAccess);
  const fail = useRef(onError);
  fail.current = onError;
  const latest = useRef(0);
  const refresh = useCallback(() => {
    const turn = ++latest.current;
    invoke<AiStatus>("ai_status")
      .then((next) => turn === latest.current && setStatus(next))
      .catch((e) => fail.current(e));
  }, []);
  useEffect(() => {
    const pending = listen("ai-access-changed", refresh);
    void pending.then(refresh).catch((e) => fail.current(e));
    return () => {
      void pending.then((unlisten) => unlisten()).catch(() => {});
    };
  }, [refresh]);
  useEffect(refresh, [refresh, sessions]);
  const newest = status.approvals.at(-1)?.request;
  useEffect(() => {
    if (newest === undefined || document.hasFocus()) return;
    void getCurrentWindow()
      .requestUserAttention(UserAttentionType.Critical)
      .catch(() => {});
  }, [newest]);
  useEffect(() => {
    if (status.problem) fail.current(status.problem);
  }, [status.problem]);
  return status;
}
