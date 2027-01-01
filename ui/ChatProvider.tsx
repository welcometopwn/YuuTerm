import { useState } from "react";
import { normalizeBase, type Profile } from "./chat-default";

export function AddProvider({
  profiles,
  save,
}: {
  profiles: Profile[];
  save: (p: Profile) => void;
}) {
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const base = normalizeBase(url);
  const duplicate = profiles.some(
    (p) => p.name.toLowerCase() === name.trim().toLowerCase(),
  );
  return (
    <form
      className="chat-provider"
      onSubmit={(e) => {
        e.preventDefault();
        if (base && name.trim() && !duplicate)
          save({
            name: name.trim(),
            base,
            id: crypto.randomUUID().replaceAll("-", ""),
          });
      }}
    >
      <label>
        Provider name
        <input
          autoFocus
          placeholder="My provider"
          value={name}
          maxLength={60}
          onChange={(e) => setName(e.target.value)}
        />
      </label>
      {duplicate && <small role="alert">Choose a unique name.</small>}
      <label>
        Base URL
        <input
          type="url"
          placeholder="https://api.example.com/v1"
          value={url}
          maxLength={512}
          onChange={(e) => setUrl(e.target.value)}
        />
      </label>
      <small>
        {url && !base
          ? "Use HTTPS without credentials, query, fragment or operation path."
          : "Include the API version. Enter your key separately after saving."}
      </small>
      <button disabled={!base || !name.trim() || duplicate}>
        Save provider
      </button>
    </form>
  );
}
