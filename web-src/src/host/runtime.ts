/** Wires the tool window page: the channel to the IDE, the PTY client, the poller and the session manager. */
import type { CheckoutReply, HoleCapability, InstanceInfo, ListReply, PrepareStartReply, ProbeReply } from "../protocol";
import { SessionManager, type StartServices, type Terminals } from "../session/manager";
import { MetadataPoller } from "../session/poller";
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

export function createRuntime(bridge: IdeBridge, terminals: Terminals): Runtime {
  const channel = new Channel(bridge);
  const client = new PluginClient(channel);
  const pty = new PtyClient(channel);
  const poller = new MetadataPoller(async () => {
    const reply = await channel.request<ListReply>({ type: "list" });
    if (!reply.ok) throw new Error(reply.error);
    return reply.instances as InstanceInfo[];
  });
  const services: StartServices = {
    async prepare(config, mode, restart) {
      try {
        const reply = await channel.request<PrepareStartReply>({ type: "prepareStart", config, mode, restart });
        // a refusal has been shown to the user by the code
        return reply.ok ? reply : null;
      } catch (e) {
        console.error(e);
        return null;
      }
    },
    notify: (level, title, body) => client.notify(level, title, body),
    cleanup: (instanceId) => client.cleanupFolders(instanceId),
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
