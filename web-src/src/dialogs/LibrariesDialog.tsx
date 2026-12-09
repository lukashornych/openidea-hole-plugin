/**
 * The Libraries dialog of a sandbox: the top-level `libraries` of the global and the project settings file
 * (Add, Edit, Remove, Refresh), with the libraries of this start and of the profile read-only. Every change
 * applies on the next start.
 */
import { useEffect, useState } from "preact/hooks";
import { Icon } from "../ui/icons";
import { Overlay } from "../ui/Overlay";
import {
  type LibraryRow,
  type Snapshot,
  libraryRows,
  mountPathProblem,
  removeQuestion,
  resolveHost,
  scopeOf,
  snapshotOf,
  sourceText,
} from "../libraries/model";
import type { Library, LibraryFiles, Scope } from "../protocol";
import { type SandboxState, sandboxStateOf } from "./NetworkDialog";
import type { DialogProps } from "./page";

interface Input {
  edit: "add" | "change";
  scope: Scope;
  hostPath: string;
  mountPath: string;
  readWrite: boolean;
  error?: string;
}

type LibrariesState = SandboxState & {
  startLibraries: Library[];
  running: boolean;
};

export function librariesStateOf(state: unknown): LibrariesState | undefined {
  const sandbox = sandboxStateOf(state);
  if (!sandbox) return undefined;
  const s = state as Record<string, unknown>;
  const startLibraries = Array.isArray(s.startLibraries)
    ? s.startLibraries
        .filter(
          (l): l is Record<string, unknown> =>
            typeof l === "object" && l !== null,
        )
        .map((l) => ({
          path: typeof l.path === "string" ? l.path : "",
          readWrite: l.readWrite === true,
        }))
    : [];
  return { ...sandbox, startLibraries, running: s.running !== false };
}

export function LibrariesDialog({ client, close }: DialogProps) {
  const [sandbox, setSandbox] = useState<LibrariesState>();
  const [files, setFiles] = useState<LibraryFiles>();
  const [snapshot, setSnapshot] = useState<Snapshot>();
  const [selected, setSelected] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [input, setInput] = useState<Input>();
  const [confirm, setConfirm] = useState<LibraryRow>();
  const [changed, setChanged] = useState(false);
  const [failed, setFailed] = useState(false);

  const load = async (s: LibrariesState, known: Snapshot | undefined) => {
    const loaded = await client.libraryFiles(s.projectDirectory, s.agentSpec);
    setFailed(!loaded);
    if (!loaded) return;
    setFiles(loaded);
    if (loaded && !known) {
      // the first opening for the instance remembers the files, so later changes show as "restart to apply";
      // not while a file cannot be read, so a repaired file does not show all its libraries as changed
      const taken = snapshotOf(loaded);
      if (taken) {
        setSnapshot(taken);
        await client.savePageState(`libraries/${s.instanceId}`, taken);
      }
    }
  };
  const run = async (work: () => Promise<void>) => {
    setBusy(true);
    setMessage("");
    try {
      await work();
    } catch (e) {
      setMessage(String(e));
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    void run(async () => {
      const parsed = librariesStateOf(await client.dialogState("libraries"));
      if (!parsed) {
        close();
        return;
      }
      setSandbox(parsed);
      const memory = await client.pageState(`libraries/${parsed.instanceId}`);
      const known =
        typeof memory === "object" && memory !== null
          ? (memory as Snapshot)
          : undefined;
      setSnapshot(known);
      await load(parsed, known);
    });
  }, [client]);

  if (!sandbox || !files) {
    return (
      <div class="dialog-page">
        {(failed || message) && (
          <p class="error">
            {message || "The settings files could not be read."}
          </p>
        )}
      </div>
    );
  }
  const s = sandbox;
  const profile = s.agentSpec.includes(":")
    ? s.agentSpec.split(":")[1]
    : undefined;
  const rows = libraryRows(
    files,
    s.startLibraries,
    s.projectDirectory,
    profile,
    snapshot,
  );
  const current = rows.find((r) => `${r.source}:${r.hostPath}` === selected);

  const afterChange = async () => {
    setChanged(true);
    await load(s, snapshot ?? {});
  };
  /** Before the edit: a close meanwhile still offers the restart. */
  const offerRestart = async () => {
    if (s.running) await client.offerRestartOnClose("libraries", s.instanceId);
  };

  const save = (value: Input) =>
    run(async () => {
      const problem = mountPathProblem(value.mountPath);
      if (problem) {
        setInput({ ...value, error: problem });
        return;
      }
      const host = value.hostPath.trim();
      // `~` and relative paths as Hole resolves them; a path with `$` is expanded by Hole first, and one the
      // plugin may not read is not checked
      const resolved = resolveHost(host, files.home, s.projectDirectory);
      if (
        value.edit === "add" &&
        !host.includes("$") &&
        resolved.startsWith("/")
      ) {
        if ((await client.isDirectory(resolved)) === false) {
          setInput({
            ...value,
            error: "The host path is not an existing directory.",
          });
          return;
        }
      }
      await offerRestart();
      const failed = await client.editLibrary(
        value.scope,
        s.projectDirectory,
        value.edit,
        host,
        value.mountPath.trim(),
        value.readWrite,
      );
      if (failed) {
        setInput({ ...value, error: failed });
        return;
      }
      setInput(undefined);
      await afterChange();
    });

  const remove = (row: LibraryRow) =>
    run(async () => {
      const scope = scopeOf(row);
      if (!scope) return;
      await offerRestart();
      const failed = await client.editLibrary(
        scope,
        s.projectDirectory,
        "remove",
        row.hostPath,
      );
      if (failed) setMessage(failed);
      else await afterChange();
    });

  const edit = (row: LibraryRow) => {
    const scope = scopeOf(row);
    if (scope)
      setInput({
        edit: "change",
        scope,
        hostPath: row.hostPath,
        mountPath: row.mountPath,
        readWrite: row.readWrite,
      });
  };
  const editable = current !== undefined && scopeOf(current) !== undefined;
  const problems = (["global", "project"] as const)
    .filter((scope) => files[scope].problem)
    .map(
      (scope) =>
        `The ${scope} settings file counts as empty: ${files[scope].problem}`,
    );

  return (
    <div class="dialog-page">
      <p class="context">
        {s.folder} · {s.agentSpec} · {s.instanceId}
      </p>
      <div class="table-panel">
        <div class="toolbar" role="toolbar">
          <button
            type="button"
            class="k-ib"
            title="Add…"
            aria-label="Add…"
            disabled={busy}
            onClick={() =>
              setInput({
                edit: "add",
                scope: "global",
                hostPath: "",
                mountPath: "",
                readWrite: false,
              })
            }
          >
            <Icon name="add" />
          </button>
          <button
            type="button"
            class="k-ib"
            title="Remove"
            aria-label="Remove"
            disabled={busy || !editable}
            onClick={() => current && setConfirm(current)}
          >
            <Icon name="remove" />
          </button>
          <button
            type="button"
            class="k-ib"
            title="Edit…"
            aria-label="Edit…"
            disabled={busy || !editable}
            onClick={() => current && edit(current)}
          >
            <Icon name="edit" />
          </button>
          <span class="separator" />
          <button
            type="button"
            class="k-ib"
            title="Refresh"
            aria-label="Refresh"
            disabled={busy}
            onClick={() => void run(() => load(s, snapshot))}
          >
            <Icon name="refresh" />
          </button>
        </div>
        <div class="scroll">
          <table class="table">
            <thead>
              <tr>
                <th>Host path</th>
                <th>Mount path</th>
                <th>Access</th>
                <th>Source</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((row) => {
                const key = `${row.source}:${row.hostPath}`;
                return (
                  <tr
                    key={key}
                    class={key === selected ? "selected" : ""}
                    onClick={() => setSelected(key)}
                    onDblClick={() => edit(row)}
                  >
                    <td>
                      {row.warning ? "⚠ " : ""}
                      {row.hostPath}
                    </td>
                    <td>
                      {row.valid ? (
                        row.mountPath
                      ) : (
                        <span class="dim">(not a valid library value)</span>
                      )}
                    </td>
                    <td>{row.readWrite ? "read-write" : "read-only"}</td>
                    <td>{sourceText(row)}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          {current?.warning && <p class="hint">{current.warning}</p>}
          {current?.source === "profile" && (
            <p class="hint">
              From the profile '{profile}' (or a profile it extends) — edit the
              settings file
            </p>
          )}
          <p class="hint">
            Git worktree links are not listed
            {profile ? "" : "; neither are the libraries of a profile"}.
          </p>
          {problems.map((p) => (
            <p key={p} class="hint">
              {p}
            </p>
          ))}
          {changed && !s.running && (
            <p class="hint">
              The sandbox has exited: press Restart in the sandbox header to start
              it with the changed libraries.
            </p>
          )}
        </div>
      </div>
      {message && <p class="error">{message}</p>}
      {input && (
        <Overlay wide form onEscape={() => setInput(undefined)}>
          <p class="dialog-title">
            {input.edit === "add" ? "Add Library" : `Edit ${input.hostPath}`}
          </p>
          {input.edit === "add" && (
            <label>
              Host directory
              <span class="row">
                <input
                  autoFocus
                  value={input.hostPath}
                  onInput={(e) => {
                    const hostPath = e.currentTarget.value;
                    // prefilled with the host path, Hole's `--library` default
                    setInput({
                      ...input,
                      hostPath,
                      mountPath:
                        input.mountPath === input.hostPath
                          ? hostPath
                          : input.mountPath,
                      error: undefined,
                    });
                  }}
                />
                <button
                  type="button"
                  onClick={async () => {
                    const path = await client.pickDirectory("Library");
                    if (path)
                      setInput({
                        ...input,
                        hostPath: path,
                        mountPath: input.mountPath || path,
                      });
                  }}
                >
                  Browse…
                </button>
              </span>
            </label>
          )}
          <label>
            Mount path
            <input
              value={input.mountPath}
              onInput={(e) =>
                setInput({
                  ...input,
                  mountPath: e.currentTarget.value,
                  error: undefined,
                })
              }
            />
          </label>
          <label class="check">
            <input
              type="checkbox"
              checked={input.readWrite}
              onChange={(e) =>
                setInput({ ...input, readWrite: e.currentTarget.checked })
              }
            />
            Read-write
          </label>
          {input.edit === "add" && (
            <label>
              Save to
              <select
                value={input.scope}
                onChange={(e) =>
                  setInput({ ...input, scope: e.currentTarget.value as Scope })
                }
              >
                <option
                  value="global"
                  disabled={files.global.notWritable !== null}
                >
                  Global settings (every project)
                </option>
                <option
                  value="project"
                  disabled={files.project.notWritable !== null}
                >
                  Project settings
                </option>
              </select>
            </label>
          )}
          {input.scope === "project" && (
            <p class="hint">
              The next start asks you to trust the project's settings again.
            </p>
          )}
          {input.error && <p class="error">{input.error}</p>}
          <div class="buttons">
            <button type="button" onClick={() => setInput(undefined)}>
              Cancel
            </button>
            <button
              type="button"
              class="primary"
              disabled={busy || !input.hostPath.trim()}
              onClick={() => void save(input)}
            >
              Save
            </button>
          </div>
        </Overlay>
      )}
      {confirm && (
        <Overlay onEscape={() => setConfirm(undefined)}>
          <p>{removeQuestion(confirm)}</p>
          <div class="buttons">
            <button type="button" onClick={() => setConfirm(undefined)}>
              Cancel
            </button>
            <button
              type="button"
              class="primary"
              autoFocus
              onClick={() => {
                const row = confirm;
                setConfirm(undefined);
                void remove(row);
              }}
            >
              Remove
            </button>
          </div>
        </Overlay>
      )}
    </div>
  );
}
