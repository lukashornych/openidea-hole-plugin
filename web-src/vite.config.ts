/**
 * Builds the tool window page into ../web (git-ignored; scripts/build.sh builds it).
 * Relative URLs throughout: the IDE serves the page from the plugin package under its own URL
 * scheme (`base: "./"`). JSX is compiled for Preact by Vite itself, from tsconfig.json
 * (`jsx: "react-jsx"`, `jsxImportSource: "preact"`).
 */
import path from "node:path";
import { defineConfig } from "vitest/config";

export default defineConfig({
  base: "./",
  build: {
    outDir: path.resolve(import.meta.dirname, "../web"),
    emptyOutDir: true,
    target: "es2022",
    sourcemap: false,
    // the tool window and one page per dialog (`[[contributes.dialogs]]`)
    rollupOptions: {
      input: Object.fromEntries(
        ["index", "new-sandbox", "edit-favourites", "favourites", "locations", "network", "libraries"].map((page) => [
          page,
          path.resolve(import.meta.dirname, `${page}.html`),
        ]),
      ),
    },
  },
  test: {
    environment: "jsdom",
  },
});
