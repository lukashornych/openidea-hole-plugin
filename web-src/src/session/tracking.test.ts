import { describe, expect, it } from "vitest";
import { type SessionOfferReply, type SessionSummary, defaultConfig } from "../protocol";
import { type Choice, SessionChooser, type SessionPopup, type SessionRow, oneLine, relativeTime, sessionRows } from "./tracking";
import { deferred } from "./testing";

const ID = "6f1c2d3e-4a5b-4c6d-8e7f-001122334455";
const NOW = new Date(2026, 11, 8, 12, 0, 0);

function summary(overrides: Partial<SessionSummary> = {}): SessionSummary {
  return {
    id: ID,
    title: null,
    firstPrompt: "Fix the\n cart   total",
    gitBranch: "main",
    lastActivity: NOW.getTime() / 1000 - 300,
    ...overrides,
  };
}

describe("session rows", () => {
  it("show the title or the prompt on one line, the branch, the time and the marking", () => {
    expect(sessionRows([summary()], [], NOW)[0]).toMatchObject({ title: "Fix the cart total", details: "main · 5 min ago" });
    const titled = sessionRows([summary({ title: "Cart", gitBranch: null })], [ID], NOW)[0];
    expect(titled).toMatchObject({ title: "Cart", details: "5 min ago · (open in another tab)" });
    expect(titled.searchText).toContain("cart total");
    expect(oneLine("x".repeat(200))).toHaveLength(120);
    expect(oneLine("x".repeat(200)).endsWith("…")).toBe(true);
  });

  it("tell the relative time in the local zone", () => {
    const at = (d: number, h: number, m = 0) => new Date(2026, 11, d, h, m);
    expect(relativeTime(at(8, 11, 59, ), NOW)).toBe("1 min ago");
    expect(relativeTime(new Date(NOW.getTime() - 30_000), NOW)).toBe("just now");
    expect(relativeTime(at(8, 9), NOW)).toBe("3 h ago");
    expect(relativeTime(at(7, 23), NOW)).toBe("yesterday");
    expect(relativeTime(at(4, 12), NOW)).toBe("4 days ago");
    expect(relativeTime(at(1, 12), NOW)).toBe("1 Dec 2026");
  });
});

class FakeUi {
  popups: { title: string; rows?: SessionRow[]; offered?: SessionRow[]; dismissed: boolean; choose(c: Choice): void }[] = [];
  consents: string[] = [];
  consentAnswer: "track" | "notNow" | "cancel" = "track";
  olderHole = 0;

  openSessions(title: string, rows?: SessionRow[]): SessionPopup {
    const answer = deferred<Choice>();
    const popup = { title, rows, offered: undefined as SessionRow[] | undefined, dismissed: false, choose: answer.resolve };
    this.popups.push(popup);
    return {
      answer: answer.promise,
      offer: (offered) => {
        popup.offered = offered;
      },
      dismiss: () => {
        popup.dismissed = true;
      },
    };
  }
  askConsent(question: string): Promise<"track" | "notNow" | "cancel"> {
    this.consents.push(question);
    return Promise.resolve(this.consentAnswer);
  }
  showOlderHole(): void {
    this.olderHole++;
  }
}

function chooser(replies: SessionOfferReply[]) {
  const ui = new FakeUi();
  const consents: [string, boolean][] = [];
  const offers: number[] = [];
  const c = new SessionChooser(
    {
      sessionOffer: () => {
        offers.push(1);
        return Promise.resolve(replies.shift()!);
      },
      setConsent: (agent, track) => consents.push([agent, track]),
    },
    ui,
    () => NOW,
  );
  return { c, ui, consents, offers };
}

const claude = defaultConfig();
const offer = (sessions: SessionSummary[]): SessionOfferReply => ({ state: "offer", agent: "claude", sessions, openElsewhere: [] });

describe("SessionChooser", () => {
  it("asks nothing for other agents and debug shells", async () => {
    const { c, offers } = chooser([]);
    expect(await c.choose({ ...claude, agent: "gemini" }, "agent", [], "demo")).toBeUndefined();
    expect(await c.choose(claude, "debug", [], "demo")).toBeUndefined();
    expect(offers).toEqual([]);
  });

  it("asks the consent, stores it and then offers the sessions when there are some", async () => {
    const { c, ui, consents } = chooser([
      { state: "consent", agent: "claude", question: "Track Claude Code sessions in Hole sandboxes?", reason: "r" },
      offer([summary()]),
    ]);
    const chosen = c.choose(claude, "agent", [], "demo");
    await new Promise((r) => setTimeout(r));
    expect(ui.popups[0].title).toBe("Start 'claude' in 'demo'");
    ui.popups[0].choose({ kind: "resume", sessionId: ID });
    expect(await chosen).toEqual({ policy: "resume", sessionId: ID });
    expect(consents).toEqual([["claude", true]]);
  });

  it("starts untracked after Not Now, and stores nothing when the question is closed", async () => {
    const declined = chooser([{ state: "consent", agent: "codex", question: "q", reason: "r" }]);
    declined.ui.consentAnswer = "notNow";
    expect(await declined.c.choose({ ...claude, agent: "codex" }, "agent", [], "demo")).toBeUndefined();
    expect(declined.consents).toEqual([["codex", false]]);

    const closed = chooser([{ state: "consent", agent: "codex", question: "q", reason: "r" }]);
    closed.ui.consentAnswer = "cancel";
    expect(await closed.c.choose({ ...claude, agent: "codex" }, "agent", [], "demo")).toBeUndefined();
    expect(closed.consents).toEqual([]);
  });

  it("opens the popup at once once sessions were offered, and New Session needs no listing", async () => {
    const { c, ui } = chooser([offer([]), offer([summary()]), offer([])]);
    // no sessions: a new one without a popup
    expect(await c.choose(claude, "agent", [], "demo")).toEqual({ policy: "new" });
    expect(ui.popups).toEqual([]);

    const loading = c.choose(claude, "agent", [], "demo");
    expect(ui.popups[0].rows).toBeUndefined();
    await new Promise((r) => setTimeout(r));
    expect(ui.popups[0].offered?.[0].id).toBe(ID);
    ui.popups[0].choose({ kind: "cancel" });
    expect(await loading).toBeNull();

    const early = c.choose(claude, "agent", [], "demo");
    ui.popups[1].choose({ kind: "new" });
    expect(await early).toEqual({ policy: "new" });
  });

  it("keeps the early popup open with nothing to offer, so Escape still starts nothing", async () => {
    const { c, ui } = chooser([offer([summary()]), { state: "off", reason: "the agent arguments contain --continue", olderHole: false }]);
    const first = c.choose(claude, "agent", [], "demo");
    await new Promise((r) => setTimeout(r));
    ui.popups[0].choose({ kind: "new" });
    await first;
    const second = c.choose(claude, "agent", [], "demo");
    await new Promise((r) => setTimeout(r));
    expect(ui.popups[1].offered).toEqual([]);
    expect(ui.popups[1].dismissed).toBe(false);
    ui.popups[1].choose({ kind: "cancel" });
    expect(await second).toBeNull();
  });

  it("tells a reason through the start, and shows the older-Hole notice once", async () => {
    const { c, ui } = chooser([
      { state: "off", reason: "the agent arguments contain --continue", olderHole: false },
      { state: "off", reason: null, olderHole: true },
      { state: "off", reason: null, olderHole: true },
    ]);
    expect(await c.choose(claude, "agent", [], "demo")).toEqual({ policy: "new" });
    expect(await c.choose(claude, "agent", [], "demo")).toBeUndefined();
    expect(await c.choose(claude, "agent", [], "demo")).toBeUndefined();
    expect(ui.olderHole).toBe(1);
  });
});
