#!/usr/bin/env bash
# Warms ~/.cargo/git and ~/.cargo/registry with the OpenIDEA SDK at the pinned tag, so a fresh
# container does not clone the OpenIDEA repository again.
# The tag is repeated from scripts/versions.env (the image build cannot read repository files).
set -euo pipefail

OPENIDEA_TAG=v0.1.58

# shellcheck source=/dev/null
source "$HOME/.cargo/env"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

mkdir -p "$tmp/src"
cat > "$tmp/Cargo.toml" <<TOML
[package]
name = "cargo-cache-warmup"
version = "0.0.0"
edition = "2024"
publish = false

[dependencies]
openidea-plugin = { git = "https://github.com/l0ng-ai/openidea", tag = "$OPENIDEA_TAG" }
TOML
touch "$tmp/src/lib.rs"

cargo fetch --manifest-path "$tmp/Cargo.toml"
