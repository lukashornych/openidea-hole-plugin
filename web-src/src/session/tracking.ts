/**
 * Session tracking at a start: the consent question, the session popup and the notice for an older Hole. The
 * code decides what to ask (`sessionOffer`); this drives the questions in the page and answers with the
 * session the start begins in. See the specification, *Agent sessions*.
 */
import {
  type AgentKind,
  type OpenTab,
  type SandboxConfig,
  type SessionOfferReply,
  type SessionSummary,
  type StartMode,
  type TrackingRequest,
  agentSpec,
} from "../protocol";

/** The longest text shown for a title or a prompt on its one line. */
export const MAX_TEXT = 120;
export const OPEN_ELSEWHERE = "(open in another tab)";

/** One row of the session popup. */
export interface SessionRow {
  id: string;
  /** The bold text: the title, or the first prompt when there is no title. */
  title: string;
  /** The tooltip: the full first prompt. */
  prompt: string;
  /** The grey text on the right: branch · relative time · (open in another tab). */
  details: string;
  /** What the filter matches: the title and the first prompt. */
  searchText: string;
}

/** The text on one line: whitespace runs become one space, and a long text is cut. */
export function oneLine(text: string): string {
  const flat = text.trim().replace(/\s+/gu, " ");
  return flat.length <= MAX_TEXT ? flat : `${flat.slice(0, MAX_TEXT - 1).trimEnd()}…`;
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** *just now*, *5 min ago*, *3 h ago*, *yesterday*, *4 days ago*, or the date (local time). */
export function relativeTime(time: Date, now: Date): string {
  const age = now.getTime() - time.getTime();
  if (age < 60_000) return "just now";
  if (age < 3_600_000) return `${Math.floor(age / 60_000)} min ago`;
  const day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((day(now) - day(time)) / 86_400_000);
  if (days <= 0) return `${Math.floor(age / 3_600_000)} h ago`;
  if (days === 1) return "yesterday";
  if (days < 7) return `${days} days ago`;
  return `${time.getDate()} ${MONTHS[time.getMonth()]} ${time.getFullYear()}`;
}

export function sessionRows(sessions: SessionSummary[], openElsewhere: string[], now: Date): SessionRow[] {
  return sessions.map((session) => {
    const prompt = oneLine(session.firstPrompt);
    const title = session.title?.trim() ? oneLine(session.title) : prompt;
    const details = [
      session.gitBranch ?? "",
      relativeTime(new Date(session.lastActivity * 1000), now),
      openElsewhere.includes(session.id) ? OPEN_ELSEWHERE : "",
    ].filter(Boolean);
    return {
      id: session.id,
      title,
      prompt: session.firstPrompt,
      details: details.join(" · "),
      searchText: `${session.title ?? ""} ${session.firstPrompt}`.replace(/\s+/gu, " ").toLowerCase(),
    };
  });
}

/** What the user chose in the session popup. */
export type Choice = { kind: "new" } | { kind: "resume"; sessionId: string } | { kind: "cancel" };

/** The session popup while it is open. */
export interface SessionPopup {
  /** The sessions are listed: shown in place; an empty list says *No sessions found*. */
  offer(rows: SessionRow[]): void;
  /** Closes it without an answer (the start went on without it). */
  dismiss(): void;
  /** The user's choice; Escape and closing answer `cancel`. */
  readonly answer: Promise<Choice>;
}

/** The questions the page draws. */
export interface TrackingUi {
  /** Opens the session popup, loading (`rows` undefined) or with the sessions. */
  openSessions(title: string, rows?: SessionRow[]): SessionPopup;
  /** The consent question: `track`, `notNow`, or `cancel` when it was closed. */
  askConsent(question: string, reason: string): Promise<"track" | "notNow" | "cancel">;
  /** The notice for a Hole without `settings resolve`. */
  showOlderHole(): void;
}

/** What the chooser needs of the code. */
export interface TrackingServices {
  sessionOffer(config: SandboxConfig, mode: StartMode, open: OpenTab[]): Promise<SessionOfferReply>;
  setConsent(agent: AgentKind, track: boolean): void;
}

export function agentKind(config: SandboxConfig): AgentKind | undefined {
  const agent = config.agent.trim().toLowerCase();
  return agent === "claude" || agent === "codex" ? agent : undefined;
}

/**
 * Asks what a start needs before it is prepared. Answers the tracking of the start: undefined for an untracked
 * start, null when the user chose to start nothing.
 */
export class SessionChooser {
  /** Agents whose last offer listed sessions: their popup opens at once, before the sessions are listed. */
  private readonly likely = new Set<AgentKind>();
  private olderHoleShown = false;

  constructor(
    private readonly services: TrackingServices,
    private readonly ui: TrackingUi,
    private readonly now: () => Date = () => new Date(),
  ) {}

  async choose(
    config: SandboxConfig,
    mode: StartMode,
    open: OpenTab[],
    folder: string,
  ): Promise<TrackingRequest | null | undefined> {
    const agent = agentKind(config);
    if (!agent || mode === "debug") return undefined;
    const title = `Start '${agentSpec(config)}' in '${folder}'`;
    const early = this.likely.has(agent) ? this.ui.openSessions(title) : undefined;
    const offer = this.services.sessionOffer(config, mode, open).catch((e: unknown) => {
      console.error(e);
      return undefined;
    });
    if (early) {
      const raced = await Promise.race([early.answer.then((choice) => ({ choice })), offer.then((reply) => ({ reply }))]);
      if ("choice" in raced) {
        // chosen while loading: the listing goes on unseen
        return requestOf(raced.choice);
      }
      if (raced.reply?.state === "offer") {
        early.offer(sessionRows(raced.reply.sessions, raced.reply.openElsewhere, this.now()));
        return requestOf(await early.answer);
      }
      if (raced.reply?.state === "off" && raced.reply.reason) {
        // nothing to offer (no mount, conflicting arguments): the popup says so and waits; Esc starts nothing
        early.offer([]);
        this.likely.delete(agent);
        return requestOf(await early.answer);
      }
      early.dismiss();
      return this.answered(raced.reply, agent, config, mode, open, title);
    }
    return this.answered(await offer, agent, config, mode, open, title);
  }

  private async answered(
    reply: SessionOfferReply | undefined,
    agent: AgentKind,
    config: SandboxConfig,
    mode: StartMode,
    open: OpenTab[],
    title: string,
  ): Promise<TrackingRequest | null | undefined> {
    if (!reply) return undefined;
    switch (reply.state) {
      case "off":
        this.likely.delete(agent);
        if (reply.olderHole && !this.olderHoleShown) {
          this.olderHoleShown = true;
          this.ui.showOlderHole();
        }
        // the code tells the reason in the tab when the start asks to be tracked
        return reply.reason ? { policy: "new" } : undefined;
      case "consent": {
        const answer = await this.ui.askConsent(reply.question, reply.reason);
        if (answer === "cancel") return undefined;
        this.services.setConsent(agent, answer === "track");
        if (answer === "notNow") return undefined;
        let next: SessionOfferReply | undefined;
        try {
          next = await this.services.sessionOffer(config, mode, open);
        } catch (e) {
          console.error(e);
          return { policy: "new" };
        }
        if (next.state !== "offer") return { policy: "new" };
        this.likely.add(agent);
        // right after the question the popup opens only when there is something to choose
        if (!next.sessions.length) return { policy: "new" };
        const popup = this.ui.openSessions(title, sessionRows(next.sessions, next.openElsewhere, this.now()));
        return requestOf(await popup.answer);
      }
      case "offer": {
        this.likely.add(agent);
        if (!reply.sessions.length) return { policy: "new" };
        const popup = this.ui.openSessions(title, sessionRows(reply.sessions, reply.openElsewhere, this.now()));
        return requestOf(await popup.answer);
      }
    }
  }
}

function requestOf(choice: Choice): TrackingRequest | null {
  switch (choice.kind) {
    case "new":
      return { policy: "new" };
    case "resume":
      return { policy: "resume", sessionId: choice.sessionId };
    case "cancel":
      return null;
  }
}
