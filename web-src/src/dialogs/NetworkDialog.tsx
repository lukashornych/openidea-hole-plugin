/**
 * The Network dialog of a running sandbox (`hole modify`): Allowed, Host gateway and Blocked, with Add (for
 * the sandbox only, or also saved to a settings file) and Remove. Every confirmed change applies at once.
 */
import type { ComponentChildren } from "preact";
import { useEffect, useRef, useState } from "preact/hooks";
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
import type {
  BlockedName,
  NetworkFiles,
  NetworkSetting,
  Scope,
} from "../protocol";
import { Icon } from "../ui/icons";
import { Overlay } from "../ui/Overlay";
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
  if (
    typeof s.instanceId !== "string" ||
    typeof s.projectDirectory !== "string"
  )
    return undefined;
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
  const [files, setFiles] = useState<Partial<Record<EntriesTab, NetworkFiles>>>(
    {},
  );
  const [blocked, setBlocked] = useState<BlockedName[]>([]);
  const [selected, setSelected] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [adding, setAdding] = useState<Adding>();
  const [confirm, setConfirm] = useState<{ text: string; run(): void }>();
  const [removed, setRemoved] = useState<string[]>([]);

  const profileOf = (s: SandboxState) =>
    s.agentSpec.includes(":")
      ? `profile '${s.agentSpec.split(":")[1]}'`
      : undefined;

  const loadEntries = async (
    s: SandboxState,
    which: EntriesTab,
    removedNow: string[],
  ) => {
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
        {
          global: saved?.globalEntries ?? [],
          project: saved?.projectEntries ?? [],
        },
        removedNow,
        saved?.profileEntries ?? [],
        profileOf(s),
      ),
    }));
  };
  const loadBlocked = async (s: SandboxState) => {
    // an unrestricted sandbox blocks nothing
    if (s.unrestricted) return;
    const reply = await client.modify(
      "listBlocked",
      s.projectDirectory,
      s.instanceId,
      "network.allow",
    );
    if (reply.failure) setMessage(failureText(reply.failure));
    setBlocked(reply.blocked ?? []);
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
      const parsed = sandboxStateOf(await client.dialogState("network"));
      if (!parsed) {
        close();
        return;
      }
      setSandbox(parsed);
      const memory = await client.pageState(`network/${parsed.instanceId}`);
      const removedNow = Array.isArray(memory)
        ? memory.filter((m): m is string => typeof m === "string")
        : [];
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
      const reply = await client.modify(
        "add",
        s.projectDirectory,
        s.instanceId,
        SETTING[which],
        values,
      );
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
        const failed = await client.editEntries(
          save,
          s.projectDirectory,
          SETTING[which],
          values,
          false,
        );
        if (failed)
          setMessage(
            `Allowed in this sandbox, but not saved to the ${save} settings: ${failed}`,
          );
      }
      await loadEntries(s, which, removed);
      if (which === "allow") await loadBlocked(s);
    });

  const remove = (which: EntriesTab) => {
    const chosen = (rows[which] ?? []).filter(
      (r) => selected.includes(r.entry.entry) && removable(r),
    );
    if (!chosen.length) return;
    const runtime = chosen
      .filter((r) => r.entry.source === "runtime")
      .map((r) => r.entry.entry);
    const fromFiles = chosen.filter((r) => r.savedIn.length > 0);
    const apply = () =>
      run(async () => {
        const pendingRows = chosen.filter(needsRestart);
        // before any edit: a close meanwhile still offers the restart
        if (pendingRows.length)
          await client.offerRestartOnClose("network", s.instanceId);
        // every row is tried; what failed is told, what worked stays done
        const failures: string[] = [];
        const failedRows = new Set<string>();
        if (runtime.length) {
          const reply = await client.modify(
            "remove",
            s.projectDirectory,
            s.instanceId,
            SETTING[which],
            runtime,
          );
          if (reply.failure) {
            failures.push(failureText(reply.failure));
            for (const entry of runtime) failedRows.add(entry);
          }
        }
        for (const scope of ["global", "project"] as const) {
          const values = fromFiles
            .filter((r) => r.savedIn.includes(scope))
            .map((r) => r.entry.entry);
          if (!values.length) continue;
          const failed = await client.editEntries(
            scope,
            s.projectDirectory,
            SETTING[which],
            values,
            true,
          );
          if (failed) {
            failures.push(`Not removed from the ${scope} settings: ${failed}`);
            for (const entry of values) failedRows.add(entry);
          }
        }
        let removedNow = removed;
        const pending = pendingRows
          .map((r) => r.entry.entry)
          .filter((entry) => !failedRows.has(entry));
        if (pending.length) {
          removedNow = [...new Set([...removed, ...pending])];
          setRemoved(removedNow);
          await client.savePageState(`network/${s.instanceId}`, removedNow);
        }
        setSelected([]);
        await loadEntries(s, which, removedNow);
        if (failures.length) setMessage(failures.join(" "));
      });
    if (!fromFiles.length) {
      apply();
      return;
    }
    const where = (r: EntryRow) =>
      [
        r.entry.source === "runtime" ? "this sandbox" : "",
        ...r.savedIn.map((scope) => `the ${scope} settings file`),
      ]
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
        {!readOnly && (
          <div class="toolbar" role="toolbar">
            <button
              type="button"
              class="k-ib"
              title="Add…"
              aria-label="Add…"
              disabled={busy}
              onClick={() => setAdding({ setting: which, text: "" })}
            >
              <Icon name="add" />
            </button>
            <button
              type="button"
              class="k-ib"
              title="Remove"
              aria-label="Remove"
              disabled={
                busy ||
                !list.some((r) => selected.includes(r.entry.entry)) ||
                !list
                  .filter((r) => selected.includes(r.entry.entry))
                  .every(removable)
              }
              onClick={() => remove(which)}
            >
              <Icon name="remove" />
            </button>
            <span class="separator" />
            <button
              type="button"
              class="k-ib"
              title="Refresh"
              aria-label="Refresh"
              disabled={busy}
              onClick={() => void run(() => loadEntries(s, which, removed))}
            >
              <Icon name="refresh" />
            </button>
          </div>
        )}
        <div class="scroll">
          {readOnly && (
            <p class="hint">
              Unrestricted network: everything is already allowed
            </p>
          )}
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
          {current && explanation(current) && (
            <p class="hint">{explanation(current)}</p>
          )}
          {(["global", "project"] as const).map((scope) =>
            saved?.[scope].problem ? (
              <p key={scope} class="hint">
                The {scope} settings file counts as empty: {saved[scope].problem}
              </p>
            ) : null,
          )}
        </div>
      </>
    );
  };

  const blockedTab = () => {
    const name = blocked.find((b) => selected.includes(b.name))?.name;
    const wild = name ? wildcard(name) : undefined;
    return (
      <>
        <div class="toolbar" role="toolbar">
          <button
            type="button"
            disabled={!name || s.unrestricted}
            onClick={() => name && prefill(allow(name))}
          >
            Allow
          </button>
          <button
            type="button"
            disabled={!name || s.unrestricted}
            onClick={() => name && prefill(allowOnPorts(name))}
          >
            Allow on Ports…
          </button>
          {wild && (
            <button
              type="button"
              disabled={s.unrestricted}
              onClick={() => prefill(wild)}
            >
              Allow {wild.split(":")[0]}
            </button>
          )}
          <span class="spacer" />
          <button
            type="button"
            class="k-ib"
            title="Refresh"
            aria-label="Refresh"
            disabled={busy || s.unrestricted}
            onClick={() => void run(() => loadBlocked(s))}
          >
            <Icon name="refresh" />
          </button>
        </div>
        <div class="scroll">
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
                  onDblClick={() => !s.unrestricted && prefill(allow(b.name))}
                >
                  <td>{b.name}</td>
                  <td>{b.count}</td>
                  <td>{localTime(b.lastSeen)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {s.unrestricted && (
            <p class="hint">Unrestricted network: nothing is blocked.</p>
          )}
        </div>
      </>
    );
  };

  const addInput = adding && (
    <Overlay
      wide
      onEscape={() =>
        // Escape closes the choice and keeps the input, then the input
        adding.choosing
          ? setAdding({ ...adding, choosing: false })
          : setAdding(undefined)
      }
    >
      <p class="dialog-title">
        Add to {adding.setting === "allow" ? "Allowed" : "Host gateway"}
      </p>
      <input
        value={adding.text}
        onInput={(e) =>
          setAdding({
            ...adding,
            text: e.currentTarget.value,
            error: undefined,
            choosing: false,
          })
        }
        onKeyDown={(e) => {
          if (e.key === "Enter" && splitEntries(adding.text).length) {
            e.preventDefault();
            setAdding({ ...adding, choosing: true });
          }
        }}
      />
      <p class="hint">
        Entries separated by spaces: example.com, *.example.com:443,80,
        db.example.com:5432
      </p>
      {adding.error && <p class="error">{adding.error}</p>}
      {adding.choosing ? (
        <Choices>
          <button
            type="button"
            class="list-row"
            disabled={busy}
            onClick={() => void add(adding.setting, adding.text)}
          >
            Only Until the Sandbox Stops
          </button>
          {(["global", "project"] as const).map((scope) => {
            const reason =
              files[adding.setting]?.[scope].notWritable ?? undefined;
            return (
              <button
                key={scope}
                type="button"
                class="list-row"
                disabled={busy || reason !== undefined}
                title={reason}
                onClick={() => void add(adding.setting, adding.text, scope)}
              >
                Also Save to {scope === "global" ? "Global" : "Project"}{" "}
                Settings
                {reason ? <span class="dim"> — {reason}</span> : null}
              </button>
            );
          })}
          <p class="hint">
            Project settings: the next start asks you to trust the change.
          </p>
        </Choices>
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
    </Overlay>
  );

  return (
    <div class="dialog-page">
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
        <p class="context">
          {s.folder} · {s.agentSpec} · {s.instanceId}
        </p>
      </div>
      <div class="table-panel">
        {tab === "blocked" ? blockedTab() : entriesTab(tab)}
      </div>
      {message && <p class="error">{message}</p>}
      {addInput}
      {confirm && (
        <Overlay onEscape={() => setConfirm(undefined)}>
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
        </Overlay>
      )}
    </div>
  );
}

/** The save choices of an add; the first takes the focus, so Enter and Escape act on the choice. */
function Choices({ children }: { children: ComponentChildren }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(
    () =>
      box.current
        ?.querySelector<HTMLButtonElement>("button:not([disabled])")
        ?.focus(),
    [],
  );
  return (
    <div class="choices" ref={box}>
      {children}
    </div>
  );
}
