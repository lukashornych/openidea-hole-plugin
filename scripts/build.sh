#!/usr/bin/env bash
# Builds the plugin package: the tool window page (web-src/ -> web/), the component
# (crates/hole-plugin -> dist/plugin.wasm), then validates it with `openidea-plugin check` when the
# tool is installed. Model: OpenIDEA's plugins/build.sh.
#
#   scripts/build.sh                          # build in place (the folder `openidea-plugin link` loads)
#   scripts/build.sh --release-version 1.2.3  # also assemble build/package/ with that version in its
#                                             # plugin.toml (plugin.toml itself stays 0.0.0-dev)
#   scripts/build.sh --release-version 1.2.3 --change-notes notes.md
#                                             # and the release notes as the package's What's New
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo"

version=""
change_notes=""
while [ $# -gt 0 ]; do
  case "$1" in
    --release-version)
      version="${2:?--release-version needs a version}"
      shift 2
      ;;
    --change-notes)
      change_notes="${2:?--change-notes needs a Markdown file}"
      shift 2
      ;;
    *)
      echo "unknown argument: $1" >&2
      exit 2
      ;;
  esac
done
if [ -n "$version" ] && ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "--release-version must be X.Y.Z, got $version" >&2
  exit 2
fi
if [ -n "$change_notes" ] && { [ -z "$version" ] || [ ! -f "$change_notes" ]; }; then
  echo "--change-notes needs --release-version and an existing file, got $change_notes" >&2
  exit 2
fi

echo "building the page (web-src/ -> web/)"
pnpm -C web-src install --frozen-lockfile --silent
pnpm -C web-src run build
if grep -Eq '(src|href)="/' web/*.html; then
  echo "FAIL: a page in web/ loads files by absolute URL; build it with relative paths (Vite: base: \"./\")" >&2
  exit 1
fi
# MIT requires the full notice in every copy; `openidea-plugin pack` ships only fixed names such as NOTICE
for dep in $(node -p 'Object.keys(require("./web-src/package.json").dependencies).join(" ")'); do
  if ! grep -q " — $dep\( \|$\)" NOTICE; then
    echo "FAIL: NOTICE lacks the licence text of the bundled dependency $dep" >&2
    exit 1
  fi
done

echo "building the component (hole-plugin -> dist/plugin.wasm)"
rustup target list --installed | grep -qx wasm32-wasip2 || rustup target add wasm32-wasip2
cargo build --locked --release --target wasm32-wasip2 -p hole-plugin
target="${CARGO_TARGET_DIR:-$repo/target}"
mkdir -p dist
cp "$target/wasm32-wasip2/release/hole_plugin.wasm" dist/plugin.wasm
echo "  -> dist/plugin.wasm ($(wc -c <dist/plugin.wasm | tr -d ' ') bytes)"

package_dir="."
if [ -n "$version" ]; then
  package_dir="build/package"
  echo "assembling $package_dir (version $version)"
  rm -rf "$package_dir"
  mkdir -p "$package_dir"
  cp -R dist web icons settings.schema.json LICENSE NOTICE "$package_dir/"
  sed "s/^version = \".*\"/version = \"$version\"/" plugin.toml >"$package_dir/plugin.toml"
  grep -qx "version = \"$version\"" "$package_dir/plugin.toml"
  if [ -n "$change_notes" ]; then
    cp "$change_notes" "$package_dir/CHANGES.md"
    # a top-level key: inserted after `version`, before the first table
    sed -i.bak '/^version = /a\
change-notes-file = "CHANGES.md"
' "$package_dir/plugin.toml"
    rm "$package_dir/plugin.toml.bak"
    grep -qx 'change-notes-file = "CHANGES.md"' "$package_dir/plugin.toml"
  fi
fi

if command -v openidea-plugin >/dev/null 2>&1; then
  openidea-plugin check "$package_dir"
else
  echo "WARNING: openidea-plugin is not installed; the package was not checked" >&2
fi
