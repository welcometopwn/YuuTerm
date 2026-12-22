import { useRef, useState, type KeyboardEvent } from "react";
import { MonitorUp, Pencil, Save, Trash2 } from "lucide-react";
import { Modal, dismissOnEscape } from "./Modal";
import {
  addWorkspace,
  captureWorkspace,
  planRestore,
  readWorkspaces,
  removeWorkspace,
  renameWorkspace,
  replaceWorkspace,
  writeWorkspaces,
  WORKSPACE_LIMIT,
  WORKSPACE_NAME_LIMIT,
  type SavedWorkspace,
  type WorkspaceSnapshot,
} from "./saved-workspaces";
import type { Profile } from "./types";

const paneLabel = (n: number) =>
  n === 1 ? "single pane" : n === 2 ? "two panes" : "four panes";

export function Workspaces({
  profiles,
  capture,
  onRestore,
  onShortcut,
  onClose,
}: {
  profiles: Profile[];
  capture: () => WorkspaceSnapshot;
  onRestore: (workspace: SavedWorkspace) => void;
  onShortcut: (workspace: SavedWorkspace) => Promise<void>;
  onClose: () => void;
}) {
  const [list, setList] = useState(() => readWorkspaces(localStorage));
  const [name, setName] = useState("");
  const [renaming, setRenaming] = useState<{
    id: string;
    value: string;
  } | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const [problem, setProblem] = useState("");
  const [status, setStatus] = useState("");
  const [shortcutBusy, setShortcutBusy] = useState<string | null>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const commit = (edit: (old: SavedWorkspace[]) => SavedWorkspace[]) => {
    try {
      const next = edit(readWorkspaces(localStorage));
      writeWorkspaces(localStorage, next);
      setList(next);
      setProblem("");
      return true;
    } catch (e) {
      setProblem(e instanceof Error ? e.message : String(e));
      setStatus("");
      return false;
    }
  };
  const save = () => {
    const captured = (() => {
      try {
        return captureWorkspace(
          crypto.randomUUID(),
          name,
          capture(),
          profiles,
          Date.now(),
        );
      } catch (e) {
        setProblem(e instanceof Error ? e.message : String(e));
        setStatus("");
        return null;
      }
    })();
    if (captured && commit((old) => addWorkspace(old, captured))) {
      setName("");
      setStatus(`Saved “${captured.name}”.`);
    }
  };
  const update = (workspace: SavedWorkspace) => {
    try {
      const captured = captureWorkspace(
        workspace.id,
        workspace.name,
        capture(),
        profiles,
        Date.now(),
      );
      if (commit((old) => replaceWorkspace(old, workspace.id, captured)))
        setStatus(`Updated “${workspace.name}” from the current layout.`);
    } catch (e) {
      setProblem(e instanceof Error ? e.message : String(e));
      setStatus("");
    }
  };
  const rename = () => {
    if (!renaming) return;
    if (
      commit((old) =>
        renameWorkspace(old, renaming.id, renaming.value, Date.now()),
      )
    ) {
      setRenaming(null);
      setStatus("Workspace renamed.");
    }
  };
  const remove = (workspace: SavedWorkspace) => {
    if (commit((old) => removeWorkspace(old, workspace.id))) {
      setDeleting(null);
      setStatus(`Deleted “${workspace.name}”.`);
    }
  };
  const shortcut = async (workspace: SavedWorkspace) => {
    if (shortcutBusy) return;
    setShortcutBusy(workspace.id);
    setProblem("");
    setStatus("");
    try {
      await onShortcut(workspace);
      setStatus(`Desktop shortcut for “${workspace.name}” created.`);
    } catch (e) {
      setProblem(String(e));
    } finally {
      setShortcutBusy(null);
    }
  };
  const moveFocus = (e: KeyboardEvent<HTMLUListElement>) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    if (e.target instanceof HTMLInputElement) return;
    const rows = [
      ...(listRef.current?.querySelectorAll<HTMLButtonElement>(
        ".workspace-restore",
      ) ?? []),
    ];
    if (!rows.length) return;
    e.preventDefault();
    const current = rows.findIndex((row) =>
      row.closest("li")?.contains(document.activeElement),
    );
    const next =
      current < 0
        ? 0
        : (current + (e.key === "ArrowDown" ? 1 : -1) + rows.length) %
          rows.length;
    rows[next].focus();
  };
  const busy = shortcutBusy !== null;
  return (
    <Modal
      title="Saved workspaces"
      className="workspaces-dialog"
      onClose={busy ? undefined : onClose}
    >
      <form
        className="workspace-save"
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <label>
          Save the current tabs and layout
          <input
            autoFocus
            aria-label="Workspace name"
            placeholder="Workspace name"
            value={name}
            maxLength={WORKSPACE_NAME_LIMIT}
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        <button
          className="primary"
          type="submit"
          disabled={!name.trim() || list.length >= WORKSPACE_LIMIT}
        >
          Save
        </button>
      </form>
      {list.length === 0 ? (
        <p className="workspace-empty">
          No saved workspaces yet. Restoring one reopens its sessions and layout
          next to the tabs you already have.
        </p>
      ) : (
        <ul
          ref={listRef}
          className="workspace-list"
          aria-label="Saved workspaces"
          onKeyDown={moveFocus}
        >
          {list.map((workspace) => {
            const plan = planRestore(workspace, {
              profiles,
              open: [],
              lives: [],
            });
            const available = plan.restored.length;
            const total = workspace.tabs.length;
            return (
              <li key={workspace.id} data-workspace-id={workspace.id}>
                {renaming?.id === workspace.id ? (
                  <form
                    className="workspace-rename"
                    onSubmit={(e) => {
                      e.preventDefault();
                      rename();
                    }}
                  >
                    <input
                      autoFocus
                      aria-label="New workspace name"
                      value={renaming.value}
                      maxLength={WORKSPACE_NAME_LIMIT}
                      onChange={(e) =>
                        setRenaming({ id: workspace.id, value: e.target.value })
                      }
                      onKeyDown={(e) => {
                        if (e.key !== "Escape") return;
                        e.preventDefault();
                        e.stopPropagation();
                        setRenaming(null);
                      }}
                    />
                    <button
                      type="submit"
                      className="primary"
                      disabled={!renaming.value.trim()}
                    >
                      Rename
                    </button>
                    <button type="button" onClick={() => setRenaming(null)}>
                      Cancel
                    </button>
                  </form>
                ) : deleting === workspace.id ? (
                  <div
                    className="workspace-confirm"
                    role="group"
                    onKeyDown={(e) =>
                      dismissOnEscape(e, () => setDeleting(null))
                    }
                  >
                    <span>Delete “{workspace.name}”?</span>
                    <button
                      className="danger"
                      onClick={() => remove(workspace)}
                    >
                      Delete
                    </button>
                    <button autoFocus onClick={() => setDeleting(null)}>
                      Cancel
                    </button>
                  </div>
                ) : (
                  <>
                    <div className="workspace-summary">
                      <strong>{workspace.name}</strong>
                      <small>
                        {available === total
                          ? `${total} session${total === 1 ? "" : "s"}`
                          : `${available} of ${total} sessions available`}{" "}
                        · {paneLabel(workspace.layout)}
                      </small>
                    </div>
                    <button
                      className="workspace-restore"
                      title={`Restore ${workspace.name}`}
                      aria-label={`Restore ${workspace.name}`}
                      disabled={!available || busy}
                      onClick={() => onRestore(workspace)}
                    >
                      Restore
                    </button>
                    <button
                      className="icon"
                      title="Update from the current tabs and layout"
                      aria-label={`Update ${workspace.name}`}
                      disabled={busy}
                      onClick={() => update(workspace)}
                    >
                      <Save size={14} />
                    </button>
                    <button
                      className="icon"
                      title="Rename"
                      aria-label={`Rename ${workspace.name}`}
                      disabled={busy}
                      onClick={() => {
                        setDeleting(null);
                        setRenaming({
                          id: workspace.id,
                          value: workspace.name,
                        });
                      }}
                    >
                      <Pencil size={14} />
                    </button>
                    <button
                      className="icon"
                      title="Create desktop shortcut"
                      aria-label={`Create desktop shortcut for ${workspace.name}`}
                      disabled={busy}
                      onClick={() => void shortcut(workspace)}
                    >
                      <MonitorUp size={14} />
                    </button>
                    <button
                      className="icon"
                      title="Delete"
                      aria-label={`Delete ${workspace.name}`}
                      disabled={busy}
                      onClick={() => {
                        setRenaming(null);
                        setDeleting(workspace.id);
                      }}
                    >
                      <Trash2 size={14} />
                    </button>
                  </>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {problem && <p role="alert">{problem}</p>}
      {!problem && status && (
        <p className="workspace-status" role="status">
          {status}
        </p>
      )}
      <div className="dialog-actions">
        <button disabled={busy} onClick={onClose}>
          Close
        </button>
      </div>
    </Modal>
  );
}
