#!/usr/bin/env bash
# Installs the pinned Node.js (official tarball) into ~/.local and the pinned pnpm.
# Versions are repeated from scripts/versions.env (the image build cannot read repository files).
set -euo pipefail

NODE_VERSION=22.23.5
PNPM_VERSION=11.28.12

case "$(uname -m)" in
  x86_64) arch=x64 ;;
  aarch64 | arm64) arch=arm64 ;;
  *) echo "unsupported architecture: $(uname -m)" >&2; exit 1 ;;
esac

node_dir="$HOME/.local/lib/node-v$NODE_VERSION-linux-$arch"
if [ ! -x "$node_dir/bin/node" ]; then
  mkdir -p "$HOME/.local/lib"
  curl -fsSL "https://nodejs.org/dist/v$NODE_VERSION/node-v$NODE_VERSION-linux-$arch.tar.xz" \
    | tar -xJ -C "$HOME/.local/lib"
fi
export PATH="$node_dir/bin:$PATH"

if [ "$(pnpm --version 2>/dev/null || true)" != "$PNPM_VERSION" ]; then
  npm install -g "pnpm@$PNPM_VERSION"
fi

line="export PATH=\"$node_dir/bin:\$PATH\""
for rc in "$HOME/.bash_env" "$HOME/.bashrc"; do
  touch "$rc"
  grep -qxF "$line" "$rc" || echo "$line" >> "$rc"
done

node --version
pnpm --version
