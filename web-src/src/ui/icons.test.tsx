import { render } from "preact";
import { describe, expect, it } from "vitest";
import { Icon, type IconName } from "./icons";

describe("Icon", () => {
  it("draws every icon in the colour of its button, without the light fill of two-tone icons", () => {
    const names: IconName[] = ["add", "close", "copy", "edit", "refresh", "remove", "settings", "folder", "library", "restart", "info", "web", "up", "down", "matchCase", "exactWords", "regex"];
    for (const name of names) {
      const root = document.createElement("div");
      render(<Icon name={name} />, root);
      const svg = root.querySelector("svg.icon")!;
      expect(svg, name).not.toBeNull();
      expect(svg.getAttribute("aria-hidden")).toBe("true");
      expect(root.innerHTML, name).not.toMatch(/#[0-9a-f]{6}/i);
      expect(root.innerHTML, name).toContain("currentColor");
    }
  });
});
