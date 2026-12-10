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
| `.github/workflows/release.yml` (*Release*) | push to `main` | resolves the next version, runs the tests, builds and packs the plugin with that version (signed with the `OPENIDEA_SIGNING_KEY` secret, publisher id from the `OPENIDEA_PUBLISHER` variable; fails without the secret), drafts the GitHub release notes, packs them into the package as *What's New*, attaches the `.oiplugin` and its
`.sha256` to the draft (the SHA-256 is also in the run's summary) and publishes it. Runs are queued, never cancelled. |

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
3. Users install it with *Settings › Plugins › Install Plugin from Package File…*.

Signing: `openidea-plugin keygen lukashornych.key` creates the publisher key (the file name is free; `<publisher>.key`
is the convention) and prints its public key. Store the file's content as the `OPENIDEA_SIGNING_KEY` secret and keep
a backup outside the repository: a key rotation needs the old key to endorse the new one. The *Release* workflow
refuses to release without the secret, because an unsigned package cannot be listed in a marketplace and its users
would have to confirm the change of signer at the next update. A local `scripts/package.sh` without `--key` still
builds an unsigned package, which installs from disk with a warning.

Marketplace: the plugin is not listed yet. It would be listed through the community registry
([l0ng-ai/openidea-plugins](https://github.com/l0ng-ai/openidea-plugins)): a pull request with the publisher
(`publishers/lukashornych.toml`, the public key) and a `[[versions]]` entry per release in
`plugins/lukashornych.hole.toml` (the release asset's URL and SHA-256). The registry pins that SHA-256, so an
uploaded asset is never replaced.
