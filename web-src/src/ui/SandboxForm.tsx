/**
 * The sandbox form of the New Sandbox and Edit Favourites dialogs: agent, profile, project path, the Hole
 * settings links, the options, the libraries, the agent arguments and the command preview.
 */
import { useEffect, useRef, useState } from "preact/hooks";
import type { FormChecks, Problem } from "../favourites/form";
import type { PluginClient } from "../host/client";
import type { PreviewReply, SandboxConfig, Scope, Worktree } from "../protocol";
import { Overlay } from "./Overlay";

/**
 * Asks the code for the checks and the preview of the form, debounced; stale answers are dropped. The checks
 * (several Hole runs on the plugin's only thread) are asked only when what they depend on changes, and never
 * while one is still answered: the latest values follow then.
 */
export function useFormFacts(
  client: PluginClient,
  config: SandboxConfig,
): { checks?: FormChecks; preview?: PreviewReply; recheck(): void } {
  const [checks, setChecks] = useState<FormChecks>();
  const [preview, setPreview] = useState<PreviewReply>();
  const [version, setVersion] = useState(0);
  const sequence = useRef(0);
  const inFlight = useRef(false);
  const queued = useRef<SandboxConfig | undefined>(undefined);
  const previewKey = JSON.stringify(config);
  const checksKey = JSON.stringify([config.agent, config.profile, config.projectPath, config.libraries, version]);

  useEffect(() => {
    const current = ++sequence.current;
    const timer = setTimeout(() => {
      void client
        .preview(config)
        .then((p) => current === sequence.current && setPreview(p))
        .catch(() => {});
    }, 300);
    return () => clearTimeout(timer);
  }, [previewKey]);

  useEffect(() => {
    const ask = (values: SandboxConfig) => {
      inFlight.current = true;
      void client
        .formChecks(values)
        .then((c) => {
          if (!queued.current) setChecks(c);
        })
        .catch(() => {})
        .finally(() => {
          inFlight.current = false;
          const next = queued.current;
          queued.current = undefined;
          if (next) ask(next);
        });
    };
    const timer = setTimeout(() => {
      if (inFlight.current) queued.current = config;
      else ask(config);
    }, 300);
    return () => clearTimeout(timer);
  }, [checksKey]);

  return { checks, preview, recheck: () => setVersion((v) => v + 1) };
}

export interface SandboxFormProps {
  client: PluginClient;
  config: SandboxConfig;
  onChange(config: SandboxConfig): void;
  checks?: FormChecks;
  preview?: PreviewReply;
  problems: Problem[];
  /** The favourite form: an empty path means "choose at every start". */
  projectPathOptional?: boolean;
  /** Re-runs the checks (after a settings file was created). */
  onRecheck(): void;
}

/** The note the preview adds when the settings turn the sidecar on. */
const DOCKER_BY_SETTINGS = "(Docker-in-Docker enabled by the settings)";

export function SandboxForm(props: SandboxFormProps) {
  const { client, config, checks, problems } = props;
  const [worktrees, setWorktrees] = useState<Worktree[]>([]);
  const [projectRoot, setProjectRoot] = useState<string>();
  const [question, setQuestion] = useState<{ scope: Scope; path: string }>();
  useEffect(() => {
    void client.worktrees().then((w) => {
      setWorktrees(w.worktrees.filter((t) => !t.bare));
      setProjectRoot(w.projectRoot ?? undefined);
    });
  }, [client]);
  const set = (patch: Partial<SandboxConfig>) => props.onChange({ ...config, ...patch });
  const problem = (field: Problem["field"], index = -1) =>
    problems.find((p) => p.field === field && p.index === index)?.message;
  const dockerForced = checks?.dockerBySettings ?? false;
  const note = dockerForced && !config.withDocker ? `  ${DOCKER_BY_SETTINGS}` : "";

  const browse = async () => {
    const path = await client.pickDirectory("Project Path", config.projectPath.startsWith("/") ? config.projectPath : undefined);
    if (path) set({ projectPath: path });
  };

  return (
    <div class="form">
      <label>
        Agent
        <input
          list="agents"
          value={config.agent}
          autoFocus
          onInput={(e) => set({ agent: e.currentTarget.value })}
          class={problem("agent") ? "invalid" : ""}
        />
        <datalist id="agents">
          {(checks?.agents ?? ["claude", "gemini", "codex"]).map((a) => (
            <option key={a} value={a} />
          ))}
        </datalist>
      </label>
      {problem("agent") && <p class="error">{problem("agent")}</p>}
      <label>
        Profile
        <input
          list="profiles"
          value={config.profile}
          placeholder="none"
          onInput={(e) => set({ profile: e.currentTarget.value })}
          class={problem("profile") ? "invalid" : ""}
        />
        <datalist id="profiles">
          {(checks?.profiles ?? []).map((p) => (
            <option key={p} value={p} />
          ))}
        </datalist>
      </label>
      {problem("profile") && <p class="error">{problem("profile")}</p>}
      <label>
        Project path
        <span class="row">
          <input
            list="worktrees"
            value={config.projectPath}
            placeholder={props.projectPathOptional ? "Choose at start" : "."}
            onInput={(e) => set({ projectPath: e.currentTarget.value })}
            class={problem("projectPath") ? "invalid" : ""}
          />
          <button type="button" onClick={() => void browse()}>
            Browse…
          </button>
        </span>
        <datalist id="worktrees">
          {worktrees.map((w) => (
            <option key={w.path} value={w.path}>
              {w.branch ?? ""}
            </option>
          ))}
        </datalist>
      </label>
      {props.projectPathOptional && (
        <p class="hint">
          Empty: choose the project root, a git worktree or an external folder at every start. `.` is the IDE project root.
        </p>
      )}
      {problem("projectPath") && <p class="error">{problem("projectPath")}</p>}
      <fieldset>
        <legend>Hole settings</legend>
        {(
          [
            ["global", "Global", checks?.globalSettings],
            ["project", "Project", checks?.projectSettings],
          ] as const
        ).map(([scope, name, file]) =>
          file ? (
            <p key={scope} class="settings-row">
              {name}: <span class={file.exists ? "" : "dim"}>{file.path}</span>{" "}
              {file.exists ? (
                <button type="button" class="link" onClick={() => void client.openFile(file.path)}>
                  Open
                </button>
              ) : (
                <>
                  <span class="dim">(not created)</span>{" "}
                  <button type="button" class="link" onClick={() => setQuestion({ scope, path: file.path })}>
                    Create
                  </button>
                </>
              )}
            </p>
          ) : null,
        )}
      </fieldset>
      <fieldset class="options">
        <legend>Sandbox options</legend>
        <Check
          label="Docker-in-Docker sidecar"
          hint={dockerForced ? "enabled by the settings" : "--with-docker"}
          checked={config.withDocker || dockerForced}
          disabled={dockerForced}
          onChange={(v) => set({ withDocker: v })}
        />
        <Check label="Unrestricted network" hint="-u" checked={config.unrestrictedNetwork} onChange={(v) => set({ unrestrictedNetwork: v })} />
        <Check label="Trust project settings" hint="--trust-project" checked={config.trustProject} onChange={(v) => set({ trustProject: v })} />
        <Check label="Log network access on exit" hint="-n" checked={config.dumpNetworkAccess} onChange={(v) => set({ dumpNetworkAccess: v })} />
        <Check label="Rebuild images" hint="-r" checked={config.rebuild} onChange={(v) => set({ rebuild: v })} />
        <Check label="Update agents before start" hint="--update-agents" checked={config.updateAgents} onChange={(v) => set({ updateAgents: v })} />
        <Check label="Image paste" hint="paste images into the agent" checked={config.imagePaste} onChange={(v) => set({ imagePaste: v })} />
      </fieldset>
      <fieldset>
        <legend>Libraries</legend>
        {config.libraries.map((library, index) => (
          <div key={index}>
            <span class="row">
              <input
                value={library.path}
                placeholder="Host path"
                class={problem("library", index) ? "invalid" : ""}
                onInput={(e) =>
                  set({
                    libraries: config.libraries.map((l, i) => (i === index ? { ...l, path: e.currentTarget.value } : l)),
                  })
                }
              />
              <Check
                label=":rw"
                checked={library.readWrite}
                onChange={(v) =>
                  set({ libraries: config.libraries.map((l, i) => (i === index ? { ...l, readWrite: v } : l)) })
                }
              />
              <button
                type="button"
                title="Remove"
                onClick={() => set({ libraries: config.libraries.filter((_, i) => i !== index) })}
              >
                −
              </button>
            </span>
            {problem("library", index) && <p class="error">{problem("library", index)}</p>}
          </div>
        ))}
        <button type="button" onClick={() => set({ libraries: [...config.libraries, { path: "", readWrite: false }] })}>
          Add Library
        </button>
      </fieldset>
      <label>
        Agent arguments
        <input value={config.agentArgs} placeholder="passed after --" onInput={(e) => set({ agentArgs: e.currentTarget.value })} />
      </label>
      <fieldset class="preview">
        <legend>Command</legend>
        <p>
          <span class="dim">Start</span> <code>{(props.preview?.start ?? "…") + note}</code>
        </p>
        <p>
          <span class="dim">Debug</span> <code>{(props.preview?.debug ?? "…") + note}</code>
        </p>
      </fieldset>
      {question && (
        <Overlay onEscape={() => setQuestion(undefined)}>
            <p>
              Create the {question.scope} settings file {question.path} from Hole's template?
            </p>
            <div class="buttons">
              <button type="button" onClick={() => setQuestion(undefined)}>
                Cancel
              </button>
              <button
                type="button"
                class="primary"
                autoFocus
                onClick={() => {
                  const { scope } = question;
                  setQuestion(undefined);
                  // the project file of the typed directory, or of the project root while it is not one
                  const directory =
                    checks?.projectDirectory && checks.projectDirectoryExists !== false
                      ? checks.projectDirectory
                      : (projectRoot ?? "");
                  void client
                    .createSettingsFile(scope, directory)
                    .then(() => props.onRecheck())
                    .catch((e) => console.error(e));
                }}
              >
                Create
              </button>
            </div>
        </Overlay>
      )}
    </div>
  );
}

function Check(props: { label: string; hint?: string; checked: boolean; disabled?: boolean; onChange(value: boolean): void }) {
  return (
    <label class="check">
      <input
        type="checkbox"
        checked={props.checked}
        disabled={props.disabled}
        onChange={(e) => props.onChange(e.currentTarget.checked)}
      />
      {props.label}
      {props.hint && <span class="dim"> {props.hint}</span>}
    </label>
  );
}
