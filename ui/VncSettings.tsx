import type { Profile } from "./types";
export function VncSettings({
  profile,
  onChange,
}: {
  profile: Profile;
  onChange: (value: Partial<Profile>) => void;
}) {
  const settings = profile.vnc ?? { auth: "Plain" };
  const update = (patch: Partial<typeof settings>) =>
    onChange({ vnc: { ...settings, ...patch } });
  const readOnly = !!settings.view_only;
  return (
    <fieldset className="settings-card wide remote-desktop vnc-settings">
      <legend>Remote desktop</legend>
      <label className="check-label">
        <input
          type="checkbox"
          checked={readOnly}
          onChange={(e) => update({ view_only: e.target.checked })}
        />
        View only
      </label>
      <label className="check-label">
        <input
          type="checkbox"
          disabled={readOnly}
          checked={!readOnly && !!settings.resize_server}
          onChange={(e) => update({ resize_server: e.target.checked })}
        />
        Resize the remote desktop to fit the pane
      </label>
      <label className="check-label">
        <input
          type="checkbox"
          disabled={readOnly}
          checked={!readOnly && !!settings.clipboard}
          onChange={(e) => update({ clipboard: e.target.checked })}
        />
        Allow sending clipboard text
      </label>
      <small className="hint">
        {readOnly
          ? "View only blocks keyboard, mouse, clipboard and resize requests."
          : "Resizing affects other viewers. Ctrl+V sends Latin-1 text up to 16 KiB when enabled."}{" "}
        Reconnect to apply changes.
      </small>
    </fieldset>
  );
}
