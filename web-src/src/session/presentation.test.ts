import { describe, expect, it } from "vitest";
import { defaultConfig } from "../protocol";
import { MAX_TITLE_LENGTH, cleanTitle, projectFolder, restartQuestion, tabTitle, tooltip } from "./presentation";
import { TabHistory } from "./tabHistory";

const research = { ...defaultConfig(), profile: "research" };

describe("presentation", () => {
  it("titles a tab with the agent title or the project folder", () => {
    expect(tabTitle(research, "✳ Fix EntityIndexTest", "demo-cms")).toBe("claude:research · ✳ Fix EntityIndexTest");
    expect(tabTitle(research, "", "demo-cms")).toBe("claude:research · demo-cms");
    expect(tabTitle(defaultConfig(), " \u0007 ", "demo-cms")).toBe("claude · demo-cms");
  });

  it("cleans long and control-character titles", () => {
    expect(cleanTitle("a\u001b\tb\n")).toBe("a b");
    const shortened = cleanTitle("x".repeat(200));
    expect(shortened).toHaveLength(MAX_TITLE_LENGTH);
    expect(shortened.endsWith("…")).toBe(true);
  });

  it("names the project folder and the tooltip", () => {
    expect(projectFolder("/work/demo-cms")).toBe("demo-cms");
    expect(projectFolder("/work/demo-cms/")).toBe("demo-cms");
    expect(projectFolder("/")).toBe("/");
    expect(tooltip("r8tq2c", "/work/<x>")).toBe("Instance: r8tq2c\nProject: /work/<x>");
  });

  it("asks before a restart, naming the changes and the lost runtime entries", () => {
    expect(restartQuestion(research, "demo-cms", [], 0)).toBe(
      "Restart 'claude:research' in 'demo-cms'? The agent session ends and a new sandbox starts in this tab.",
    );
    expect(restartQuestion(research, "demo-cms", ["dockerOn"], 0)).toBe(
      "Restart 'claude:research' in 'demo-cms' with Docker-in-Docker enabled? The agent session ends and a new sandbox starts in this tab.",
    );
    expect(restartQuestion(defaultConfig(), "demo-cms", ["unrestrictedOn", "dockerOff"], 0)).toBe(
      "Restart 'claude' in 'demo-cms' with unrestricted network enabled and Docker-in-Docker disabled? The agent session ends and a new sandbox starts in this tab.",
    );
    expect(restartQuestion(defaultConfig(), "my-project", ["dockerOn"], 2, true)).toBe(
      "Restart 'claude' in 'my-project' with Docker-in-Docker enabled? The sandbox restarts and the agent continues its current session when it can. 2 network entries added with 'hole modify' will be lost.",
    );
    expect(restartQuestion(defaultConfig(), "demo-cms", [], 1).endsWith(" 1 network entry added with 'hole modify' will be lost.")).toBe(true);
  });
});

describe("TabHistory", () => {
  it("gives the most recently selected other tab", () => {
    const history = new TabHistory<string>();
    history.selected("a");
    history.selected("b");
    history.selected("c");
    history.selected("a");
    expect(history.previous("a")).toBe("c");
    history.remove("c");
    expect(history.previous("a")).toBe("b");
    expect(history.asList()).toEqual(["b", "a"]);
    history.remove("b");
    expect(history.previous("a")).toBeUndefined();
  });
});
