import { releaseNotes } from "./release-notes.ts";

export interface UpdateStatus {
  current: string;
  latest: string;
  available: boolean;
  installable: boolean;
  notes: string;
  current_notes: string;
}

export const skippedKey = "yuuterm.update.skipped";
export const seenKey = "yuuterm.changelog.seen";
export function markFirstRun(version: string | null) {
  try {
    if (version && localStorage.getItem(seenKey) === null)
      localStorage.setItem(seenKey, version);
  } catch {}
}
export function startupNotice(s: UpdateStatus) {
  try {
    if (s.available && localStorage.getItem(skippedKey) === s.latest)
      s = { ...s, available: false };
    if (
      localStorage.getItem(seenKey) !== s.current &&
      releaseNotes(s.current_notes).length
    )
      return { ...s, showCurrent: true };
  } catch {}
  return s.available ? s : null;
}
