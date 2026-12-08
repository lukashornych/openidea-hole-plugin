#!/usr/bin/env bash
# Installs OpenIDEA's plugin tool (openidea-plugin: check, pack, link) at the pinned tag.
# The tag is repeated from scripts/versions.env (the image build cannot read repository files).
# A failed build does not fail the image: scripts/build.sh skips `check` when the tool is missing.
set -euo pipefail

OPENIDEA_TAG=v0.1.58

# shellcheck source=/dev/null
source "$HOME/.cargo/env"

if ! cargo install --locked --git https://github.com/l0ng-ai/openidea --tag "$OPENIDEA_TAG" \
    ide-host --bin openidea-plugin; then
  echo "WARNING: openidea-plugin did not build; continuing without it" >&2
  exit 0
fi

openidea-plugin --help >/dev/null
