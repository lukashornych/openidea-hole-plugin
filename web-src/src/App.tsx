/** The Hole tool window: the tab strip, the selected tab's header and terminal, or the empty state. */
import { Fragment, type JSX } from "preact";
import { useEffect, useMemo, useReducer, useState } from "preact/hooks";
import type { Favourite, Favourites } from "./favourites/model";
import type { HoleCapability, Scope, SettingsFile, StartMode } from "./protocol";
import { type SessionManager, type TabView, SessionManager as Manager } from "./session/manager";
import { type Node, Panes, paneOf } from "./session/panes";
import { restartQuestion } from "./session/presentation";
import { changes } from "./session/staged";
import { EmptyState } from "./ui/EmptyState";
import { Header } from "./ui/Header";
import { Information } from "./ui/Information";
import { DRAG_THRESHOLD, type DropTarget, dropTargetAt } from "./ui/paneDrag";
import { QuestionBox } from "./ui/QuestionBox";
import { TabButton } from "./ui/TabButton";
import { TabMenu } from "./ui/TabMenu";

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
        <QuestionBox>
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
        </QuestionBox>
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
