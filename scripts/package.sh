#!/usr/bin/env bash
# Builds the release package build/lukashornych.hole-<version>.oiplugin. Signed when a publisher key is
# given (`openidea-plugin keygen` creates one; keep it secret).
#
#   scripts/package.sh 1.2.3
#   scripts/package.sh 1.2.3 --key publisher.key --publisher lukashornych
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo"

version="${1:?usage: scripts/package.sh <version> [--key FILE --publisher ID]}"
shift
command -v openidea-plugin >/dev/null 2>&1 || {
  echo "openidea-plugin is required to pack the plugin (see documentation/developer/development.md)" >&2
  exit 1
}

scripts/build.sh --release-version "$version"
id="$(sed -n 's/^id = "\(.*\)"/\1/p' plugin.toml | head -1)"  # the package id is the first `id`
openidea-plugin pack build/package "$@" --out "build/$id-$version.oiplugin"
