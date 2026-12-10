import { describe, expect, it } from "vitest";
import { parseColor, searchDecorations } from "./searchColors";

describe("search colours", () => {
  it("parses hex and rgb() colours, and nothing else", () => {
    expect(parseColor("#fff")).toEqual([255, 255, 255]);
    expect(parseColor(" #1E1F22 ")).toEqual([30, 31, 34]);
    expect(parseColor("#1e1f2280")).toEqual([30, 31, 34]);
    expect(parseColor("rgb(53, 116, 240)")).toEqual([53, 116, 240]);
    expect(parseColor("rgba(53, 116, 240, 0.5)")).toEqual([53, 116, 240]);
    expect(parseColor("rgb(53 116 240 / 50%)")).toEqual([53, 116, 240]);
    expect(parseColor("color-mix(in srgb, red, blue)")).toBeUndefined();
    expect(parseColor("")).toBeUndefined();
    expect(parseColor("rgb(300, 0, 0)")).toBeUndefined();
  });

  it("mixes the accent and the warning into the background as #rrggbb", () => {
    const tokens: Record<string, string> = {
      "--openidea-bg": "#000000",
      "--openidea-accent": "rgb(100, 200, 0)",
      "--openidea-warning": "#ffffff",
    };
    expect(searchDecorations((name) => tokens[name] ?? "")).toEqual({
      matchBackground: "#1e3c00",
      matchOverviewRuler: "#64c800",
      activeMatchBackground: "#737373",
      activeMatchBorder: "#ffffff",
      activeMatchColorOverviewRuler: "#ffffff",
    });
  });

  it("falls back to fixed colours for missing or unparsable values", () => {
    const decorations = searchDecorations((name) => (name === "--openidea-accent" ? "var(--x)" : ""));
    for (const value of Object.values(decorations)) expect(value).toMatch(/^#[0-9a-f]{6}$/);
    expect(decorations.matchOverviewRuler).toBe("#8fa5d6");
    expect(decorations.activeMatchBorder).toBe("#c9a35f");
  });
});
