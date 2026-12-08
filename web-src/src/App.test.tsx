import { render } from "preact";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "./App";

describe("App", () => {
  afterEach(() => {
    document.body.innerHTML = "";
  });

  it("shows the tool window title", () => {
    const root = document.createElement("div");
    document.body.append(root);
    render(<App />, root);
    expect(root.textContent).toBe("Hole");
  });
});
