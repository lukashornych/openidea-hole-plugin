/**
 * The colours of the find bar's matches. xterm.js's search decorations take `#rrggbb` only, and a plugin frame gets
 * no search-match colour: mixed from the frame's background, accent and warning as OpenIDEA's terminal does when its
 * search tokens are missing.
 */
import type { ISearchOptions } from "@xterm/addon-search";

type Rgb = [number, number, number];
export type SearchDecorations = NonNullable<ISearchOptions["decorations"]>;

const FALLBACK = { bg: "#1e1f22", accent: "#8fa5d6", warning: "#c9a35f" };

/** `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()` or `rgba()` (the alpha is dropped); undefined for anything else. */
export function parseColor(value: string): Rgb | undefined {
  const text = value.trim().toLowerCase();
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/.exec(text)?.[1];
  if (hex) {
    const full = hex.length === 3 ? [...hex].map((c) => c + c).join("") : hex;
    return [0, 2, 4].map((i) => parseInt(full.slice(i, i + 2), 16)) as Rgb;
  }
  const rgb = /^rgba?\(\s*([\d.]+)[\s,]+([\d.]+)[\s,]+([\d.]+)\s*(?:[,/]\s*[\d.]+%?\s*)?\)$/.exec(text);
  if (!rgb) return undefined;
  const channels = rgb.slice(1, 4).map(Number);
  return channels.every((n) => Number.isFinite(n) && n <= 255) ? (channels as Rgb) : undefined;
}

function hex(color: Rgb): string {
  return `#${color.map((n) => Math.round(Math.max(0, Math.min(255, n))).toString(16).padStart(2, "0")).join("")}`;
}

function mix(a: Rgb, b: Rgb, t: number): Rgb {
  return a.map((n, i) => n + (b[i] - n) * t) as Rgb;
}

/** The decorations from the frame's colours as `read` gives them (a CSS variable's value, or empty). */
export function searchDecorations(read: (name: string) => string): SearchDecorations {
  const color = (name: string, fallback: string) => parseColor(read(name)) ?? parseColor(fallback)!;
  const bg = color("--openidea-bg", FALLBACK.bg);
  const match = color("--openidea-accent", FALLBACK.accent);
  const active = color("--openidea-warning", FALLBACK.warning);
  return {
    matchBackground: hex(mix(bg, match, 0.3)),
    matchOverviewRuler: hex(match),
    activeMatchBackground: hex(mix(bg, active, 0.45)),
    activeMatchBorder: hex(active),
    activeMatchColorOverviewRuler: hex(active),
  };
}
