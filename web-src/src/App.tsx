/** The Hole tool window: the tab strip, the selected tab's header and terminal, or the empty state. */
import { type ComponentChildren, Fragment, type JSX } from "preact";
import { useEffect, useMemo, useReducer, useRef, useState } from "preact/hooks";
import { type EmptyStateLine, type Favourite, type Favourites, emptyState } from "./favourites/model";
import type { HoleCapability, Scope, SettingsFile, StartMode } from "./protocol";
import { type SessionManager, type TabView, SessionManager as Manager } from "./session/manager";
import { type Edge, type Node, Panes, paneOf } from "./session/panes";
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
  const panes = useMemo(() => new Panes(), [manager]);
  panes.sync(
    tabs.map((tab) => tab.id),
    selected,
    starting,
  );
  const [layout, relayout] = useReducer((n: number, _: void) => n + 1, 0);
  const [menu, setMenu] = useState<{ tabId: string; x: number; y: number }>();
  const [dragged, setDragging] = useState<string>();
  // a tab that ended while it was dragged is no longer dragged (its node, and with it `dragend`, is gone)
  const dragging = dragged && tabs.some((tab) => tab.id === dragged) ? dragged : undefined;
  const [dropTarget, setDropTarget] = useState<DropTarget>();

  // after the render that showed the tab's terminal; a changed layout re-creates the pane elements, which takes
  // the focus out of the terminal
  useEffect(() => {
    if (selected) terminals.focus(selected);
  }, [selected, terminals, layout]);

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

  const tabOf = (id: string) => tabs.find((tab) => tab.id === id);
  const endDrag = () => {
    setDragging(undefined);
    setDropTarget(undefined);
  };
  /** A drop: the layout changes and the dropped tab is the selected one (and so the one its pane shows). */
  const dropOn = (tabId: string, target: DropTarget | undefined) => {
    endDrag();
    if (!target || !tabs.some((tab) => tab.id === tabId)) return;
    if (target.index !== undefined) panes.moveTo(tabId, target.pane, target.index);
    else if (target.edge) panes.moveToEdge(tabId, target.pane, target.edge);
    // dropped inside its own pane away from the edges: nothing moves
    else if (paneOf(panes.root, tabId)?.id !== target.pane) panes.moveTo(tabId, target.pane, Number.MAX_SAFE_INTEGER);
    else return;
    manager.select(tabId);
    relayout();
  };
  /**
   * A tab pressed with the main button: past a few pixels of movement it is dragged. Pointer events, not HTML drag
   * and drop: in the IDE's web view an HTML drag can be picked up, but nothing accepts its drop.
   */
  const press = (tabId: string, x0: number, y0: number) => {
    let active = false;
    let target: DropTarget | undefined;
    const move = (e: PointerEvent) => {
      if (!active) {
        if (Math.hypot(e.clientX - x0, e.clientY - y0) < DRAG_THRESHOLD) return;
        active = true;
        setDragging(tabId);
      }
      target = dropTargetAt(e.clientX, e.clientY);
      setDropTarget(target);
    };
    const finish = (commit: boolean) => {
      document.removeEventListener("pointermove", move);
      document.removeEventListener("pointerup", up);
      document.removeEventListener("keydown", key, true);
      window.removeEventListener("blur", cancel);
      if (!active) return;
      if (commit) dropOn(tabId, target);
      else endDrag();
    };
    const up = () => finish(true);
    const cancel = () => finish(false);
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      // the terminal would send the Escape to the agent
      e.preventDefault();
      e.stopPropagation();
      finish(false);
    };
    document.addEventListener("pointermove", move);
    document.addEventListener("pointerup", up);
    document.addEventListener("keydown", key, true);
    window.addEventListener("blur", cancel);
  };

  /** A split, or a pane: its tab strip with its own `+`, and the body of the tab it shows. */
  // called as a function, not a component: a component defined in here would remount every render
  function paneTree(node: Node, corner: boolean): JSX.Element {
    if (node.kind === "split") {
      return (
        <div class={`split ${node.direction}`}>
          {node.children.map((child, i) => (
            <Fragment key={child.id}>
              {i > 0 && (
                <div
                  class="divider"
                  onMouseDown={(e) => {
                    e.preventDefault();
                    const container = e.currentTarget.parentElement!;
                    const size = node.direction === "row" ? container.clientWidth : container.clientHeight;
                    let last = node.direction === "row" ? e.clientX : e.clientY;
                    const move = (m: MouseEvent) => {
                      // the button was released outside the window
                      if (m.buttons === 0) {
                        up();
                        return;
                      }
                      const at = node.direction === "row" ? m.clientX : m.clientY;
                      if (size > 0) panes.resize(node.id, i - 1, (at - last) / size);
                      last = at;
                      relayout();
                    };
                    const up = () => {
                      document.removeEventListener("mousemove", move);
                      document.removeEventListener("mouseup", up);
                    };
                    document.addEventListener("mousemove", move);
                    document.addEventListener("mouseup", up);
                  }}
                />
              )}
              <div class="split-child" style={{ flexGrow: node.sizes[i] }}>
                {/* the IDE draws its buttons in the top right corner of the tool window */}
                {paneTree(child, corner && (node.direction === "row" ? i === node.children.length - 1 : i === 0))}
              </div>
            </Fragment>
          ))}
        </div>
      );
    }
    const pane = node;
    const strip = (
      <div
        class={`tabs${corner ? " corner" : ""}`}
        role="tablist"
      >
        {pane.tabs.map((id, index) => {
          const tab = tabOf(id);
          if (!tab) return null;
          return (
            <TabButton
              key={id}
              tab={tab}
              selected={id === pane.shown}
              focused={id === selected}
              onSelect={() => {
                panes.userSelected();
                manager.select(id);
              }}
              onClose={() => manager.close(id)}
              onMenu={(x, y) => setMenu({ tabId: id, x, y })}
              index={index}
              dragged={id === dragging}
              dropTarget={dragging !== undefined && dropTarget?.pane === pane.id && dropTarget.index === index}
              onPress={(x, y) => press(id, x, y)}
            />
          );
        })}
        <button
          type="button"
          class="tab-action"
          disabled={starting}
          title="New Sandbox or Favourite"
          onClick={() => {
            panes.startIn(pane.id);
            props.onFavourites();
          }}
        >
          +
        </button>
      </div>
    );
    return (
      <div class="pane" key={pane.id} data-pane={pane.id}>
        {strip}
        <div class="pane-body">
          {pane.tabs.map((id) => {
            const tab = tabOf(id);
            if (!tab) return null;
            return (
              <div key={id} class="tab-body" hidden={id !== pane.shown}>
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
                    if (element && id === pane.shown) terminals.attach(id, element);
                  }}
                />
              </div>
            );
          })}
          {dragging && dropTarget?.pane === pane.id && dropTarget.index === undefined && (
            // the edge the tab would split, or the whole pane it would join; it takes no pointer events
            <div class={`drop-zone ${dropTarget.edge ?? "center"}`} />
          )}
        </div>
      </div>
    );
  }

  const menuTab = menu && tabOf(menu.tabId);

  return (
    <div class="window">
      {paneTree(panes.root, true)}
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
      {menu && menuTab && (
        <TabMenu
          x={menu.x}
          y={menu.y}
          onClose={() => setMenu(undefined)}
          items={[
            {
              label: "Split Right",
              enabled: panes.canSplit(menu.tabId),
              run: () => panes.split(menu.tabId, "row"),
            },
            {
              label: "Split Down",
              enabled: panes.canSplit(menu.tabId),
              run: () => panes.split(menu.tabId, "column"),
            },
            { label: "Unsplit", enabled: panes.canUnsplit(), run: () => panes.unsplit(menu.tabId) },
            { label: "Close", enabled: true, run: () => manager.close(menu.tabId) },
          ]}
          onRun={(run) => {
            setMenu(undefined);
            run();
            relayout();
          }}
        />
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

/** How far a pressed tab moves before it is dragged. */
const DRAG_THRESHOLD = 5;

/** Where a dragged tab would land: at `index` of a pane's strip, at an edge of a pane, or into a pane. */
interface DropTarget {
  pane: string;
  index?: number;
  edge?: Edge;
}

/** The drop target under the pointer: a tab or the strip of a pane, else the edge (outer 30 %) or the middle of a pane. */
export function dropTargetAt(x: number, y: number): DropTarget | undefined {
  const element = document.elementFromPoint(x, y);
  const paneElement = element?.closest<HTMLElement>("[data-pane]");
  if (!element || !paneElement) return undefined;
  const pane = paneElement.dataset.pane!;
  const tab = element.closest<HTMLElement>("[data-tab-index]");
  if (tab) return { pane, index: Number(tab.dataset.tabIndex) };
  if (element.closest(".tabs")) return { pane, index: Number.MAX_SAFE_INTEGER };
  const body = paneElement.querySelector(".pane-body")?.getBoundingClientRect();
  return { pane, edge: body ? edgeAt(x, y, body) : undefined };
}

export function edgeAt(clientX: number, clientY: number, box: { left: number; top: number; width: number; height: number }): Edge | undefined {
  const x = (clientX - box.left) / box.width;
  const y = (clientY - box.top) / box.height;
  const near = Math.min(x, 1 - x, y, 1 - y);
  if (!(near <= 0.3)) return undefined;
  if (near === x) return "left";
  if (near === 1 - x) return "right";
  return near === y ? "top" : "bottom";
}

interface TabButtonProps {
  tab: TabView;
  /** The tab its pane shows. */
  selected: boolean;
  /** The selected tab of the tool window. */
  focused?: boolean;
  onSelect(): void;
  onClose(): void;
  onMenu?(x: number, y: number): void;
  /** Its place in its pane's strip, for the drop target under the pointer. */
  index?: number;
  dragged?: boolean;
  /** A dragged tab would take its place. */
  dropTarget?: boolean;
  /** Pressed with the main button: it may become a drag. */
  onPress?(x: number, y: number): void;
}

function TabButton(props: TabButtonProps) {
  const { tab } = props;
  return (
    <div
      class={`tab${props.selected ? " selected" : ""}${props.focused ? " focused" : ""}${props.dragged ? " dragged" : ""}${props.dropTarget ? " drop-target" : ""}`}
      role="tab"
      aria-selected={props.selected}
      data-tab-index={props.index}
      onPointerDown={(e) => {
        if (e.button === 0 && !(e.target as Element).closest(".tab-close")) props.onPress?.(e.clientX, e.clientY);
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        props.onMenu?.(e.clientX, e.clientY);
      }}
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

interface MenuItem {
  label: string;
  enabled: boolean;
  run(): void;
}

/** The context menu of a tab, at the mouse pointer; Escape or a click elsewhere closes it. */
function TabMenu(props: { x: number; y: number; items: MenuItem[]; onClose(): void; onRun(run: () => void): void }) {
  const box = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState({ x: props.x, y: props.y });
  useEffect(() => {
    // kept inside the tool window, which may be short
    const element = box.current;
    if (element) {
      setAt({
        x: Math.max(0, Math.min(props.x, window.innerWidth - element.offsetWidth)),
        y: Math.max(0, Math.min(props.y, window.innerHeight - element.offsetHeight)),
      });
    }
    const close = (e: Event) => {
      if (e instanceof KeyboardEvent) {
        if (e.key !== "Escape") return;
        // the terminal would send the Escape to the agent
        e.preventDefault();
        e.stopPropagation();
      }
      props.onClose();
    };
    document.addEventListener("keydown", close, true);
    document.addEventListener("mousedown", close);
    window.addEventListener("blur", close);
    return () => {
      document.removeEventListener("keydown", close, true);
      document.removeEventListener("mousedown", close);
      window.removeEventListener("blur", close);
    };
  }, []);
  return (
    <div ref={box} class="menu tab-menu" role="menu" style={{ left: `${at.x}px`, top: `${at.y}px` }}>
      {props.items.map((item) => (
        <button
          key={item.label}
          type="button"
          role="menuitem"
          disabled={!item.enabled}
          // before the document's mousedown closes the menu
          onMouseDown={(e) => {
            e.stopPropagation();
            if (e.button === 0 && item.enabled) props.onRun(item.run);
          }}
        >
          {item.label}
        </button>
      ))}
    </div>
  );
}

function Dialog({ children }: { children: ComponentChildren }) {
  return (
    <div class="overlay" role="dialog" aria-modal="true">
      <div class="dialog">{children}</div>
    </div>
  );
}
