# Recipes

Step-by-step instructions for common changes. Each recipe ends with the tests that should prove it; the general
[pre-PR checklist](#pre-pr-checklist) applies to all of them.

## Add a sandbox option

A new checkbox of the New Sandbox / Edit Favourites form that maps to a `hole start` flag:

1. **Model** — add the field to the sandbox configuration in `hole-core` (with a doc comment naming the flag) and to
   its defaults; mirror it in `web-src/src/protocol.ts`.
2. **Persistence** — favourites stored by an older plugin version do not have the field, so its default when
   missing is what they get — pick it deliberately.
3. **Command** — emit the flag in the `hole-core` command builder, at its place in the documented flag order. Decide
   whether it also belongs in the *Debug* command.
4. **Form** — add the checkbox with the flag as its hint to the form in `web-src/`, and make sure the command
   preview updates.
5. **Hole version** — if the flag is newer than the minimum, raise it (see [guidelines](guidelines.md#toolchain)).
6. **Specification and README** — list the option in the [specification](specification.md) and, when it is
   user-visible enough, in the README.

Tests: the command builder (flag present, position, debug command), the configuration's serde round trip including
a stored favourite without the field, the form model in vitest.

## Call a new Hole command

1. Check that Hole offers a **machine-readable** form of the command (`--json`, documented exit codes). If it does
   not, the change belongs in Hole first.
2. If Hole added the command after the minimum version, decide whether the feature can be off with an older Hole;
   if so, add a version gate and call the command only behind it (never tell an older Hole apart by the exit code of
   a failed call). Make the fake `hole` answer like the older Hole below the version.
3. Build the argument list in the `hole-core` command builder.
4. Add a client in `hole-core` that runs through the `CliRunner` trait with an explicit timeout, maps exit codes to
   typed errors and parses JSON leniently.
5. Expose it to the page as a request type of the protocol (next recipe). Anything that may take over 5 s runs inside
   `host::begin_task`.
6. Never log the environment or secrets; log the command only when it cannot carry any. When the output itself can
   hold secrets (like `settings resolve`), log neither stdout nor stderr, and do not pass a parser's error message
   on, because it can quote the content.

Tests: a parser test with a sample under `tests/samples/`, a client test against the fake `hole` (extend it, below),
and a case in the opt-in real-Hole test.

## Add a page message

1. Define the request, reply or event type in `crates/hole-plugin/src/protocol.rs` (serde) and mirror it in
   `web-src/src/protocol.ts`. Messages carry `"hole": 1` and a `kind`; never an `op` key (the host's protocols use it).
2. Add a fixture under `tests/protocol/` that both test suites parse.
3. Route it in `hole-plugin`: one arm in `router/mod.rs` that calls a handler in the `router/` module of its area;
   replies go back with `host::post_view_message` to the view that asked. A relay between
   a dialog and the tool window is two calls with a correlation id — the code cannot wait for a page inside one call.
4. Keep payloads well under a few MiB (images are fine; see [platform](platform.md#messages)).

Tests: both fixture tests, a `hole-plugin` test with `MockHost` (`view_messages()` shows what was posted), the page
handler in vitest.

## Extend the fake `hole`

`tests/fake-hole/hole` is a POSIX `sh` script, so it runs on macOS and Linux without extra tools.

1. Implement the new subcommand or option to the extent the plugin needs, mimicking Hole's real output and exit
   codes (read `$OSS_PROJECT_PATH/hole`, its README and `internal/`).
2. Keep state in `$FAKE_HOLE_STATE_DIR`; add behaviour switches as `FAKE_HOLE_*` environment variables.
3. **Document every new switch and state file in the script header** — it is the script's only documentation.
4. Add a test of the script's own behaviour, then use it from the test that needed it.

## Pre-PR checklist

- [ ] `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass.
- [ ] `pnpm -C web-src lint`, `test` and `build` pass.
- [ ] `scripts/build.sh` succeeds and `openidea-plugin check` says `ok`.
- [ ] The opt-in real-Hole test passes when a Hole command or option was added or changed.
- [ ] Behaviour changes are in the [specification](specification.md) and, when user-visible, in the README (new
      capabilities with their reason in `plugin.toml` and the README); developer-facing changes are in
      `documentation/developer/`.
- [ ] Nothing logs the environment, settings contents or `hole start` command lines; test data is anonymised.
- [ ] Changed pinned versions pass `scripts/check-versions.sh`.
- [ ] If the work clears the bar in `.claude/rules/adr.md`, the ADR is written and
      `scripts/generate-adr-index.sh --check` passes; the plan it replaces is deleted.
- [ ] Commit messages follow conventional commits; the PR targets `dev` and has a label for the release notes.
