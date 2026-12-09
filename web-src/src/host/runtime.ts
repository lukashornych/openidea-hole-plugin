/** Wires the tool window page: the channel to the IDE, the PTY client, the poller and the session manager. */
import type { CheckoutReply, HoleCapability, InstanceInfo, ListReply, PrepareStartReply, ProbeReply } from "../protocol";
import { SessionManager, type StartServices, type Terminals } from "../session/manager";
import { projectFolder } from "../session/presentation";
import { SessionChooser, type TrackingUi } from "../session/tracking";
import { MetadataPoller } from "../session/poller";
import { listPtyEnvironment } from "../terminal/ptyEnvironment";
import { PtyClient } from "../terminal/ptyClient";
import { Channel, type IdeBridge } from "./channel";
import { PluginClient } from "./client";

export interface Runtime {
  channel: Channel;
  client: PluginClient;
  manager: SessionManager;
  /** Asks the code for Hole's capability; undefined when the code did not answer. */
  probe(): Promise<HoleCapability | undefined>;
}

export function createRuntime(bridge: IdeBridge, terminals: Terminals, trackingUi?: TrackingUi): Runtime {
  const channel = new Channel(bridge);
  const client = new PluginClient(channel);
  const chooser = trackingUi
    ? new SessionChooser(
        {
          sessionOffer: (config, mode, open) => client.sessionOffer(config, mode, open),
          setConsent: (agent, track) => client.setConsent(agent, track),
        },
        trackingUi,
      )
    : undefined;
  let rootFolder: string | undefined;
  /** The folder a start's popup names: the typed path's, the IDE project's for `.`. */
  const folderOf = async (projectPath: string) => {
    const typed = projectPath.trim();
    if (typed && typed !== ".") return projectFolder(typed);
    rootFolder ??= await client
      .projectRoot()
      .then((root) => (root ? projectFolder(root) : undefined))
      .catch(() => undefined);
    return rootFolder ?? "the project";
  };
  const pty = new PtyClient(channel);
  const poller = new MetadataPoller(async () => {
    const reply = await channel.request<ListReply>({ type: "list" });
    if (!reply.ok) throw new Error(reply.error);
    return reply.instances as InstanceInfo[];
  });
  // the IDE's own environment, which every PTY of this page gets, does not change while the IDE runs; a failed
  // listing (no grant, the IDE ended the PTY) is tried again at the next start
  let inheritedEnv: Promise<string[] | null> | undefined;
  // after the IDE refused them once (e.g. a project environment that removes an IDE variable), never again
  let shellEnvOff = false;
  let printenvRefusalTold = false;
  const printenvRefused = (message: string) => {
    if (printenvRefusalTold) return;
    printenvRefusalTold = true;
    client.notify(
      "warning",
      "Hole sandboxes start without your shell variables",
      `The plugin cannot run printenv (${message}), so variables from your shell profile (e.g. a $PROJECT_PATH in Hole's settings) are missing in the sandboxes. Allow "Run printenv" in Settings › Plugins › Hole › Permissions, or run File › Reload Environment.`,
    );
  };
  const services: StartServices = {
    async prepare(config, mode, restart, tracking) {
      try {
        let names: string[] | undefined;
        if (!shellEnvOff) {
          inheritedEnv ??= listPtyEnvironment(pty, printenvRefused);
          const listing = inheritedEnv;
          names = (await listing) ?? undefined;
          if (!names && inheritedEnv === listing) inheritedEnv = undefined;
        }
        const reply = await channel.request<PrepareStartReply>({
          type: "prepareStart",
          config,
          mode,
          restart,
          tracking,
          inheritedEnv: names,
        });
        // a refusal has been shown to the user by the code
        return reply.ok ? reply : null;
      } catch (e) {
        console.error(e);
        return null;
      }
    },
    notify: (level, title, body) => client.notify(level, title, body),
    shellEnvRefused: () => {
      shellEnvOff = true;
    },
    cleanup: (instanceId, agent) => client.cleanupFolders(instanceId, agent),
    chooseSession: chooser
      ? async (config, mode, open) => chooser.choose(config, mode, open, await folderOf(config.projectPath))
      : undefined,
    async checkout(directory) {
      const reply = await channel.request<CheckoutReply>({ type: "checkout", directory });
      return reply.ok ? reply.checkout : "none";
    },
  };
  const manager = new SessionManager(services, pty, poller, terminals);
  return {
    channel,
    client,
    manager,
    async probe() {
      try {
        const reply = await channel.request<ProbeReply>({ type: "probe" });
        return reply.ok ? reply.capability : undefined;
      } catch {
        return undefined;
      }
    },
  };
}
