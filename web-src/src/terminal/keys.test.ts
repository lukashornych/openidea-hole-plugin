import { describe, expect, it } from "vitest";
import { type KeyLike, terminalKey } from "./keys";

const key = (k: string, mods: Partial<KeyLike> = {}): KeyLike => ({
  key: k,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  isComposing: false,
  ...mods,
});
const pass = { kind: "pass" };
const send = (data: string) => ({ kind: "send", data });

describe("terminal keys", () => {
  it("sends Esc + Return for Shift+Enter on every OS, so it inserts a newline in the agent's prompt", () => {
    for (const mac of [true, false]) {
      expect(terminalKey(key("Enter", { shiftKey: true }), mac)).toEqual(send("\x1b\r"));
      expect(terminalKey(key("Enter"), mac)).toEqual(pass);
      // ⌥↵ stays xterm.js's own Esc + Return
      expect(terminalKey(key("Enter", { altKey: true }), mac)).toEqual(pass);
      expect(terminalKey(key("Enter", { shiftKey: true, ctrlKey: true }), mac)).toEqual(pass);
      expect(terminalKey(key("Enter", { shiftKey: true, metaKey: true }), mac)).toEqual(pass);
    }
  });

  it("opens the find bar for ⌘F on macOS only", () => {
    expect(terminalKey(key("f", { metaKey: true }), true)).toEqual({ kind: "find" });
    expect(terminalKey(key("F", { metaKey: true }), true)).toEqual({ kind: "find" });
    expect(terminalKey(key("f", { metaKey: true, shiftKey: true }), true)).toEqual(pass);
    expect(terminalKey(key("f", { ctrlKey: true }), false)).toEqual(pass);
    expect(terminalKey(key("f", { metaKey: true }), false)).toEqual(pass);
  });

  it("sends Ctrl+A / Ctrl+E / Ctrl+U for ⌘← / ⌘→ / ⌘⌫ on macOS", () => {
    expect(terminalKey(key("ArrowLeft", { metaKey: true }), true)).toEqual(send("\x01"));
    expect(terminalKey(key("ArrowRight", { metaKey: true }), true)).toEqual(send("\x05"));
    expect(terminalKey(key("Backspace", { metaKey: true }), true)).toEqual(send("\x15"));
    // the selection keeps ⇧⌘←
    expect(terminalKey(key("ArrowLeft", { metaKey: true, shiftKey: true }), true)).toEqual(pass);
    expect(terminalKey(key("ArrowLeft", { metaKey: true }), false)).toEqual(pass);
  });

  it("sends readline's word keys for ⌥← / ⌥→ / ⌥⌫ on macOS", () => {
    expect(terminalKey(key("ArrowLeft", { altKey: true }), true)).toEqual(send("\x1bb"));
    expect(terminalKey(key("ArrowRight", { altKey: true }), true)).toEqual(send("\x1bf"));
    expect(terminalKey(key("Backspace", { altKey: true }), true)).toEqual(send("\x17"));
    expect(terminalKey(key("ArrowLeft", { altKey: true, shiftKey: true }), true)).toEqual(pass);
    expect(terminalKey(key("ArrowLeft", { altKey: true }), false)).toEqual(pass);
    expect(terminalKey(key("ArrowLeft", { altKey: true, metaKey: true }), true)).toEqual(pass);
  });

  it("leaves other keys and IME composition to xterm.js", () => {
    expect(terminalKey(key("a"), true)).toEqual(pass);
    expect(terminalKey(key("ArrowLeft"), true)).toEqual(pass);
    expect(terminalKey(key("c", { metaKey: true }), true)).toEqual(pass);
    expect(terminalKey(key("Enter", { shiftKey: true, isComposing: true }), true)).toEqual(pass);
  });
});
