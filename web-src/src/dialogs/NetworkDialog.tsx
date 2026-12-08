/**
 * The Network dialog of a running sandbox (`hole modify`): Allowed, Host gateway and Blocked, with Add (for
 * the sandbox only, or also saved to a settings file) and Remove. Every confirmed change applies at once.
 */
import { useEffect, useState } from "preact/hooks";
import {
  type EntryRow,
  allow,
  allowOnPorts,
  entryRows,
  explanation,
  failureText,
  localTime,
  needsRestart,
  removable,
  savedInText,
  splitEntries,
  wildcard,
} from "../network/model";
import type { BlockedName, NetworkFiles, NetworkSetting, Scope } from "../protocol";
import type { DialogProps } from "./page";

/** The sandbox the dialog edits (the state the tool window opens it with). */
export interface SandboxState {
  instanceId: string;
  projectDirectory: string;
  agentSpec: string;
  folder: string;
  unrestricted: boolean;
}

export function sandboxStateOf(state: unknown): SandboxState | undefined {
  if (typeof state !== "object" || state === null) return undefined;
  const s = state as Record<string, unknown>;
  if (typeof s.instanceId !== "string" || typeof s.projectDirectory !== "string") return undefined;
  return {
    instanceId: s.instanceId,
    projectDirectory: s.projectDirectory,
    agentSpec: typeof s.agentSpec === "string" ? s.agentSpec : "",
    folder: typeof s.folder === "string" ? s.folder : "",
    unrestricted: s.unrestricted === true,
  };
}

type Tab = "allow" | "gateway" | "blocked";
type EntriesTab = Exclude<Tab, "blocked">;
const SETTING: Record<EntriesTab, NetworkSetting> = {
  allow: "network.allow",
  gateway: "network.hostGatewayDomains",
};

interface Adding {
  setting: EntriesTab;
  text: string;
  error?: string;
  choosing?: boolean;
}

export function NetworkDialog({ client, close }: DialogProps) {
  const [sandbox, setSandbox] = useState<SandboxState>();
  const [tab, setTab] = useState<Tab>("allow");
  const [rows, setRows] = useState<Partial<Record<EntriesTab, EntryRow[]>>>({});
  const [files, setFiles] = useState<Partial<Record<EntriesTab, NetworkFiles>>>({});
  const [blocked, setBlocked] = useState<BlockedName[]>([]);
  const [selected, setSelected] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [adding, setAdding] = useState<Adding>();
  const [confirm, setConfirm] = useState<{ text: string; run(): void }>();
  const [removed, setRemoved] = useState<string[]>([]);

  const profileOf = (s: SandboxState) => (s.agentSpec.includes(":") ? `profile '${s.agentSpec.split(":")[1]}'` : undefined);

  const loadEntries = async (s: SandboxState, which: EntriesTab, removedNow: string[]) => {
    const setting = SETTING[which];
    const [list, saved] = await Promise.all([
      client.modify("list", s.projectDirectory, s.instanceId, setting),
      client.networkFiles(s.projectDirectory, setting, s.agentSpec),
    ]);
    if (list.failure) setMessage(failureText(list.failure));
    setFiles((f) => ({ ...f, [which]: saved }));
    setRows((r) => ({
      ...r,
      [which]: entryRows(
        list.entries ?? [],
        { global: saved?.globalEntries ?? [], project: saved?.projectEntries ?? [] },
        removedNow,
        saved?.profileEntries ?? [],
        profileOf(s),
      ),
    }));
  };
  const loadBlocked = async (s: SandboxState) => {
    const reply = await client.modify("listBlocked", s.projectDirectory, s.instanceId, "network.allow");
    if (reply.failure) setMessage(failureText(reply.failure));
    setBlocked(reply.blocked ?? []);
  };
  const run = async (work: () => Promise<void>) => {
    setBusy(true);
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
      const parsed = sandboxStateOf(await client.dialogState("network"));
      if (!parsed) {
        close();
        return;
      }
      setSandbox(parsed);
      const memory = await client.pageState(`network/${parsed.instanceId}`);
      const removedNow = Array.isArray(memory) ? memory.filter((m): m is string => typeof m === "string") : [];
      setRemoved(removedNow);
      await Promise.all([
        loadEntries(parsed, "allow", removedNow),
        loadEntries(parsed, "gateway", removedNow),
        loadBlocked(parsed),
      ]);
    });
  }, [client]);

  if (!sandbox) return <div class="dialog-page" />;
  const s = sandbox;

  const add = (which: EntriesTab, text: string, save?: Scope) =>
    run(async () => {
      const values = splitEntries(text);
      if (!values.length) return;
      // the runtime add first: Hole validates the entries, and the file is saved only after it applied them
      const reply = await client.modify("add", s.projectDirectory, s.instanceId, SETTING[which], values);
      if (reply.failure) {
        if (reply.failure.failure === "invalid") {
          setAdding({ setting: which, text, error: reply.failure.message });
        } else {
          setAdding(undefined);
          setMessage(failureText(reply.failure));
        }
        return;
      }
      setAdding(undefined);
      setMessage("");
      if (save) {
        const failed = await client.editEntries(save, s.projectDirectory, SETTING[which], values, false);
        if (failed) setMessage(`Allowed in this sandbox, but not saved to the ${save} settings: ${failed}`);
      }
      await loadEntries(s, which, removed);
      if (which === "allow") await loadBlocked(s);
    });

  const remove = (which: EntriesTab) => {
    const chosen = (rows[which] ?? []).filter((r) => selected.includes(r.entry.entry) && removable(r));
    if (!chosen.length) return;
    const runtime = chosen.filter((r) => r.entry.source === "runtime").map((r) => r.entry.entry);
    const fromFiles = chosen.filter((r) => r.savedIn.length > 0);
    const apply = () =>
      run(async () => {
        if (runtime.length) {
          const reply = await client.modify("remove", s.projectDirectory, s.instanceId, SETTING[which], runtime);
          if (reply.failure) {
            setMessage(failureText(reply.failure));
            return;
          }
        }
        for (const scope of ["global", "project"] as const) {
          const values = fromFiles.filter((r) => r.savedIn.includes(scope)).map((r) => r.entry.entry);
          if (!values.length) continue;
          const failed = await client.editEntries(scope, s.projectDirectory, SETTING[which], values, true);
          if (failed) {
            setMessage(`Not removed from the settings: ${failed}`);
            return;
          }
        }
        let removedNow = removed;
        const pending = chosen.filter(needsRestart).map((r) => r.entry.entry);
        if (pending.length) {
          removedNow = [...new Set([...removed, ...pending])];
          setRemoved(removedNow);
          await client.savePageState(`network/${s.instanceId}`, removedNow);
          await client.offerRestartOnClose("network", s.instanceId);
        }
        setSelected([]);
        await loadEntries(s, which, removedNow);
      });
    if (!fromFiles.length) {
      apply();
      return;
    }
    const where = (r: EntryRow) =>
      [r.entry.source === "runtime" ? "this sandbox" : "", ...r.savedIn.map((scope) => `the ${scope} settings file`)]
        .filter(Boolean)
        .join(" and ");
    setConfirm({
      text: `Remove ${chosen.map((r) => `${r.entry.entry} from ${where(r)}`).join("; ")}? An entry in force from the settings stays until the sandbox restarts; closing this window offers the restart.`,
      run: apply,
    });
  };

  const prefill = (text: string) => {
    setTab("allow");
    setSelected([]);
    setAdding({ setting: "allow", text });
  };

  const entriesTab = (which: EntriesTab) => {
    const list = rows[which] ?? [];
    const readOnly = which === "allow" && s.unrestricted;
    const current = list.find((r) => selected.includes(r.entry.entry));
    const saved = files[which];
    return (
      <>
        {readOnly && <p class="hint">Unrestricted network: everything is already allowed</p>}
        <table class="table">
          <thead>
            <tr>
              <th>Entry</th>
              <th>Source</th>
              <th>Saved in</th>
            </tr>
          </thead>
          <tbody>
            {list.map((r) => (
              <tr
                key={r.entry.entry + r.entry.source}
                class={selected.includes(r.entry.entry) ? "selected" : ""}
                onClick={(e) =>
                  setSelected(
                    e.ctrlKey || e.metaKey
                      ? selected.includes(r.entry.entry)
                        ? selected.filter((x) => x !== r.entry.entry)
                        : [...selected, r.entry.entry]
                      : [r.entry.entry],
                  )
                }
              >
                <td>{r.entry.entry}</td>
                <td>{r.entry.source}</td>
                <td>{savedInText(r)}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {current && explanation(current) && <p class="hint">{explanation(current)}</p>}
        {(["global", "project"] as const).map((scope) =>
          saved?.[scope].problem ? (
            <p key={scope} class="hint">
              The {scope} settings file counts as empty: {saved[scope].problem}
            </p>
          ) : null,
        )}
        {!readOnly && (
          <div class="toolbar">
            <button type="button" disabled={busy} onClick={() => setAdding({ setting: which, text: "" })}>
              Add…
            </button>
            <button
              type="button"
              disabled={busy || !list.some((r) => selected.includes(r.entry.entry) && removable(r))}
              onClick={() => remove(which)}
            >
              Remove
            </button>
            <button type="button" disabled={busy} onClick={() => void run(() => loadEntries(s, which, removed))}>
              Refresh
            </button>
          </div>
        )}
      </>
    );
  };

  const blockedTab = () => {
    const name = blocked.find((b) => selected.includes(b.name))?.name;
    const wild = name ? wildcard(name) : undefined;
    return (
      <>
        <table class="table">
          <thead>
            <tr>
              <th>Name</th>
              <th>Count</th>
              <th>Last seen</th>
            </tr>
          </thead>
          <tbody>
            {blocked.map((b) => (
              <tr
                key={b.name}
                class={selected.includes(b.name) ? "selected" : ""}
                onClick={() => setSelected([b.name])}
                onDblClick={() => prefill(allow(b.name))}
              >
                <td>{b.name}</td>
                <td>{b.count}</td>
                <td>{localTime(b.lastSeen)}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {s.unrestricted && <p class="hint">Unrestricted network: nothing is blocked.</p>}
        <div class="toolbar">
          <button type="button" disabled={!name} onClick={() => name && prefill(allow(name))}>
            Allow
          </button>
          <button type="button" disabled={!name} onClick={() => name && prefill(allowOnPorts(name))}>
            Allow on Ports…
          </button>
          {wild && (
            <button type="button" onClick={() => prefill(wild)}>
              Allow {wild.split(":")[0]}
            </button>
          )}
          <button type="button" disabled={busy} onClick={() => void run(() => loadBlocked(s))}>
            Refresh
          </button>
        </div>
      </>
    );
  };

  const addInput = adding && (
    <div
          class="overlay"
          onKeyDown={(e) => {
            // Escape closes this, not the dialog behind it
            if (e.key === "Escape") {
              e.preventDefault();
              setAdding(undefined);
            }
          }}
        >
      <div class="dialog wide">
        <p class="dialog-title">Add to {adding.setting === "allow" ? "Allowed" : "Host gateway"}</p>
        <input
          autoFocus
          value={adding.text}
          onInput={(e) => setAdding({ ...adding, text: e.currentTarget.value, error: undefined, choosing: false })}
          onKeyDown={(e) => {
            if (e.key === "Enter" && splitEntries(adding.text).length) {
              e.preventDefault();
              setAdding({ ...adding, choosing: true });
            }
          }}
        />
        <p class="hint">Entries separated by spaces: example.com, *.example.com:443,80, db.example.com:5432</p>
        {adding.error && <p class="error">{adding.error}</p>}
        {adding.choosing ? (
          <div
            class="choices"
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                // Escape closes the choice and keeps the input
                e.preventDefault();
                e.stopPropagation();
                setAdding({ ...adding, choosing: false });
              }
            }}
          >
            <button type="button" class="list-row" autoFocus onClick={() => void add(adding.setting, adding.text)}>
              Only Until the Sandbox Stops
            </button>
            {(["global", "project"] as const).map((scope) => {
              const reason = files[adding.setting]?.[scope].notWritable ?? undefined;
              return (
                <button
                  key={scope}
                  type="button"
                  class="list-row"
                  disabled={reason !== undefined}
                  title={reason}
                  onClick={() => void add(adding.setting, adding.text, scope)}
                >
                  Also Save to {scope === "global" ? "Global" : "Project"} Settings
                  {reason ? <span class="dim"> — {reason}</span> : null}
                </button>
              );
            })}
            <p class="hint">Project settings: the next start asks you to trust the change.</p>
          </div>
        ) : (
          <div class="buttons">
            <button type="button" onClick={() => setAdding(undefined)}>
              Cancel
            </button>
            <button
              type="button"
              class="primary"
              disabled={busy || !splitEntries(adding.text).length}
              onClick={() => setAdding({ ...adding, choosing: true })}
            >
              Add
            </button>
          </div>
        )}
      </div>
    </div>
  );

  return (
    <div class="dialog-page">
      <p class="dialog-title">
        Network · {s.folder} · {s.agentSpec} ({s.instanceId})
      </p>
      <div class="tabs-row" role="tablist">
        {(
          [
            ["allow", "Allowed"],
            ["gateway", "Host gateway"],
            ["blocked", "Blocked"],
          ] as const
        ).map(([id, label]) => (
          <button
            key={id}
            type="button"
            role="tab"
            class={tab === id ? "selected" : ""}
            onClick={() => {
              setTab(id);
              setSelected([]);
            }}
          >
            {label}
          </button>
        ))}
      </div>
      <div class="scroll">{tab === "blocked" ? blockedTab() : entriesTab(tab)}</div>
      {message && <p class="error">{message}</p>}
      <div class="buttons">
        <span class="spacer" />
        <button type="button" class="primary" onClick={close}>
          Close
        </button>
      </div>
      {addInput}
      {confirm && (
        <div
          class="overlay"
          onKeyDown={(e) => {
            // Escape closes this, not the dialog behind it
            if (e.key === "Escape") {
              e.preventDefault();
              setConfirm(undefined);
            }
          }}
        >
          <div class="dialog">
            <p>{confirm.text}</p>
            <div class="buttons">
              <button type="button" onClick={() => setConfirm(undefined)}>
                Cancel
              </button>
              <button
                type="button"
                class="primary"
                autoFocus
                onClick={() => {
                  const next = confirm;
                  setConfirm(undefined);
                  next.run();
                }}
              >
                Remove
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
