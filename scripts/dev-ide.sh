#!/usr/bin/env bash
# Starts a debug build of OpenIDEA from $OSS_PROJECT_PATH/openidea with this repository linked into it.
# A debug build keeps its own settings, plugins and logs, apart from an installed OpenIDEA. Runs on the
# host and needs mise (the OpenIDEA checkout pins its toolchain in its own mise.toml).
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=versions.env
source "$repo/scripts/versions.env"

ide="${OSS_PROJECT_PATH:?set OSS_PROJECT_PATH to the directory holding this repository and its siblings}/openidea"
[ -d "$ide" ] || { echo "missing the OpenIDEA checkout: $ide" >&2; exit 1; }
command -v mise >/dev/null 2>&1 || { echo "mise is not installed: https://mise.jdx.dev" >&2; exit 1; }

if [ "$(git -C "$ide" describe --tags --exact-match 2>/dev/null)" != "$OPENIDEA_TAG" ]; then
  echo "warning: $ide is not at $OPENIDEA_TAG, the tag this plugin builds against" >&2
fi

cd "$ide"
# The debug build's identifier is derived from the checkout's real path by OpenIDEA's own launcher.
identifier="$(mise exec -- node --input-type=module -e \
  'import { worktreeId, worktreeRoot } from "./scripts/dev-session.ts"; console.log(worktreeId(worktreeRoot))')"

# The IDE's user data directory: $OPENIDEA_DATA_DIR, else the OS data directory.
if [ -n "${OPENIDEA_DATA_DIR:-}" ]; then
  data_root="$OPENIDEA_DATA_DIR"
elif [ "$(uname -s)" = Darwin ]; then
  data_root="$HOME/Library/Application Support"
else
  data_root="${XDG_DATA_HOME:-$HOME/.local/share}"
fi
plugins_dir="$data_root/$identifier/plugins"
mkdir -p "$plugins_dir"

mise exec -- node -e '
const fs = require("node:fs");
const [file, dir] = process.argv.slice(1);
const real = (p) => { try { return fs.realpathSync(p); } catch { return p; } };
let links = { paths: [] };
try {
  links = JSON.parse(fs.readFileSync(file, "utf8"));
} catch (error) {
  if (error.code !== "ENOENT") throw error;
}
links.paths ??= [];
if (!links.paths.some((p) => real(p) === real(dir))) {
  links.paths.push(dir);
  fs.writeFileSync(file, JSON.stringify(links, null, 2) + "\n");
  console.log(`linked ${dir} into ${file}`);
}
' "$plugins_dir/links.json" "$repo"

echo "starting OpenIDEA $identifier from $ide"
exec mise run dev
