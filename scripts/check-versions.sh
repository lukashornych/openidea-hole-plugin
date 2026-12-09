#!/usr/bin/env bash
# Checks that the pinned versions repeated in .hole/setup.d/*.sh (the image build cannot read
# repository files), mise.toml and rust-toolchain.toml equal scripts/versions.env. Run by the Dev workflow.
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=versions.env
source "$repo/scripts/versions.env"

failed=0
expect() { # <file> <variable> <expected value>
  local found
  found="$(sed -n "s/^$2=\(.*\)$/\1/p" "$repo/$1" | head -1)"
  if [ "$found" != "$3" ]; then
    echo "MISMATCH $1: $2=${found:-<missing>}, scripts/versions.env says $3"
    failed=1
  fi
}

expect .hole/setup.d/001-rust.sh RUST_VERSION "$RUST_VERSION"
expect .hole/setup.d/002-node.sh NODE_VERSION "$NODE_VERSION"
expect .hole/setup.d/002-node.sh PNPM_VERSION "$PNPM_VERSION"
expect .hole/setup.d/003-openidea-plugin.sh OPENIDEA_TAG "$OPENIDEA_TAG"
expect .hole/setup.d/004-cargo-cache.sh OPENIDEA_TAG "$OPENIDEA_TAG"

mise_tool() { sed -n "s/^$1 = \"\(.*\)\"$/\1/p" "$repo/mise.toml" | head -1; }
[ "$(mise_tool node)" = "$NODE_VERSION" ] || { echo "MISMATCH mise.toml: node=$(mise_tool node), scripts/versions.env says $NODE_VERSION"; failed=1; }
[ "$(mise_tool '"npm:pnpm"')" = "$PNPM_VERSION" ] || { echo "MISMATCH mise.toml: npm:pnpm=$(mise_tool '"npm:pnpm"'), scripts/versions.env says $PNPM_VERSION"; failed=1; }
openidea_plugin="$(sed -n 's|^"cargo:https://github.com/l0ng-ai/openidea" = { version = "tag:\([^"]*\)".*|\1|p' "$repo/mise.toml")"
[ "$openidea_plugin" = "$OPENIDEA_TAG" ] || { echo "MISMATCH mise.toml: openidea-plugin tag=${openidea_plugin:-<missing>}, scripts/versions.env says $OPENIDEA_TAG"; failed=1; }

channel="$(sed -n 's/^channel = "\(.*\)"/\1/p' "$repo/rust-toolchain.toml")"
if [ "$channel" != "$RUST_VERSION" ]; then
  echo "MISMATCH rust-toolchain.toml: channel=$channel, scripts/versions.env says $RUST_VERSION"
  failed=1
fi
if ! grep -q "tag = \"$OPENIDEA_TAG\"" "$repo/Cargo.toml"; then
  echo "MISMATCH Cargo.toml: the openidea-plugin dependency is not at tag $OPENIDEA_TAG"
  failed=1
fi

[ "$failed" -eq 0 ] && echo "versions match scripts/versions.env"
exit "$failed"
