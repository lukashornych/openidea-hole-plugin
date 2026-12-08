/** The header of a sandbox tab: project, pills, status and the toolbar. Decisions come from `headerModel`. */
import { useState } from "preact/hooks";
import type { Scope } from "../protocol";
import { headerModel, pillTooltip } from "../session/header";
import { type TabView, SessionManager } from "../session/manager";

export interface HeaderActions {
  restart(tab: TabView): void;
  close(tab: TabView): void;
  toggleDocker(tab: TabView): void;
  toggleUnrestricted(tab: TabView): void;
  showInformation(tab: TabView): void;
  openSettingsFile(tab: TabView, scope: Scope): void;
  /** Opens the Network dialog; undefined while it does not exist. */
  network?(tab: TabView): void;
  /** Opens the Libraries dialog; undefined while it does not exist. */
  libraries?(tab: TabView): void;
}

export function Header({ tab, now, actions }: { tab: TabView; now: number; actions: HeaderActions }) {
  const model = headerModel(tab, tab.checkout, tab.staged, now);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const dockerTip = pillTooltip("Docker-in-Docker", model.docker, model.dockerStaged, model.dockerToggle);
  const networkTip = pillTooltip("unrestricted network", model.unrestricted, model.unrestrictedStaged, model.networkToggle);
  return (
    <div class="header">
      {model.pending ? (
        <span class="skeleton" aria-label="Waiting for Hole" />
      ) : (
        <span class="project" title={model.projectPath}>
          {model.project || SessionManager.folderOf(tab)}
        </span>
      )}
      {model.debug && <span class="pill debug">Debug Shell</span>}
      {model.metadata && (
        <>
          <Pill
            label="Network"
            value={model.unrestricted ? "UNRESTRICTED" : "RESTRICTED"}
            tone={model.unrestricted ? "danger" : "warning"}
            staged={model.unrestrictedStaged}
            tooltip={networkTip}
            onClick={model.networkToggle ? () => actions.toggleUnrestricted(tab) : undefined}
          />
          <Pill
            label="Docker"
            value={model.docker ? "ON" : "NO"}
            tone="plain"
            staged={model.dockerStaged}
            tooltip={dockerTip}
            onClick={model.dockerToggle ? () => actions.toggleDocker(tab) : undefined}
          />
        </>
      )}
      {model.restarting && <span class="status">{model.restarting}</span>}
      {model.exited && (
        <span class="status exited">
          {model.exited}
          <button type="button" class="link" onClick={() => actions.close(tab)}>
            Close
          </button>
        </span>
      )}
      <span class="toolbar">
        {model.apply && (
          <button type="button" title="Restart the sandbox with the staged changes" onClick={() => actions.restart(tab)}>
            Apply
          </button>
        )}
        <button
          type="button"
          class="icon"
          title="Sandbox Information"
          aria-label="Sandbox Information"
          onClick={() => actions.showInformation(tab)}
        >
          ⓘ
        </button>
        <button type="button" disabled={!model.restart} onClick={() => actions.restart(tab)}>
          Restart
        </button>
        {actions.network && (
          <button type="button" disabled={!model.network} onClick={() => actions.network?.(tab)}>
            Network…
          </button>
        )}
        {actions.libraries && (
          <button type="button" disabled={!model.libraries} onClick={() => actions.libraries?.(tab)}>
            Libraries…
          </button>
        )}
        <span class="popup-anchor">
          <button
            type="button"
            class="icon"
            title="Settings Files"
            aria-label="Settings Files"
            disabled={!model.metadata}
            onClick={() => setSettingsOpen(!settingsOpen)}
          >
            ⚙
          </button>
          {settingsOpen && model.metadata && (
            <div
              class="menu"
              role="menu"
              tabIndex={-1}
              ref={(element) => element?.focus()}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  e.preventDefault();
                  setSettingsOpen(false);
                }
              }}
              onFocusOut={(e) => {
                // a click outside the menu closes it
                if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setSettingsOpen(false);
              }}
            >
              <div class="menu-title">Settings used: {model.settingsLabel}</div>
              {(["global", "project"] as const).map((scope) => {
                const used = scope === "global" ? model.globalUsed : model.projectUsed;
                const name = scope === "global" ? "Global" : "Project";
                return (
                  <button
                    key={scope}
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setSettingsOpen(false);
                      actions.openSettingsFile(tab, scope);
                    }}
                  >
                    {used ? name : `${name} (not used; restart to apply after creating it)`}
                  </button>
                );
              })}
            </div>
          )}
        </span>
      </span>
    </div>
  );
}

function Pill(props: {
  label: string;
  value: string;
  tone: "danger" | "warning" | "plain";
  staged: boolean;
  tooltip?: string;
  onClick?(): void;
}) {
  const content = (
    <>
      {props.staged && <span class="staged-mark">⚠</span>}
      {props.label} <b>{props.value}</b>
    </>
  );
  return props.onClick ? (
    <button type="button" class={`pill ${props.tone}`} title={props.tooltip} onClick={props.onClick}>
      {content}
    </button>
  ) : (
    <span class={`pill ${props.tone}`} title={props.tooltip}>
      {content}
    </span>
  );
}
