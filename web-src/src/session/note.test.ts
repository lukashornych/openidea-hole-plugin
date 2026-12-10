import { describe, expect, it } from "vitest";
import { tabView } from "./testing";
import {
  bracketedNote,
  cleanText,
  noteDialogState,
  noteMessage,
  noteTargets,
  preselect,
  referenceText,
  referencesText,
  runningAgentTabs,
} from "./note";

const reference = { file: "/home/user/demo/src/main.rs", firstLine: 12, lastLine: 18 };

describe("note text", () => {
  it("makes the reference relative to the project directory", () => {
    expect(referenceText(reference, "/home/user/demo")).toBe("@src/main.rs:12-18");
    expect(referenceText(reference, "/home/user/demo/")).toBe("@src/main.rs:12-18");
    expect(referenceText({ ...reference, lastLine: 12 }, "/home/user/demo")).toBe("@src/main.rs:12");
    expect(referenceText(reference, "/home/user/dem")).toBe("@/home/user/demo/src/main.rs:12-18");
    expect(referenceText(reference, null)).toBe("@/home/user/demo/src/main.rs:12-18");
    expect(referenceText(reference, "/")).toBe("@home/user/demo/src/main.rs:12-18");
  });

  it("names files and folders without lines, one per line", () => {
    const files = [{ file: "/home/user/demo/src/main.rs" }, { file: "/home/user/demo/docs/" }, { file: "/home/user/demo/" }];
    expect(referencesText(files, "/home/user/demo")).toBe("@src/main.rs\n@docs/\n@./");
    expect(referencesText(files, null)).toBe("@/home/user/demo/src/main.rs\n@/home/user/demo/docs/\n@/home/user/demo/");
    expect(referencesText([reference], "/home/user/demo")).toBe("@src/main.rs:12-18");
    expect(noteMessage(referencesText(files.slice(0, 2), "/home/user/demo"), "Review")).toBe("@src/main.rs\n@docs/\nReview");
  });

  it("puts the note under the reference", () => {
    expect(noteMessage("a.rs:3", "Why?\r\nReally?\n\n")).toBe("a.rs:3\nWhy?\nReally?");
    expect(noteMessage("a.rs:3", "  \n")).toBe("a.rs:3");
    expect(bracketedNote("x")).toBe("\u001b[200~x\u001b[201~");
  });

  it("strips the characters that could end the paste", () => {
    const evil = "fine\u001b[201~\u0003rm -rf\u0007\tok\u009b";
    expect(cleanText(evil)).toBe("fine[201~rm -rf\tok");
    const message = noteMessage(referenceText({ ...reference, file: "/x/a\u001b[201~b\nc.rs" }, null), evil);
    expect(message).not.toMatch(/\u001b/);
    expect(message.startsWith("@/x/a[201~bc.rs:12-18\n")).toBe(true);
  });
});

describe("note targets", () => {
  const views = [
    tabView("1", "aaaaaa", { mode: "debug" }),
    tabView("2", "bbbbbb", { state: "starting" }),
    tabView("3", "cccccc", { agentTitle: "Fix the build" }),
    tabView("4", "dddddd"),
    tabView("5", "eeeeee", { state: "exited" }),
  ];

  it("offers only running agents", () => {
    expect(runningAgentTabs(views).map((t) => t.id)).toEqual(["3", "4"]);
    expect(runningAgentTabs(views.slice(0, 2))).toEqual([]);
    expect(noteTargets(views)).toEqual([
      { instanceId: "cccccc", label: "claude · Fix the build · cccccc — demo", projectDirectory: "/home/user/demo" },
      { instanceId: "dddddd", label: "claude · dddddd — demo", projectDirectory: "/home/user/demo" },
    ]);
  });

  it("preselects the selected tab when it can take the note", () => {
    expect(preselect(views, "4")).toBe("dddddd");
    expect(preselect(views, "1")).toBe("cccccc");
    expect(preselect(views, undefined)).toBe("cccccc");
    expect(preselect([], undefined)).toBeUndefined();
  });

  it("reads the dialog state leniently", () => {
    const references = [reference, { file: "/home/user/demo/docs/" }];
    const state = { origin: "tw1", references, targets: [{ instanceId: "cccccc", label: "x" }, 3], selected: "cccccc" };
    expect(noteDialogState(state)).toEqual({
      origin: "tw1",
      references,
      targets: [{ instanceId: "cccccc", label: "x", projectDirectory: null }],
      selected: "cccccc",
    });
    expect(noteDialogState(null)).toBeUndefined();
    expect(noteDialogState({ origin: "tw1", references: [{}], targets: [] })).toBeUndefined();
    expect(noteDialogState({ origin: "tw1", references: [], targets: [] })).toBeUndefined();
    expect(noteDialogState({ origin: "tw1", references: [{ file: "/a", firstLine: 3 }], targets: [] })).toBeUndefined();
  });
});
