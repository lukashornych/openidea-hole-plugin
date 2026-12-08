/** Wires the tool window page: the channel to the IDE, the PTY client, the poller and the session manager. */
import type { HoleCapability, InstanceInfo, ListReply, PrepareStartReply, ProbeReply } from "../protocol";
import { SessionManager, type StartServices, type Terminals } from "../session/manager";
import { MetadataPoller } from "../session/poller";
import { PtyClient } from "../terminal/ptyClient";
import { Channel, type IdeBridge } from "./channel";

export interface Runtime {
  channel: Channel;
  manager: SessionManager;
  /** Asks the code for Hole's capability; undefined when the code did not answer. */
  probe(): Promise<HoleCapability | undefined>;
}

export function createRuntime(bridge: IdeBridge, terminals: Terminals): Runtime {
  const channel = new Channel(bridge);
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
    notify(level, title, body) {
      channel.request({ type: "notify", level, title, body }).catch((e) => console.error(e));
    },
  };
  const manager = new SessionManager(services, pty, poller, terminals);
  return {
    channel,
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
