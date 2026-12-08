/**
 * Polls the metadata of every subscribed sandbox with one loop: each round asks the code for one unfiltered
 * `hole list --json --no-gc` and fans the result out by instance ID. One loop instead of one per tab,
 * because every `hole list` asks the container engine.
 *
 * The interval is {@link FAST_INTERVAL_MS} while any subscribed instance has not been seen yet or is
 * starting, {@link SLOW_INTERVAL_MS} otherwise. The loop runs only while there are subscribers, never sends
 * a poll while the previous one is unanswered, and a new subscription polls at once. The polls are also what
 * keeps the plugin's code from being reclaimed while sandboxes run.
 */
import type { InstanceInfo } from "../protocol";

export const FAST_INTERVAL_MS = 1_000;
export const SLOW_INTERVAL_MS = 10_000;

/**
 * Receives the instance after every successful poll: its metadata, or undefined when Hole did not list it.
 * A failed poll delivers nothing (it tells nothing about the instance).
 */
export type InstanceListener = (info: InstanceInfo | undefined) => void;

export class MetadataPoller {
  private readonly subscriptions = new Map<string, Set<InstanceListener>>();
  private readonly lastStatus = new Map<string, InstanceInfo["status"]>();
  private timer?: ReturnType<typeof setTimeout>;
  private polling = false;
  private refreshRequested = false;

  constructor(
    private readonly list: () => Promise<InstanceInfo[]>,
    private readonly fastMs = FAST_INTERVAL_MS,
    private readonly slowMs = SLOW_INTERVAL_MS,
  ) {}

  /** Subscribes to an instance; returns the unsubscribe function. */
  subscribe(instanceId: string, listener: InstanceListener): () => void {
    let listeners = this.subscriptions.get(instanceId);
    if (!listeners) {
      listeners = new Set();
      this.subscriptions.set(instanceId, listeners);
    }
    listeners.add(listener);
    this.refreshNow();
    return () => {
      const current = this.subscriptions.get(instanceId);
      if (!current?.delete(listener) || current.size) return;
      this.subscriptions.delete(instanceId);
      this.lastStatus.delete(instanceId);
      if (!this.subscriptions.size) this.cancel();
    };
  }

  /** Polls at once (after the running poll, when there is one). */
  refreshNow(): void {
    if (!this.subscriptions.size) return;
    if (this.polling) {
      this.refreshRequested = true;
      return;
    }
    this.schedule(0);
  }

  /** The interval the next poll would be scheduled with. */
  currentInterval(): number {
    for (const id of this.subscriptions.keys()) {
      const status = this.lastStatus.get(id);
      if (status === undefined || status === "starting") return this.fastMs;
    }
    return this.slowMs;
  }

  isActive(): boolean {
    return this.subscriptions.size > 0;
  }

  private cancel(): void {
    clearTimeout(this.timer);
    this.timer = undefined;
  }

  private schedule(delay: number): void {
    this.cancel();
    this.timer = setTimeout(() => {
      this.timer = undefined;
      void this.poll();
    }, delay);
  }

  private async poll(): Promise<void> {
    if (this.polling || !this.subscriptions.size) return;
    this.polling = true;
    let instances: InstanceInfo[] | undefined;
    try {
      instances = await this.list();
    } catch {
      instances = undefined;
    }
    this.polling = false;
    if (instances) {
      const byId = new Map(instances.map((info) => [info.instanceId, info]));
      for (const [id, listeners] of [...this.subscriptions]) {
        const info = byId.get(id);
        if (info) this.lastStatus.set(id, info.status);
        for (const listener of [...listeners]) {
          // only still-subscribed listeners hear about the round
          if (!this.subscriptions.get(id)?.has(listener)) continue;
          try {
            listener(info);
          } catch (e) {
            console.error(e);
          }
        }
      }
    }
    if (!this.subscriptions.size) return;
    const refresh = this.refreshRequested;
    this.refreshRequested = false;
    if (this.timer === undefined) this.schedule(refresh ? 0 : this.currentInterval());
  }
}
