/**
 * The keys the page maps before xterm.js, as OpenIDEA's own terminal does: xterm.js 6.0 sends `\r` for Shift+Enter
 * (it has no kitty keyboard protocol for the program to ask for more) and nothing for ⌘← / ⌘→.
 */
export const MAC = typeof navigator !== "undefined" && navigator.platform.startsWith("Mac");

export type TerminalKey = { kind: "send"; data: string } | { kind: "find" } | { kind: "pass" };

export type KeyLike = Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey" | "isComposing">;

export function terminalKey(e: KeyLike, mac: boolean): TerminalKey {
  if (e.isComposing) return { kind: "pass" };
  const { metaKey: meta, ctrlKey: ctrl, altKey: alt, shiftKey: shift } = e;
  // Esc + Return, as ⌥↵ sends: Claude Code and Codex take it as a newline, not a submit
  if (e.key === "Enter" && shift && !meta && !ctrl && !alt) return { kind: "send", data: "\x1b\r" };
  if (!mac || shift || ctrl) return { kind: "pass" };
  if (meta && !alt) {
    if (e.key.toLowerCase() === "f") return { kind: "find" };
    // readline's start / end of line and kill to the start of the line
    if (e.key === "ArrowLeft") return { kind: "send", data: "\x01" };
    if (e.key === "ArrowRight") return { kind: "send", data: "\x05" };
    if (e.key === "Backspace") return { kind: "send", data: "\x15" };
  }
  if (alt && !meta) {
    // readline's word left / right and kill the word before
    if (e.key === "ArrowLeft") return { kind: "send", data: "\x1bb" };
    if (e.key === "ArrowRight") return { kind: "send", data: "\x1bf" };
    if (e.key === "Backspace") return { kind: "send", data: "\x17" };
  }
  return { kind: "pass" };
}
