# Architecture

How the behaviour of the [specification](specification.md) is implemented. The platform facts it builds on are in
[platform](platform.md); the rules every change follows are in [guidelines](guidelines.md).

## Who owns what

- **The page owns the sandboxes.** The tool window page (`web-src/`) holds the tabs, the terminals (PTY sessions
  belong to the frame that spawned them) and the `hole list` poll timer. It is the only long-lived state.
- **The code is a stateless worker.** The component (`crates/hole-plugin`) answers the page's requests: it runs
  Hole and git, and later reads and edits settings files, storage, dialogs and notifications. The host may reclaim
  it after 5 idle minutes, so it keeps nothing between calls — not even the result of the Hole probe; the page
  probes again before each start.
- **All Hole logic lives in `hole-core`.** `hole-plugin` adapts it to the host and holds no decisions of its own.

## Crates

### `hole-core` — pure Rust, no SDK

The crate is compiled into the component, which has no file system, no environment and no processes of its own
(WASI without preopens). So nothing in `hole-core` touches the machine: it takes document contents instead of paths,
the home directory and the environment as parameters, and runs programs through the `CliRunner` trait.

| Module | What |
|---|---|
| `cli` | `CliRunner` (run a program with a timeout), `CliResult` (Hole's `[ERROR]` line), `CliError` (kind, command, exit code; never the environment) |
| `model` | `SandboxConfig` and `Library` (serde, defaults for missing fields), `InstanceInfo`, `InstanceStatus`, `NetworkSetting`, `NetworkEntry`, `BlockedName`, `ResolvedSettings` |
| `hole::version` | `HoleVersion` (parses `hole version`), the gates (2.6.0 minimum, 2.8.0 `settings resolve`), `HoleCapability` and the probe |
| `hole::command` | the argument lists of every Hole command (`hole start` flag order, debug variant, paste and session folders, a builtin agent's own arguments such as Codex's `--no-alt-screen`), the agent-argument splitter |
| `hole::list`, `hole::modify` | lenient parsers of `hole list --json` and `hole modify … --json`, and their clients (`modify` exit codes → `ModifyFailure`) |
| `hole::settings`, `hole::resolve` | `hole settings get` / `create` (the path from Hole's error for a missing file; the get → ask → create → get flow) and `hole settings resolve` |
| `hole::locator` | built-in agents, profile names of settings documents, a typed project path resolved against the IDE root |
| `hole::entries`, `hole::libraries` | edits of `network.*` and `libraries` in a settings document |
| `hole::instance_id` | instance IDs (`[a-z0-9]{6}`) from a caller-supplied random source |
| `paths` | Hole's path rules (`$VAR` expansion, `~`, relative paths) and lexical normalisation |
| `git` | `git worktree list --porcelain` and the linked-worktree rule |
| `testing` | native only (`testing` feature): the std `CliRunner`, the fake `hole` harness, temporary directories, samples |

`Hole<'_, R: CliRunner>` is the client: one method per Hole command, each with a time budget (`*_TIMEOUT`). The
budgets are upper bounds; the host runner cuts them to what is left of the call (below).

**Lenient parsing.** JSON printed by Hole is read field by field from `serde_json::Value`, never with
`#[derive(Deserialize)]`: a missing or mistyped field gets an empty default instead of failing the whole document,
so a newer or older Hole cannot break a poll. Times stay RFC 3339 strings (`None` when invalid); the page computes
uptimes from them.

**Secrets.** `hole settings resolve` output and agent arguments can hold literal secrets: `ResolvedSettings`,
`ResolveError`, `SandboxConfig` (its `agent_args`) and `SessionHook` (its arguments) print no such content in
`Debug`, and a parse failure never carries the parser's message (it can quote the input). Hole's own
message of a failed `resolve` is for the user only, never for the log.

**Settings edits.** `entries` and `libraries` parse the whole document, change one key and write it back with
Hole's formatting: two-space indent, key order kept (serde_json's `preserve_order`; removals use `shift_remove`), a
trailing newline. Untouched values keep their form, except numbers serde_json cannot keep as written: one with an
exponent comes back as a decimal (`1e3` → `1000.0`) and an integer beyond 64 bits as a float
(`123456789012345678901234` → `1.2345678901234567e+23`); Hole's settings have no such numbers. serde_json's
`arbitrary_precision` would keep them, but it changes how numbers deserialise for every crate in the component (the
SDK included, and `#[serde(flatten)]` in the protocol), so it is not enabled.

### `hole-plugin` — the component

| Module | What |
|---|---|
| `lib.rs` | the `Plugin` and `Views` exports: a page message is routed and the reply posted with `host::post_view_message` |
| `protocol` | the message types (below) |
| `router` | `handle_message(runner, text)`: parses a request, runs `hole-core`, builds the reply; generic over `CliRunner`, so its tests run against the fake `hole` |
| `host_runner` | `HostCliRunner`: `CliRunner` on the host's process API |

**The call budget.** A call has 5 s of wall clock (60 s inside `host::begin_task`), and exceeding it crashes the
instance — which ends every PTY of the page, every sandbox. `HostCliRunner::for_call(budget)` therefore sets a
deadline at the start of the call (the budget minus a 1 s margin for parsing and replying) and never waits past it:
it starts the program with `host::start_stream` (lossless output; `host::start` may drop the head of a long one),
waits with `Child::wait` until the program ends or the deadline comes, and kills it then. `host::run_command` has no
timeout of its own and is not used. Consequences:

- Today every request runs with the 5 s budget, so a Hole command gets about 4 s. A `list` on a very busy container
  engine then answers with a timeout error and the next poll tries again.
- A request that may need more (`hole settings resolve`, `hole modify add` — a gateway apply — and the other
  `modify` calls) must run inside `host::begin_task` with `HostCliRunner::for_call(60 s)`; killing `modify add`
  mid-apply is not acceptable.
- The deadline is wall clock from the runner's creation, while the host does not count a blocking prompt
  (`confirm`, `pick`) against the budget: a call that asks the user creates its runner after the answer.

**Grants.** `hole` and `git` run under `process:hole` (required) and `process:git` (optional). A missing grant, and a
grant for a program that is not installed, fail the start of the program: the runner reports them as
`NotRunnable`, which the probe turns into *Hole could not be run*.

## Messages

JSON over `openidea.postMessage` / `onMessage` (page) and `ViewEvent::Message` / `host::post_view_message` (code).
The same channel carries the host's own protocols keyed by `op`, so a plugin message never has an `op` key:

```
request  { "hole": 1, "kind": "request", "id": "<page's id>", "type": "<request>", …fields }
reply    { "hole": 1, "kind": "reply", "id": "<same id>", "ok": true, …payload }
         { "hole": 1, "kind": "reply", "id": "<same id>", "ok": false, "error": "<message>" }
```

The code ignores anything that is not a `hole: 1` request; a request it cannot read gets an error reply when it has
an `id`. The types are defined in `crates/hole-plugin/src/protocol.rs` and mirrored in `web-src/src/protocol.ts`;
both test suites parse the fixtures in `tests/protocol/`, so the definitions cannot drift (see
[recipes](recipes.md#add-a-page-message)).

| Request | Fields | Reply payload |
|---|---|---|
| `probe` | — | `capability: { status: supported \| unsupported \| unavailable \| notFound, message, version }` |
| `list` | `instanceId?` (validated before Hole runs, so it can never pass for an option) | `instances: InstanceInfo[]` |

## Testing seams

- `hole-core` tests run the real clients against `tests/fake-hole/hole` through `testing::StdCliRunner`, which gives
  the process exactly the fake's environment (`env_clear`), maps `hole` to the installed script and retries the
  `ETXTBSY` Linux reports when another test thread forked while a script was being copied.
- `hole-plugin` tests use the SDK's `MockHost` for the host calls; the router runs against the fake `hole` through
  the same `StdCliRunner` (the `testing` feature of `hole-core`). The mock's `host::start` does not run anything (its
  program prints `started: <program>` and ends with 0), so `HostCliRunner` tests cover the plumbing, not Hole.
- The opt-in `real_hole` test runs the clients against an installed Hole (see [development](development.md#tests)).
