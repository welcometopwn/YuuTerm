import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";

export function RdpDrives({
  value,
  onChange,
}: {
  value: string[];
  onChange: (drives: string[]) => void;
}) {
  const [present, setPresent] = useState<[string, string][]>([]);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let current = true;
    void invoke<[string, string][]>("local_drives")
      .then((drives) => current && setPresent(drives))
      .catch(() => current && setFailed(true));
    return () => {
      current = false;
    };
  }, []);
  const missing = value
    .filter((letter) => !present.some(([name]) => name === letter))
    .map((letter): [string, string] => [letter, "not available now"]);
  return (
    <details className="rdp-drives">
      <summary>
        Shared drives:{" "}
        {value.length ? value.map((letter) => `${letter}:`).join(", ") : "none"}
      </summary>
      <p className={value.length ? "warning" : "hint"}>
        The remote computer can read, change and delete files on a shared drive.
        Share drives only with computers you trust.
      </p>
      {failed && <p className="hint">Could not list the local drives.</p>}
      {[...present, ...missing].map(([letter, kind]) => (
        <label className="check-label" key={letter}>
          <input
            type="checkbox"
            aria-label={`Share drive ${letter}`}
            checked={value.includes(letter)}
            onChange={(e) =>
              onChange(
                e.target.checked
                  ? [...value, letter].sort()
                  : value.filter((v) => v !== letter),
              )
            }
          />
          <span>
            {letter}: <span className="optional">{kind}</span>
          </span>
        </label>
      ))}
    </details>
  );
}
