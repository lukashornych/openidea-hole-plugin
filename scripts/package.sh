#!/usr/bin/env bash
# Builds the release package build/lukashornych.hole-<version>.oiplugin. Signed when a publisher key is
# given (`openidea-plugin keygen` creates one; keep it secret).
#
#   scripts/package.sh 1.2.3
#   scripts/package.sh 1.2.3 --key publisher.key --publisher lukashornych
#   scripts/package.sh 1.2.3 --change-notes notes.md   # the release notes as the package's What's New
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo"

version="${1:?usage: scripts/package.sh <version> [--key FILE --publisher ID]}"
shift
command -v openidea-plugin >/dev/null 2>&1 || {
  echo "openidea-plugin is required to pack the plugin (see documentation/developer/development.md)" >&2
  exit 1
}

build_args=()
pack_args=()
while [ $# -gt 0 ]; do
  case "$1" in
    --change-notes)
      build_args+=(--change-notes "${2:?--change-notes needs a Markdown file}")
      shift 2
      ;;
    *)
      pack_args+=("$1")
      shift
      ;;
  esac
done

scripts/build.sh --release-version "$version" ${build_args[@]+"${build_args[@]}"}
id="$(sed -n 's/^id = "\(.*\)"/\1/p' plugin.toml | head -1)"  # the package id is the first `id`
openidea-plugin pack build/package ${pack_args[@]+"${pack_args[@]}"} --out "build/$id-$version.oiplugin"
