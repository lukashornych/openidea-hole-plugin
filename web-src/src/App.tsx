/** The Hole tool window: the tab strip, the selected tab's header and terminal, or the empty state. */
import { useEffect, useReducer, useState } from "preact/hooks";
import type { HoleCapability, StartMode } from "./protocol";
import { type SessionManager, type TabView, SessionManager as Manager } from "./session/manager";
import { restartQuestion, tabTitle, tooltip } from "./session/presentation";
import { BugIcon, StatusDot } from "./ui/icons";

/** What the page shows a terminal with (`XtermTerminals`). */
export interface TerminalView {
  attach(tabId: string, element: HTMLElement): void;
  focus(tabId: string): void;
}

export interface AppProps {
  manager: SessionManager;
  terminals: TerminalView;
  /** The last Hole probe; undefined before it answered. */
  capability?: HoleCapability;
  /** Starts a sandbox from the empty state or `+`. */
  onNewSandbox(mode: StartMode): void;
}

/** Re-renders on every change of the manager, and every second while a restart is prepared. */
function useManager(manager: SessionManager): TabView[] {
  const [, bump] = useReducer((n: number, _: void) => n + 1, 0);
  const rerender = () => bump();
  useEffect(() => manager.subscribe(rerender), [manager]);
  const tabs = manager.views();
  const restarting = tabs.some((tab) => tab.restartingSince !== undefined);
  useEffect(() => {
    if (!restarting) return;
    const timer = setInterval(rerender, 1_000);
    return () => clearInterval(timer);
  }, [restarting]);
  return tabs;
}

export function App({ manager, terminals, capability, onNewSandbox }: AppProps) {
  const tabs = useManager(manager);
  const selected = manager.selected();
  const [confirmingId, setConfirmingId] = useState<string>();
  const starting = manager.isStarting();

  // after the render that showed the tab's terminal
  useEffect(() => {
    if (selected) terminals.focus(selected);
  }, [selected, terminals]);

  if (!tabs.length) {
    return <EmptyState capability={capability} starting={starting} onNewSandbox={onNewSandbox} />;
  }

  const restart = (tab: TabView) => {
    // a running sandbox is asked about first; an exited one has no session to lose
    if (tab.state === "running") setConfirmingId(tab.id);
    else manager.restart(tab.id);
  };
  // the question only while its tab still runs
  const confirming = tabs.find((tab) => tab.id === confirmingId && tab.state === "running");

  return (
    <div class="window">
      <div class="tabs" role="tablist">
        {tabs.map((tab) => (
          <TabButton
            key={tab.id}
            tab={tab}
            selected={tab.id === selected}
            onSelect={() => manager.select(tab.id)}
            onClose={() => manager.close(tab.id)}
          />
        ))}
        <button
          type="button"
          class="tab-action"
          disabled={starting}
          title="New Sandbox (Shift+click: Debug Shell)"
          onClick={(e) => onNewSandbox(e.shiftKey ? "debug" : "agent")}
        >
          +
        </button>
      </div>
      {tabs.map((tab) => (
        <div key={tab.id} class="tab-body" hidden={tab.id !== selected}>
          <Header
            tab={tab}
            onRestart={() => restart(tab)}
            onClose={() => manager.close(tab.id)}
          />
          <div
            class="terminal"
            ref={(element) => {
              if (element && tab.id === selected) terminals.attach(tab.id, element);
            }}
          />
        </div>
      ))}
      {confirming && (
        <Confirm
          question={restartQuestion(confirming.config, Manager.folderOf(confirming), [], confirming.info?.runtimeEntryCount ?? 0)}
          onAnswer={(yes) => {
            setConfirmingId(undefined);
            if (yes) manager.restart(confirming.id);
          }}
        />
      )}
    </div>
  );
}

function TabButton(props: { tab: TabView; selected: boolean; onSelect(): void; onClose(): void }) {
  const { tab } = props;
  return (
    <div
      class={`tab${props.selected ? " selected" : ""}`}
      role="tab"
      aria-selected={props.selected}
      title={tooltip(tab.instanceId, tab.projectDirectory ?? tab.info?.projectPath ?? tab.config.projectPath)}
      onMouseDown={(e) => {
        if (e.button === 1) {
          e.preventDefault();
          props.onClose();
        }
      }}
      onClick={props.onSelect}
    >
      <StatusDot state={tab.state} />
      {tab.mode === "debug" && <BugIcon />}
      <span class="tab-title">{tabTitle(tab.config, tab.agentTitle, Manager.folderOf(tab))}</span>
      <button
        type="button"
        class="tab-close"
        title="Close"
        aria-label="Close"
        onClick={(e) => {
          e.stopPropagation();
          props.onClose();
        }}
      >
        ×
      </button>
    </div>
  );
}

function Header(props: { tab: TabView; onRestart(): void; onClose(): void }) {
  const { tab } = props;
  const restarting = tab.restartingSince !== undefined;
  const canRestart = !restarting && (tab.state === "running" || tab.state === "exited");
  const path = tab.projectDirectory ?? tab.info?.projectPath ?? tab.config.projectPath;
  return (
    <div class="header">
      <span class="project" title={path}>
        {Manager.folderOf(tab)}
      </span>
      {restarting && (
        <span class="status">Restarting for {Math.floor((Date.now() - (tab.restartingSince ?? 0)) / 1000)} s</span>
      )}
      {!restarting && tab.state === "exited" && (
        <span class="status exited">
          {tab.exitCode === null || tab.exitCode === undefined ? "Exited" : `Exited with code ${tab.exitCode}`}
          <button type="button" class="link" onClick={props.onClose}>
            Close
          </button>
        </span>
      )}
      <span class="toolbar">
        <button type="button" disabled={!canRestart} onClick={props.onRestart} title="Restart">
          Restart
        </button>
      </span>
    </div>
  );
}

function EmptyState(props: { capability?: HoleCapability; starting: boolean; onNewSandbox(mode: StartMode): void }) {
  const cannotStart =
    props.capability && (props.capability.status === "unsupported" || props.capability.status === "notFound");
  return (
    <div class="empty">
      <p>No sandboxes are running</p>
      <p>
        <button
          type="button"
          class="link"
          disabled={cannotStart || props.starting}
          onClick={(e) => props.onNewSandbox(e.shiftKey ? "debug" : "agent")}
        >
          New Sandbox…
        </button>
      </p>
      {cannotStart && <p class="notice">{props.capability?.message}</p>}
    </div>
  );
}

function Confirm(props: { question: string; onAnswer(yes: boolean): void }) {
  return (
    <div class="overlay" role="dialog" aria-modal="true">
      <div class="dialog">
        <p>{props.question}</p>
        <div class="buttons">
          <button type="button" onClick={() => props.onAnswer(false)}>
            Cancel
          </button>
          <button type="button" class="primary" autoFocus onClick={() => props.onAnswer(true)}>
            Restart
          </button>
        </div>
      </div>
    </div>
  );
}
