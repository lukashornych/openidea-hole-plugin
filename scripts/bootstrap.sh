#!/usr/bin/env bash
# Prepares a host machine (macOS or Linux) for developing this repository. Idempotent: run it again
# any time. It installs only what rustup, npm/pnpm and cargo can add on their own; rustup and
# Node.js themselves are left to the user (it says how). Pinned versions: scripts/versions.env.
set -euo pipefail

repo_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=versions.env
source "$repo_dir/scripts/versions.env"

changed=()
problems=()

note_change() { changed+=("$1"); echo "changed: $1"; }
note_problem() { problems+=("$1"); echo "problem: $1" >&2; }

# --- Sibling checkouts -------------------------------------------------------
if [ -z "${OSS_PROJECT_PATH:-}" ]; then
  note_problem "OSS_PROJECT_PATH is not set; export it as the directory holding this repository and its siblings (jetbrains-ide-hole-plugin, openidea, hole)"
else
  for sibling in jetbrains-ide-hole-plugin openidea hole; do
    if [ ! -d "$OSS_PROJECT_PATH/$sibling" ]; then
      note_problem "missing sibling checkout: \$OSS_PROJECT_PATH/$sibling"
    fi
  done
fi

# --- Rust --------------------------------------------------------------------
if ! command -v rustup >/dev/null 2>&1; then
  note_problem "rustup is not installed; install it from https://rustup.rs and run this script again"
else
  if ! rustup toolchain list | grep -q "^$RUST_VERSION"; then
    rustup toolchain install "$RUST_VERSION" --profile minimal --component rustfmt --component clippy
    note_change "installed Rust toolchain $RUST_VERSION"
  fi
  if ! rustup target list --installed --toolchain "$RUST_VERSION" | grep -qx wasm32-wasip2; then
    rustup target add wasm32-wasip2 --toolchain "$RUST_VERSION"
    note_change "added the wasm32-wasip2 target to Rust $RUST_VERSION"
  fi
fi

# --- Node.js and pnpm --------------------------------------------------------
if ! command -v node >/dev/null 2>&1; then
  note_problem "Node.js is not installed; install Node.js $NODE_VERSION (https://nodejs.org, or mise/nvm)"
elif [ "$(node --version)" != "v$NODE_VERSION" ]; then
  note_problem "Node.js $(node --version) found, v$NODE_VERSION expected"
fi

if ! command -v pnpm >/dev/null 2>&1; then
  note_problem "pnpm is not installed; install pnpm $PNPM_VERSION (npm install -g pnpm@$PNPM_VERSION)"
elif [ "$(pnpm --version)" != "$PNPM_VERSION" ]; then
  note_problem "pnpm $(pnpm --version) found, $PNPM_VERSION expected"
fi

if [ -f "$repo_dir/web-src/package.json" ] && command -v pnpm >/dev/null 2>&1; then
  pnpm -C "$repo_dir/web-src" install
  note_change "ran pnpm install in web-src/"
fi

# --- openidea-plugin tool ----------------------------------------------------
if ! command -v openidea-plugin >/dev/null 2>&1; then
  if command -v cargo >/dev/null 2>&1; then
    cargo install --locked --git https://github.com/l0ng-ai/openidea --tag "$OPENIDEA_TAG" \
      ide-host --bin openidea-plugin
    note_change "installed openidea-plugin ($OPENIDEA_TAG)"
  else
    note_problem "openidea-plugin is not installed and cargo is missing"
  fi
fi

# --- Summary -----------------------------------------------------------------
echo
if [ "${#changed[@]}" -eq 0 ]; then
  echo "Nothing changed."
else
  echo "Changed:"
  printf '  - %s\n' "${changed[@]}"
fi
if [ "${#problems[@]}" -gt 0 ]; then
  echo "Needs your attention:"
  printf '  - %s\n' "${problems[@]}"
  exit 1
fi
echo "Ready."
