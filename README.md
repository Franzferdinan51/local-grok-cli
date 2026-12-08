<div align="center">

<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://media.x.ai/v1/website/spacexai-symbol-white-transparent-0c31957f.png">
    <source media="(prefers-color-scheme: light)" srcset="https://media.x.ai/v1/website/spacexai-symbol-black-transparent-6435cf42.png">
    <img alt="SpaceXAI logo" src="https://media.x.ai/v1/website/spacexai-symbol-black-transparent-6435cf42.png" width="96">
  </picture>
  <br>
  Grok Local (<code>grok-local</code>)
</h1>

**Grok Local** is an offline-first fork of SpaceXAI's terminal-based AI coding
agent. It runs as a full-screen TUI that understands your codebase, edits files,
executes shell commands, searches the web via a local SearxNG instance, and
manages long-running tasks — without requiring xAI servers at startup.

[Installing](#installing) ·
[Building from source](#building-from-source) ·
[Documentation](#documentation) ·
[Repository layout](#repository-layout) ·
[Development](#development) ·
[Contributing](#contributing) ·
[License](#license)

![Grok Build TUI](https://media.x.ai/v1/website/universe-tui-screenshot-6f7a0837.png)

**Learn more about Grok Build at [x.ai/cli](https://x.ai/cli)**

This tree is the `grok-local` fork. Config lives in `~/.grok-local` (override
with `$GROK_HOME`) so it does not collide with an official `grok` install.
Inference defaults to **LM Studio** at `http://127.0.0.1:1234/v1`. The model
picker lists chat models LM Studio exposes (`GET /api/v0/models`, then
`/v1/models`): loaded llms/vlms first, then the rest of the downloaded library.
Embeddings stay hidden. Set `LM_STUDIO_MODEL` to pick one by id. Web search
defaults to SearxNG at `http://127.0.0.1:8888` (`SEARXNG_URL` or
`GROK_SEARXNG_URL`; a trailing `/search` is stripped). Do not point this at
Open WebUI on `:8080`. To reach a SearxNG server on another machine on your
tailnet:

```sh
export SEARXNG_URL=https://your-tailnet-host.ts.net/searxng
```

If your LM Studio server requires authentication, set the `LM_STUDIO_API_KEY`
environment variable to your Bearer token. This is only needed when your
LM Studio server has API-token auth enabled. When unset or blank, the
client uses an unauthenticated default (`lm-studio`) that works with
unprotected LM Studio instances:

```sh
export LM_STUDIO_API_KEY="your-token-here"
```

A small `SOURCE_REV` file at the root records the grok-build monorepo SHA
in this tree. `grok-local --version` prints **both** the grok-local fork
version and the grok-build version that overlay was applied on.

```sh
grok-local --version
# grok-local 0.11.1 (<git sha>)
# grok-build 1.0.45 (<SOURCE_REV>)
```

Two update paths — official `grok` from x.ai is never installed:

```sh
# Install the latest grok-local binary from our GitHub Releases
grok-local update --check
grok-local update

# Overlay-merge latest https://github.com/xai-org/grok-build into this tree
# (keeps LM Studio, SearxNG, ~/.grok-local, grok-local name)
grok-local update --upstream --check
grok-local update --upstream
# or: python3 scripts/sync-upstream.py
```

Do not run official `grok update` or `https://x.ai/cli/install.sh` against this
tree; those install official `grok` and would overwrite this fork.

</div>

---

## Installing

This fork is **not** the official `grok` CLI. Do not pipe `https://x.ai/cli/install.sh`
(or `install.ps1`) into a shell — those installers put official `grok` under
`~/.grok` and will collide with this tree's `~/.grok-local` layout.

Build from source on **Linux, macOS, and Windows**:

```sh
cargo build -p xai-grok-pager-bin --release
./target/release/grok-local --version          # Windows: target\release\grok-local.exe
```

Install the built Unix binary without replacing the official `grok` command:

```sh
./scripts/install.sh
# or: GROK_LOCAL_INSTALL_DIR=/some/bin ./scripts/install.sh
```

The installer writes only `grok-local` (by default to `~/.local/bin`) and never
creates, replaces, or redirects `grok`. Put `target/release` (or a copy of
`grok-local`) on your `PATH` manually on Windows. Config still lives in
`~/.grok-local` (`%USERPROFILE%\.grok-local` on Windows), override with
`$GROK_HOME`.

`install.sh` also provisions local web search via
`scripts/setup-searxng.sh` (idempotent — safe to re-run anytime): it
ensures a SearXNG checkout at `~/searxng` (pinned to a verified commit),
a venv at `~/searxng-env`, a working `~/.searxng/settings.yml`, and —
with `--persist` — a launchd agent serving `http://127.0.0.1:8888`,
exactly what the `web_search` tool expects. Override locations with
`SEARXNG_SRC` / `SEARXNG_VENV` / `SEARXNG_SETTINGS`.

SearXNG is the default provider, not the only one: the `web_search`
tool can also run through Tavily or Brave when you have an API key.
Pick the provider (and enter its key) in Settings, or set
`[toolset.web_search]` in `~/.grok-local/config.toml` (`provider`,
`searxng_url`, `tavily_api_key`, `brave_api_key`).

On Windows PowerShell, install the built binary and add the user bin directory
to `PATH` with:

```powershell
.\scripts\install.ps1
```

Use `-BinaryPath` to install a binary from another location, or `-InstallDir`
to choose a different user bin directory.

## Minimum requirements

For running the **prebuilt binary** from GitHub Releases. (Build-time
requirements — Rust, DotSlash, protoc — are in the next section.)

- **OS / CPU** — 64-bit only, and only the platforms CI ships:
  Linux x86_64, macOS on Apple Silicon, Windows x86_64. There are no
  official builds for Intel macOS, ARM Windows, ARM Linux, or 32-bit.
- **Disk** — ~230 MB for the binary (the v0.11.0 release assets
  measure 153–226 MB by platform), plus ~1 GB if you install the SystemOne shim's
  optional local engine (torch ~0.6 GB, GLiClass edge checkpoint
  256 MB — both measured; the slim shim install is numpy-only and
  needs neither),
  plus ~15 GB if you enable the Jeff-1 second head (its model weights
  in the HuggingFace cache — measured; it is off by default and
  enabled with `SYSTEMONE_JEFF1=1`).
- **Inference (the real requirement)** — grok-local needs somewhere to
  run models: LM Studio locally (OpenAI-compatible,
  `http://localhost:1234` by default) or an API key for a hosted
  provider. Model requirements are the *model's*, not the tool's: a
  35B-class local model wants tens of GB of RAM/VRAM — check the model
  card / LM Studio for the specific model before loading it. The
  tool itself is light — the model is what sizes the machine.
- **SystemOne decisions (on by default)** — the decision layer is a
  Python shim, so it needs Python >= 3.10 (per the shim's
  `requires-python`). grok-local looks for `python3.11` by default;
  override with `SYSTEMONE_PYTHON`. Auto-start is attempted on Unix
  only — on Windows start the shim yourself
  (`python -m systemone.shim`) or keep it running; grok-local probes
  port `:8765` either way and works fail-open without it. Kill
  switches: `GROK_LOCAL_SYSTEMONE=0` (decisions off),
  `SYSTEMONE_JEFF1=1` (enable the optional Jeff-1 second head — off by default).

**First run:** `grok-local onboard` walks through a requirements check,
inference setup (detects LM Studio on `:1234`), and SystemOne
decision-layer options, writing `~/.grok-local/config.toml`. It also runs automatically
the first time you launch grok-local interactively with no config file
(skip with `--skip-onboarding`, `GROK_LOCAL_SKIP_ONBOARDING=1`, or
`GROK_LOCAL_ONBOARDING=0`). Non-interactive runs accept defaults via
`--yes`; `--check` runs the requirements check only. The wizard asks for
the SystemOne shim base URL (default `http://127.0.0.1:8765`), probes its
`/healthz` and decide endpoints, and saves your choice to
`~/.grok-local/config.toml` `[systemone]` `urls` — the same setting the
runtime reads, so a custom URL (local or remote) is honored everywhere.
If the shim is unreachable the wizard says so plainly and continues in
degraded mode (decisions off, everything else working); for a remote URL it
never offers to start a local shim. Shim health is re-checked on every
launch, not just during onboarding.

## Building from source

Requirements:

- **Rust** — the toolchain is pinned by [`rust-toolchain.toml`](rust-toolchain.toml);
  `rustup` installs it automatically on first build. On a Mac, rustup adds the
  **host** triple: `aarch64-apple-darwin` on Apple Silicon (M1, M2, M3, M4, M5
  including Pro / Max / Ultra — there is no separate M5 target) or
  `x86_64-apple-darwin` on Intel. Extra Linux triples in that file are for
  Linux CI only.
- **[DotSlash](https://dotslash-cli.com)** — required so hermetic tools under
  [`bin/`](bin/) (notably [`bin/protoc`](bin/protoc)) can download and run.
  Install it and ensure `dotslash` is on your `PATH` **before** building:

  ```sh
  cargo install dotslash
  # or: prebuilt packages — https://dotslash-cli.com/docs/installation/
  /usr/bin/env dotslash --help   # sanity check
  ```

- **protoc** — proto codegen resolves [`bin/protoc`](bin/protoc) via DotSlash
  (Linux, macOS Apple Silicon, macOS Intel, Windows x64). On Windows, if the
  DotSlash wrapper cannot be executed, install `protoc` on `PATH` or set
  `$PROTOC` / `%PROTOC%` to `protoc.exe`. Windows ARM64 has no protobuf 29.3
  zip in this wrapper; use a PATH `protoc`.
- Supported build hosts: Linux (x86_64 / aarch64), **Apple Silicon macOS**
  (`aarch64-apple-darwin`, M1–M5), Intel macOS (`x86_64-apple-darwin`), and
  Windows x64. Kernel sandboxing (Landlock / Seatbelt) is Unix-only; Windows
  runs with the same process-level helpers grok-build uses there. Native Apple
  Silicon builds are preferred; a Rosetta x86_64 process is detected and the
  updater installs arm64 instead.

```sh
cargo run -p xai-grok-pager-bin              # build + launch the TUI
cargo build -p xai-grok-pager-bin --release  # release binary: target/release/grok-local
cargo check -p xai-grok-pager-bin            # fast validation
```

The binary artifact is named `grok-local` (`grok-local.exe` on Windows) so it
does not collide with an official `grok` install. Local LM Studio inference is
used at startup; xAI browser login is skipped. See the
[authentication guide](crates/codegen/xai-grok-pager/docs/user-guide/02-authentication.md).

## Documentation

Upstream Grok Build's online documentation is at
[docs.x.ai/build/overview](https://docs.x.ai/build/overview) — it covers
the base product. Where this fork differs (offline-first operation, LM
Studio inference, the SystemOne decision layer), this README and the
in-tree user guide below are the accurate reference.

The user guide ships with the pager crate:
[`crates/codegen/xai-grok-pager/docs/user-guide/`](crates/codegen/xai-grok-pager/docs/user-guide/)
— getting started, keyboard shortcuts, slash commands, configuration, theming,
MCP servers, skills, plugins, hooks, headless mode, sandboxing, and more.

## SystemOne decision layer

SystemOne is a **decision layer**, not a cost router: every task runs See >
Decide > Act, and the local SystemOne shim (`http://127.0.0.1:8765`)
makes the decisions. Typed decisions are answered by the D1
decision models served by LM Studio (**`d1-2b`** primary,
**`d1-omni-2b`** fast tier), with the local GLiClass engine
(`knowledgator/gliclass-edge-v3.0`) as the fail-open fallback —
calibrated probabilities and honest uncertainty throughout. It never chooses the main model:
the model you set is the model that runs, in every mode (since 0.10.0). The client is the embedded
`xai-grok-systemone` Rust crate, compiled into this binary — no external
adapter to wire, no config entries to add, no shim to launch by hand. If the
shim is not running, the binary starts the installed shim itself (detached,
so a session never waits on it).

What SystemOne decides for every task (headless `--single` prompts and
interactive/ACP per-turn prompts alike):

| Decision | Endpoint | How grok-local uses it |
|---|---|---|
| Effort tier | `route` | reasoning effort per task (no turn cap by default — see below) |
| Tool shortlist | `route` (`ranked_tools`) | shim-ranked ids are keep-signals; uncertain routes force the full list ("no tool pruning") |
| Which plan to run | `rank-plans` | plan-then-execute gate ranks candidate plans |
| Typed questions | `decide` | `grok-local decide` (`choice`/`noul`/`score`) |
| Choice stability | `permute` | `grok-local decide --verify` (STABLE/UNSTABLE verdict) |
| Bulk judging | `batch` | `grok-local decide --batch` (up to 32 bodies, per-item results) |

Two independent selectors, settable per session or per CLI invocation:

| Selector | Choices | Default |
|---|---|---|
| Model | a pinned model id (`auto` is accepted for compatibility but deprecated — it behaves exactly as pinned and never switches the model) | pinned |
| Thinking | `off` / `low` / `medium` / `high` / `xhigh` / `ultra` / `auto` | `auto` |

The decided tier maps to a reasoning effort — not to a loop cap.
Turn limits were removed in October 2026, after they kept killing
long-running goals: the canonical caps are effectively unlimited at
every tier, and the per-tier agent-flow policies default to 100,000
steps / 100,000 tool calls, numbers no real session reaches. What
the tier still shapes is behavior — whether subagents may spawn
(never at low, conservatively at medium/high, in parallel at
xhigh/ultra), read breadth, verification passes, and compaction
aggressiveness.

Real caps remain available when you want them: `--max-turns` /
`--reasoning-effort` on the CLI,
`GROK_LOCAL_EFFORT_<TIER>_MAX_STEPS` /
`GROK_LOCAL_EFFORT_<TIER>_MAX_TOOL_CALLS` env, or the
`[agent_flow.effort.<tier>]` config table.

Headless: the decided effort applies only when `--reasoning-effort`
was not passed explicitly. Interactive: the decided effort auto-tunes
each turn unless you explicitly set one (then the decider stands
down — explicit wins). An explicit `--max-turns` is honored in both
modes; nothing else imposes one. Under `thinking=auto` the decider picks the
effort per task and may reach `xhigh`/`ultra` for heavy work; a pinned
level (`/thinking high`, `--thinking low`) applies instead. The model is never the decider's to change: `model_selection` is
pinned, route records carry no model verdict under any mode, and shim
responses that still carry model picks or rankings are ignored.
`model=auto` (`/model auto`, `--model auto`) remains parseable for
compatibility but is deprecated and behaves exactly like pinned — the
configured model runs, with a one-time deprecation note in the log.
Nothing in the decision layer ever loads or unloads a model either.

Uncertain routes are first-class: the decider bumps effort one level,
records a second opinion (agree/disagree + tier), and skips tool scoring —
grok-local honors all three (effort applies, pruning stands down, `/systemone`
shows the `UNCERTAIN` marker with the second opinion).

Fail-open always: a shim outage or error leaves the session exactly as if
deciding did not exist. One greppable `systemone: …` line on stderr proves
what was decided (source, tier, effort, max_turns, confidence, uncertain,
second_opinion). Route-store failures are traced (never silent), and a
sticky `router:down` suffix in the status line tells you at a glance when
the shim is unreachable.

`/systemone` (slash command) prints live decision diagnostics: shim health,
last decision (tier/effort/confidence/model/uncertainty/second opinion),
and any recorded error — the fastest way to check what the decider is
doing mid-session.

Kill-switches (env wins over `~/.grok-local/config.toml` `[systemone]`):

| Env | Effect |
|---|---|
| `GROK_LOCAL_SYSTEMONE=0` | Disable all decision behavior |
| `GROK_LOCAL_SYSTEMONE_NO_AUTOSTART=1` | Probe only; never start the shim |
| `GROK_LOCAL_SYSTEMONE_PRUNE=1` | Opt in to conservative MCP pruning |

The selectors are also settable via env: `GROK_LOCAL_SYSTEMONE_THINKING`
(`off|low|medium|high|xhigh|ultra|auto`) and
`GROK_LOCAL_SYSTEMONE_MODEL_SELECTION` (`auto|pinned`; `auto` is deprecated and behaves as `pinned`) — env wins over the
config file, same precedence as the kill-switches above.
`GROK_LOCAL_SYSTEMONE_COST_BIAS` (`economy|balanced|quality`, or the
`cost_bias` config key) steers the router toward cheaper or stronger tiers;
unset means the shim default (`balanced`).

The router is the upstream SystemOne shim
(`https://github.com/Franzferdinan51/SystemOne`, 0.2.0+), installed to
`$SYSTEMONE_RELEASE_DIR` (else `~/systemone-release`) by
`scripts/install.sh` and refreshed on every reinstall. It serves route,
plan ranking (`POST /v1/systemone/rank-plans`), typed decisions
(`POST /v1/systemone/decide`), the permutation probe
(`POST /v1/systemone/permute`), and the Jev/SGLang/JEV decision dialects.
Its judge engine follows `SYSTEMONE_ENGINE`
(`auto|local|sglang|jevk5|onnx|jev|kev|clef`); set `JEV_URL`,
`SGLANG_BASE_URL`, `JEVK5_BASE_URL`, or `KEV_BASE_URL` to judge through a
remote model instead of local weights. `clef` runs Cloudflare's
clef/clef-flash weights locally (multimodal, beats Jev on most
agent/tool benchmarks); it needs `pip install "systemone[clef]"` in the
release dir first, plus `CLEF_MODEL_ID` (default
`Cloudflare/clef-flash`) when the 27B is wanted.

### Decision engine (SystemOne)

The decision engine behind the shim is **SystemOne**: a **Jev-style**
typed-decision layer — the "tiny decides, big works" split. The D1
models answer in a single readout with *scored* decisions: per-tier
probabilities, top-1/top-2 margins, and an uncertainty flag; the local
GLiClass checkpoints answer the same way when D1 is unreachable. The
scores are calibrated (temperature/Platt fitting), then drive tier,
effort, tool/MCP relevance ranking, and `rank-plans` plan ranking.
Advisory-only, fail-open: a down or slow shim changes nothing about
the session. The engine lives in the Python
shim (`python -m systemone.shim`, `http://127.0.0.1:8765`) that this binary
auto-starts.

**Jeff-1 second decision head.** The shim's second head is
**[Jeff-1](https://huggingface.co/GestaltLabs/Jeff-1)** (GestaltLabs,
Apache 2.0) — an open-weight model (LoRA on
[Qwen3-4B-Instruct-2507](https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507))
trained for Jev-compatible typed decisions (`choice`, `score`, `noul`);
published model-card metrics: accuracy 0.8183, macro-F1 0.7789, Brier
0.2839, ECE 0.0807. When enabled, `rank-plans` blends Jeff-1's
P(plan succeeds | task) 50/50 with the primary score, and *uncertain*
routes record an advisory `jeff1_second_opinion` — the routed tier is
never changed by it. Certain routes never touch Jeff-1 (trivial tasks
stay on the fast path). It runs as a sidecar process (`:8079`) and is
**off by default** — enable it with `SYSTEMONE_JEFF1=1`; it fails open
when down or slow. It
never loads, unloads, switches, or competes with your loaded model — it
runs beside the session, never on the model's serving path.

`ranked_tools` from the shim drives MCP/server suggestions (shim-ranked
provenance). There is no `ranked_models`: the shim no longer emits one,
and the client drops the key if an older shim still sends it.

### `grok-local decide`

Ask the SystemOne decision engine a typed question directly — choice ("pick
a label"), noul ("yes/no with calibrated uncertainty"), or score ("pick a
level"):

```sh
grok-local decide "should I rewrite this module?" \
  --criterion keep="leave the code as-is" \
  --criterion rewrite="rewrite it cleanly" \
  --state "module is 800 lines, lightly tested"
grok-local decide "is this worth doing?" --type noul --state "the task description"
grok-local decide --type score --criterion bad --criterion okay --criterion great --json
```

Unlike agent-flow routing this command is **not** fail-open: a down shim, a
disabled router, or a rejected request surfaces as a clear error with a
non-zero exit (the configured shim endpoint is named in the error, so a
custom remote URL is reported as-is). Confidence/temperature conventions are
adapted from [Mapika/decider](https://github.com/Mapika/decider)
(Apache 2.0).

## Context meter

Once per turn, the model sees its own meter. Before the sampler runs,
the previous turn's real context usage — tokens used, the context
window, the percent full, and how many times the harness has
compacted the session — is pushed into the conversation as a short
system reminder, e.g. `Context meter: 41203 of 128000 tokens used
(32% of the context window) after the last turn.` The numbers come
from the same session-signals snapshot behind the pager's context
display; the line is skipped on the first turn (no usage report yet)
and in subagent sessions. A model that can see its own context
pressure can pace itself, summarize early, or ask for a trim instead
of being compacted blind.

> **Credit:** the model-facing meter is adapted from
> [microsoft/FreeHand](https://github.com/microsoft/FreeHand)
> (MIT License, Copyright (c) Microsoft Corporation), whose harness
> shows the model its own per-turn meter for the same reason. The
> implementation here is original to this fork; the design is theirs,
> and it is a good one.

## Repository layout

| Path | Contents |
|------|----------|
| `crates/codegen/xai-grok-pager-bin` | Composition-root package; builds the `grok-local` binary |
| `crates/codegen/xai-grok-pager` | The TUI: scrollback, prompt, modals, rendering |
| `crates/codegen/xai-grok-shell` | Agent runtime + leader/stdio/headless entry points |
| `crates/codegen/xai-grok-tools` | Tool implementations (terminal, file edit, search, ...) |
| `crates/codegen/xai-grok-workspace` | Host filesystem, VCS, execution, checkpoints |
| `crates/codegen/...` | The rest of the CLI crate closure (config, MCP, markdown, sandbox, ...) |
| `crates/common/`, `crates/build/`, `prod/mc/` | Small shared leaf crates pulled in by the closure |
| `third_party/` | Vendored upstream source (Mermaid diagram stack) — see below |

> [!IMPORTANT]
> The root `Cargo.toml` (workspace members, dependency versions, lints,
> profiles) is **generated** — treat it as read-only. Prefer editing per-crate
> `Cargo.toml` files.

## Development

```sh
cargo check -p <crate>        # always target specific crates; full-workspace builds are slow
cargo test -p xai-grok-config # per-crate tests
cargo clippy -p <crate>       # lint config: clippy.toml at the repo root
cargo fmt --all               # rustfmt.toml at the repo root
```

> [!NOTE]
> The `xai-grok-shell` turn-loop/retry tests run under a paused Tokio clock
> and need headroom above the fork's 2s local connect timeout (see
> `GROK_CONNECT_TIMEOUT_SECS` in `xai-grok-sampler`):
>
> ```sh
> GROK_CONNECT_TIMEOUT_SECS=10 cargo test -p xai-grok-shell --features test-support
> ```

## Contributing

> [!NOTE]
> External contributions are not accepted. See [`CONTRIBUTING.md`](CONTRIBUTING.md).

## License

First-party code in this repository is licensed under the **Apache License,
Version 2.0** — see [`LICENSE`](LICENSE).

Third-party and vendored code remains under its original licenses. See:

- [`THIRD-PARTY-NOTICES`](THIRD-PARTY-NOTICES) — crates.io / git dependencies,
  bundled UI themes, and **in-tree source ports** (including openai/codex and
  sst/opencode tool implementations)
- [`crates/codegen/xai-grok-tools/THIRD_PARTY_NOTICES.md`](crates/codegen/xai-grok-tools/THIRD_PARTY_NOTICES.md)
  — crate-local notice for the codex and opencode ports (license texts +
  Apache §4(b) change notice)
- [`third_party/NOTICE`](third_party/NOTICE) — vendored Mermaid-stack index
