#!/usr/bin/env bash
# Installs the pinned Rust toolchain with rustfmt, clippy and the wasm32-wasip2 target.
# Versions are repeated from scripts/versions.env (the image build cannot read repository files).
set -euo pipefail

RUST_VERSION=1.100.0

if ! command -v rustup >/dev/null 2>&1 && [ ! -x "$HOME/.cargo/bin/rustup" ]; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --no-modify-path --profile minimal --default-toolchain "$RUST_VERSION"
fi
# shellcheck source=/dev/null
source "$HOME/.cargo/env"

rustup toolchain install "$RUST_VERSION" --profile minimal \
  --component rustfmt --component clippy --target wasm32-wasip2
rustup default "$RUST_VERSION"

line='. "$HOME/.cargo/env"'
for rc in "$HOME/.bash_env" "$HOME/.bashrc"; do
  touch "$rc"
  grep -qxF "$line" "$rc" || echo "$line" >> "$rc"
done

rustc --version
cargo --version
