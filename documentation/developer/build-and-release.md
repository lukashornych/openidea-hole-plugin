# Build & release

## Build

```bash
scripts/build.sh                          # in place: web/, dist/plugin.wasm, then `openidea-plugin check .`
scripts/build.sh --release-version 1.2.3  # also assembles build/package/ with version 1.2.3, checks that
scripts/package.sh 1.2.3                  # build/lukashornych.hole-1.2.3.oiplugin (unsigned)
scripts/package.sh 1.2.3 --key publisher.key --publisher <publisher id>   # signed
scripts/package.sh 1.2.3 --change-notes notes.md                         # with What's New
```

`scripts/build.sh` builds the page with `pnpm -C web-src build` (Vite, relative URLs, into `web/`), the component
with `cargo build --release --target wasm32-wasip2 -p hole-plugin` (copied to `dist/plugin.wasm`), and runs
`openidea-plugin check`, which validates the package as *Install Plugin from Disk…* would (manifest, contributions,
the component's imports and exports) and prints the capabilities the user will be asked for. Without the tool it
warns and skips the check.

The version in `plugin.toml` stays `0.0.0-dev`. With `--release-version` the script copies `plugin.toml` (with that
version), `dist/`, `web/`, `icons/`, `settings.schema.json` (the plugin's settings page), `LICENSE` and `NOTICE` into
`build/package/`; `--change-notes <file>` adds the Markdown file as `CHANGES.md` and sets `change-notes-file` to it
(the package's *What's New* in Settings › Plugins). `scripts/package.sh` packs that folder with
`openidea-plugin pack`, which takes only what the manifest references.

## CI workflows

| Workflow | Trigger | What it does |
|----------|---------|--------------|
| `.github/workflows/dev.yml` (*Dev*) | push to `dev`, pull requests targeting `dev` | ADR index check, `scripts/check-versions.sh`, then the pinned toolchain (`.github/actions/setup-toolchain`), `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, `pnpm lint`, `test` and `build`, and `scripts/build.sh` with `openidea-plugin check`. A newer run for the same branch cancels the previous one. |
| `.github/workflows/release.yml` (*Release*) | push to `main` | resolves the next version, runs the tests, builds and packs the plugin with that version (signed with the `OPENIDEA_SIGNING_KEY` secret, publisher id from the `OPENIDEA_PUBLISHER` variable; fails without the secret), drafts the GitHub release notes, packs them into the package as *What's New*, attaches the `.oiplugin` and its `.sha256` to the draft (the SHA-256 is also in the run's summary) and publishes it. A second job then opens the release's pull request in the plugin registry (see *Marketplace* below). Runs are queued, never cancelled. |

The setup action reads `scripts/versions.env`: Rust comes from `rust-toolchain.toml`, Node.js and pnpm from their
setup actions, and `openidea-plugin` is the prebuilt Linux x64 binary attached to the OpenIDEA release at
`OPENIDEA_TAG` (no compile in CI).

## Versioning

The version is derived from the commit history by
[`codacy/git-version`](https://github.com/codacy/git-version), with `main` as the release branch and `dev` as the
development branch. It relies on [conventional commits](https://www.conventionalcommits.org/):

| Commit | Bump |
|--------|------|
| `feat: …` / `feat(scope): …` | minor |
| `fix: …`, `chore: …`, `docs: …`, anything else | patch |
| a `!` after the type (`feat!: …`) or `BREAKING CHANGE` in the message | major |

Tags carry a `v` prefix (`v1.2.3`); the plugin version is the same without it.

## Release notes

[Release Drafter](https://github.com/release-drafter/release-drafter) (`.github/release-drafter.yml`) collects the
pull requests merged since the last release into a draft release with the resolved version; the workflow publishes it
once the package is attached. PRs are grouped by label: `feature` / `enhancement` under *Features*, `fix` / `bugfix` / `bug` under
*Bug Fixes*. Label every PR, otherwise it is listed without a category.

## Releasing

1. Make sure `dev` is green.
2. Merge `dev` into `main` and push. The *Release* workflow does the rest; the `.oiplugin` appears in the release's
   assets.
3. The workflow opens the release's pull request in the plugin registry (below); a registry maintainer merges it.
   Users then install it from *Settings › Plugins › Marketplace*, or the `.oiplugin` with *Settings › Plugins ›
   Install Plugin from Package File…*.

Signing: `openidea-plugin keygen lukashornych.key` creates the publisher key (the file name is free; `<publisher>.key`
is the convention) and prints its public key. Store the file's content as the `OPENIDEA_SIGNING_KEY` secret and keep
a backup outside the repository: a key rotation needs the old key to endorse the new one. The *Release* workflow
refuses to release without the secret, because an unsigned package cannot be listed in a marketplace and its users
would have to confirm the change of signer at the next update. A local `scripts/package.sh` without `--key` still
builds an unsigned package, which installs from disk with a warning.

Marketplace: the plugin is listed in OpenIDEA's default marketplace through the community registry
([l0ng-ai/openidea-plugins](https://github.com/l0ng-ai/openidea-plugins)). The publisher is registered in
`publishers/lukashornych.toml` (the public key); each release needs a pull request adding a `[[versions]]` entry to
`plugins/lukashornych.hole.toml` (the release asset's URL and SHA-256). The registry's index is merged into the
IDE's within the hour; an IDE that already fetched it sees the new version after *Rescan Plugins* or its daily
check. The registry pins that SHA-256, so an uploaded asset is never replaced.

The *Release* workflow's `marketplace` job opens that pull request: it clones the registry's `main`, appends the
`[[versions]]` table (earlier ones stay, so users of an older OpenIDEA keep the last version built for them), pushes
the branch `update-lukashornych.hole-<version>` to the token owner's fork and opens the pull request from it, with
a link to the release notes. The registry accepts a version only from an owner listed in the publisher file, so the
`REGISTRY_PR_TOKEN` secret holds a token of that owner: a classic personal access token with the `public_repo` and `workflow`
scopes (`workflow` because the pushed branch may carry upstream changes to the registry's own workflows, which
the fork does not have yet). Without the secret the job fails and the version has to be added by hand; the release itself stays
published. A re-run is safe: it does nothing when the version is already listed, replaces its branch and does not
open a second pull request. When a release comes out before the previous one's pull request is merged, both append
to the end of the same file and the newer one conflicts: re-run its `marketplace` job after the older one is merged, which
rebuilds the branch on the registry's current `main` and keeps the open pull request.
