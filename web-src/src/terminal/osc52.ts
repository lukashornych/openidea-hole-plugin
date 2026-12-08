/**
 * OSC 52 (`ESC ] 52 ; <targets> ; <base64> BEL`): a program in the sandbox writes the host clipboard. xterm.js
 * parses the sequence and hands the handler its data (`<targets>;<base64>`); this decides what to copy.
 *
 * - a query (`?`) is ignored and gets no answer: the sandbox never reads the host clipboard;
 * - the targets are not distinguished: every write goes to the system clipboard;
 * - an invalid payload (not base64, not UTF-8, empty) is ignored; an empty one does not clear the clipboard;
 * - a payload over {@link LIMIT} characters of base64 is dropped whole.
 */

/** Largest base64 payload accepted (1 MiB, about 768 KiB of text). */
export const LIMIT = 1024 * 1024;

export type Osc52 = { kind: "copy"; text: string } | { kind: "tooLarge" } | { kind: "ignore" };

export function osc52(data: string): Osc52 {
  const separator = data.indexOf(";");
  if (separator < 0) return { kind: "ignore" };
  const payload = data.slice(separator + 1);
  if (payload.length > LIMIT) return { kind: "tooLarge" };
  if (payload === "?") return { kind: "ignore" };
  // some programs wrap the base64
  const compact = payload.replace(/[\r\n\t ]/g, "");
  if (!compact || !/^[A-Za-z0-9+/]*={0,2}$/.test(compact) || compact.length % 4 === 1) return { kind: "ignore" };
  let binary: string;
  try {
    binary = atob(compact);
  } catch {
    return { kind: "ignore" };
  }
  if (!binary.length) return { kind: "ignore" };
  const bytes = Uint8Array.from(binary, (c) => c.charCodeAt(0));
  try {
    return { kind: "copy", text: new TextDecoder("utf-8", { fatal: true }).decode(bytes) };
  } catch {
    return { kind: "ignore" };
  }
}
