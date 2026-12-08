/** The Hole tool window: the tab strip, the selected tab's header and terminal, or the empty state. */
import type { ComponentChildren } from "preact";
import { useEffect, useReducer, useState } from "preact/hooks";
import { type EmptyStateLine, type Favourite, type Favourites, emptyState } from "./favourites/model";
import type { HoleCapability, Scope, SettingsFile, StartMode } from "./protocol";
import { type SessionManager, type TabView, SessionManager as Manager } from "./session/manager";
import { restartQuestion, tabTitle, tooltip } from "./session/presentation";
import { changes } from "./session/staged";
import { Header } from "./ui/Header";
import { BugIcon, StatusDot } from "./ui/icons";

/** What the page shows a terminal with (`XtermTerminals`). */
export interface TerminalView {
  attach(tabId: string, element: HTMLElement): void;
  focus(tabId: string): void;
}

/** What the tool window asks of the code besides the sandboxes. */
export interface AppServices {
  /** Where a settings file is; undefined when Hole cannot tell (the code has told the user). */
  settingsFile(scope: Scope, projectDirectory: string): Promise<SettingsFile | undefined>;
  createSettingsFile(scope: Scope, projectDirectory: string): Promise<SettingsFile | undefined>;
  openFile(path: string): Promise<void>;
  /** Copies text to the clipboard; false when the plugin may not. */
  copy(text: string): Promise<boolean>;
}

export interface AppProps {
  manager: SessionManager;
  terminals: TerminalView;
  services: AppServices;
  /** The last Hole probe; undefined before it answered. */
  capability?: HoleCapability;
  favourites: Favourites;
  /** Opens the New Sandbox dialog. */
  onNewSandbox(): void;
  /** Opens the favourites popup (`+`, More…). */
  onFavourites(): void;
  onEditFavourites(): void;
  onFavourite(favourite: Favourite, mode: StartMode): void;
  /** Opens the Network / Libraries dialog of a tab. */
  onNetwork?(tab: TabView): void;
  onLibraries?(tab: TabView): void;
  /** A closed Network or Libraries dialog changed the settings: offer to restart this instance once. */
  restartOffer?: { instanceId: string };
  onRestartOfferShown?(): void;
}

/** A question drawn in the page (a blocking IDE prompt would hold up the poll of every sandbox). */
interface Question {
  tabId: string;
  /** Withdrawn when the tab no longer runs (a restart question). */
  whileRunning?: boolean;
  text: string;
  confirm: string;
  onYes(): void;
}

/** Re-renders on every change of the manager, and every second while a restart is prepared. */
function useManager(manager: SessionManager): TabView[] {
  const [, bump] = useReducer((n: number, _: void) => n + 1, 0);
  useEffect(() => manager.subscribe(() => bump()), [manager]);
  const tabs = manager.views();
  const restarting = tabs.some((tab) => tab.restartingSince !== undefined);
  useEffect(() => {
    if (!restarting) return;
    const timer = setInterval(() => bump(), 1_000);
    return () => clearInterval(timer);
  }, [restarting]);
  return tabs;
}

export function App(props: AppProps) {
  const { manager, terminals, services } = props;
  const tabs = useManager(manager);
  const selected = manager.selected();
  const [question, setQuestion] = useState<Question>();
  const [information, setInformation] = useState<string>();
  const starting = manager.isStarting();

  // after the render that showed the tab's terminal
  useEffect(() => {
    if (selected) terminals.focus(selected);
  }, [selected, terminals]);

  useEffect(() => {
    if (!props.restartOffer) return;
    const tab = tabs.find((t) => t.instanceId === props.restartOffer?.instanceId && t.state === "running");
    props.onRestartOfferShown?.();
    if (tab) restart(tab);
  }, [props.restartOffer]);

  if (!tabs.length) {
    return <EmptyState {...props} starting={starting} />;
  }

  function restart(tab: TabView) {
    // a running sandbox is asked about first; an exited one has no session to lose
    if (tab.state !== "running") {
      manager.restart(tab.id);
      return;
    }
    setQuestion({
      tabId: tab.id,
      whileRunning: true,
      text: restartQuestion(
        tab.config,
        Manager.folderOf(tab),
        changes(tab.staged),
        tab.info?.runtimeEntryCount ?? 0,
        tab.tracking !== undefined,
      ),
      confirm: "Restart",
      onYes: () => manager.restart(tab.id),
    });
  }

  const openSettingsFile = async (tab: TabView, scope: Scope) => {
    const directory = tab.info?.projectPath ?? tab.projectDirectory;
    if (!directory) return;
    try {
      const file = await services.settingsFile(scope, directory);
      if (!file) return;
      if (file.exists) {
        await services.openFile(file.path);
        return;
      }
      setQuestion({
        tabId: tab.id,
        text: `The ${scope} settings file ${file.path} does not exist. Create it from Hole's template?`,
        confirm: "Create",
        onYes: () => {
          void (async () => {
            const created = await services.createSettingsFile(scope, directory);
            if (created) await services.openFile(created.path);
          })().catch((e) => console.error(e));
        },
      });
    } catch (e) {
      // the code did not answer in time; nothing else to tell
      console.error(e);
    }
  };

  // a question or the information of a tab that is gone is not shown
  const shownQuestion =
    question && tabs.some((tab) => tab.id === question.tabId && (!question.whileRunning || tab.state === "running"))
      ? question
      : undefined;
  const informationTab = tabs.find((tab) => tab.id === information);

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
          title="New Sandbox or Favourite"
          onClick={props.onFavourites}
        >
          +
        </button>
      </div>
      {tabs.map((tab) => (
        <div key={tab.id} class="tab-body" hidden={tab.id !== selected}>
          <Header
            tab={tab}
            now={Date.now()}
            actions={{
              restart,
              close: (t) => manager.close(t.id),
              toggleDocker: (t) => manager.toggleDocker(t.id),
              toggleUnrestricted: (t) => manager.toggleUnrestricted(t.id),
              showInformation: (t) => setInformation(t.id),
              openSettingsFile: (t, scope) => void openSettingsFile(t, scope),
              network: props.onNetwork,
              libraries: props.onLibraries,
            }}
          />
          <div
            class="terminal"
            ref={(element) => {
              if (element && tab.id === selected) terminals.attach(tab.id, element);
            }}
          />
        </div>
      ))}
      {shownQuestion && (
        <Dialog>
          <p>{shownQuestion.text}</p>
          <div class="buttons">
            <button type="button" onClick={() => setQuestion(undefined)}>
              Cancel
            </button>
            <button
              type="button"
              class="primary"
              autoFocus
              onClick={() => {
                setQuestion(undefined);
                shownQuestion.onYes();
              }}
            >
              {shownQuestion.confirm}
            </button>
          </div>
        </Dialog>
      )}
      {informationTab && (
        <Information
          instanceId={informationTab.instanceId}
          copy={services.copy}
          onClose={() => setInformation(undefined)}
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

function Information(props: { instanceId: string; copy(text: string): Promise<boolean>; onClose(): void }) {
  const [status, setStatus] = useState("");
  return (
    <Dialog>
      <p class="dialog-title">Sandbox Information</p>
      <p>
        Instance ID:{" "}
        <input class="instance-id" readOnly value={props.instanceId} onFocus={(e) => e.currentTarget.select()} />
      </p>
      {status && <p class="hint">{status}</p>}
      <div class="buttons">
        <button
          type="button"
          onClick={async () => setStatus((await props.copy(props.instanceId)) ? "Copied." : "Copying is not permitted.")}
        >
          Copy
        </button>
        <button type="button" class="primary" autoFocus onClick={props.onClose}>
          Close
        </button>
      </div>
    </Dialog>
  );
}

/** Why Hole cannot start, undefined when it can or was not probed yet. */
function cannotStart(capability?: HoleCapability): string | undefined {
  return capability && (capability.status === "unsupported" || capability.status === "notFound")
    ? capability.message
    : undefined;
}

function EmptyState(props: AppProps & { starting: boolean }) {
  const reason = cannotStart(props.capability);
  const line = (l: EmptyStateLine, index: number) => {
    switch (l.kind) {
      case "title":
        return <p key={index}>{l.text}</p>;
      case "newSandbox":
        return (
          <p key={index}>
            <button type="button" class="link" disabled={props.starting} onClick={props.onNewSandbox}>
              {l.text}
            </button>
          </p>
        );
      case "hint":
        return (
          <p key={index} class="hint">
            {l.text}
          </p>
        );
      case "gap":
        return <p key={index}>&nbsp;</p>;
      case "header":
        return (
          <p key={index} class="hint">
            {l.text}
          </p>
        );
      case "favourite":
        return (
          <p key={index} class="favourite">
            <button
              type="button"
              class="link"
              disabled={props.starting}
              // Shift must still be held when the button is released
              onClick={(e) => props.onFavourite(l.favourite, e.shiftKey ? "debug" : "agent")}
            >
              {l.text}
            </button>{" "}
            <span class="hint">{l.secondary}</span>
          </p>
        );
      case "disabledFavourite":
        return (
          <p key={index} class="hint">
            {l.text} {l.secondary}
          </p>
        );
      case "capability":
        return (
          <p key={index} class="notice">
            {l.text}
          </p>
        );
      case "moreAndEdit":
        return (
          <p key={index}>
            <button type="button" class="link" onClick={props.onFavourites}>
              More…
            </button>{" "}
            <button type="button" class="link" onClick={props.onEditFavourites}>
              {l.text}
            </button>
          </p>
        );
      case "editFavourites":
        return (
          <p key={index}>
            <button type="button" class="link" onClick={props.onEditFavourites}>
              {l.text}
            </button>
          </p>
        );
    }
  };
  return <div class="empty">{emptyState(props.favourites, reason).map(line)}</div>;
}

function Dialog({ children }: { children: ComponentChildren }) {
  return (
    <div class="overlay" role="dialog" aria-modal="true">
      <div class="dialog">{children}</div>
    </div>
  );
}
