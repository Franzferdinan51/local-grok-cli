# Grok Local 0.12.6

- Model-managed context: the model can now ask for its own context to be compacted with the new `trim_context` tool. When the conversation is carrying material it no longer needs — dead-end exploration, bulky tool output it already extracted the value from, superseded plans — the model calls the tool, and the harness runs the existing compaction (summarize the earlier turns) at the next sampling point with the trigger recorded as `model_requested`. The threshold auto-compact stays in place underneath as the safety net; this is the model steering the same engine, not a second compaction path. One call produces at most one compaction, and a request is dropped (logged) when compaction is suppressed for the session.

# Grok Local 0.12.5

- Blocked headless runs now exit non-zero. A headless -p run whose prompt the shell blocks (the configured default model missing from the local catalog, an allowlist denial, or a models-endpoint block) produced no turn yet still exited 0; since 0.12.4 it prints the block reason to stderr, and it now also exits with code 69 (sysexits EX_UNAVAILABLE) so scripts can tell a blocked run apart from a successful run and from a crash. Genuine model auto-switch notices and successful runs still exit 0, and interactive behavior is unchanged.

# Grok Local 0.12.4

- Headless mode now prints prompt-block reasons: when the shell blocks a prompt (for example the configured default model is missing from the local catalog, an allowlist denial, or a models-endpoint block), the block arrives as a model-auto-switched notice that the interactive UI renders but headless `-p` used to drop — a blocked headless run exited 0 silently with an empty turn and no reason anywhere. Headless now decodes that notice and prints its reason to stderr (stdout stays machine-clean for json output), and genuine model auto-switch notices are surfaced the same way instead of being dropped.

# Grok Local 0.12.3

- Empty local catalog no longer swaps in a different model: when the configured default names a model the local LM Studio catalog does not list (for example because LM Studio is not running, so discovery comes back empty), grok-local used to silently run the session on the first custom [model.*] entry instead. The requested model is now kept, and the prompt is blocked with a plain message: default model "<id>" not found in the local catalog (is LM Studio running?). A default that names a custom [model.*] entry still works with an empty catalog, since it carries its own endpoint.

# Grok Local 0.12.2

- Context window now tracks the model's real loaded size: sessions re-read the local LM Studio catalog as they run and adopt the loaded context length (in either direction) when it differs from the session-start snapshot. Before, a model loaded after the snapshot kept the catalog maximum (for example 1048576 for a 256000 load), so the meter showed ~12% while the backend enforced 256000, the session hit the context limit, and auto-compact fired far too early. A context window set explicitly in config is never overridden.

# Grok Local 0.12.1

- /rewind picker gains file undo: the confirm step now offers the rewind mode — Conversation and files (the full rewind, listed first), Conversation only, or Files only — and executes the chosen mode. Before, the picker hardcoded conversation-only, so file changes were never reverted from the TUI even though the shell supported the other modes. "Don't ask again" still turns the confirm step off, and with it off a picker selection now runs the full rewind. A files-only rewind leaves the conversation and its scrollback untouched, and the completion message reports what was actually reverted (conversation, files, or both).

# Grok Local 0.12.0

- HTML session export (FreeHand port): `grok-local export <session-id> --format html` writes a single self-contained HTML file of the session transcript — same User / Assistant / Tools sectioning as the Markdown export, inline CSS with light and dark schemes, no scripts, no external resources. Transcript content is escaped end-to-end and raw HTML inside a transcript renders as text, so an exported file can be shared or archived without carrying live markup from the conversation. Default Markdown export unchanged.

# Grok Local 0.11.5

- Auto-compact now records which path fired it (threshold, preflight overflow, backend-error metadata, error-text fallback, model switch) in the compaction record and log, and the error-text fallback only compacts when the local estimate is at least 50% of the session window — a backend context error alone no longer compacts a session that is nowhere near full.

# Grok Local 0.11.4

- Sessions on LM Studio models now use the context length the model is actually loaded at, not the catalog maximum. LM Studio reports both (a Qwen4 build catalogued at 1,048,576 was loaded at 128,000); grok-local read only the maximum, so the header percentage, the auto-compact threshold, and output budgeting all ran against a window eight times the real one — long sessions truncated at a displayed ~12% full, and one compaction fired at a displayed 7% that was really 59%. Discovery now reads loaded_context_length and the effective window follows it whenever the model is loaded; not-loaded models keep the catalog maximum.

# Grok Local 0.11.3

- Fixes the Settings decision-model picker listing chat models instead of the D1 family: LM Studio tags decision models with a dedicated type that the chat catalog deliberately filters out, so the picker (which read the chat catalog) never showed d1-2b, d1-omni-2b, d1-3b, or d1-omni-600m, and its save check would have rejected them anyway. Discovery now collects decision models alongside the catalog, they travel on the session model state's meta, and the picker resolves and saves against its own decision-only list. The chat model picker is unchanged.

# Grok Local 0.11.2

- Fixes 0.11.1's parked-signal grace panicking on its first real stop signal: the headless signal watcher's Tokio runtime was built with timers disabled, and the new 10-second grace sleep is the first timer that runtime ever used, so a mid-turn SIGTERM aborted the process instead of exiting gracefully. Caught by the live SIGTERM proof of the 0.11.1 build; the watcher runtime now enables timers, with a regression test that drives a parked signal through the real watcher thread.

# Grok Local 0.11.1

- Headless (-p) runs now honor a stop signal even when a turn is wedged: a signal that arrives mid-turn parks for the turn's cleanup, but only for a bounded 10-second grace -- a second signal or the grace expiring exits with the signal's code. Previously the park was unbounded, so a run stuck on a silent backend stream (idle timeout still minutes away) ignored a harness timeout's single SIGTERM and had to be SIGKILLed by hand.

# Grok Local 0.11.0

- FreeHand port: the model-facing context meter. Once per turn the model receives a one-line system reminder with its own context usage after the last turn — tokens used, context window, percent full, and compaction count when the harness has compacted — fed by the session signals snapshot (the same numbers behind the pager's context display). Skipped until a real usage report exists and in subagent sessions. Purpose: a model that can see its context pressure can manage it, instead of being compacted blind.

# Grok Local 0.10.0

- P0-3: the decision layer never chooses the main model. Removed from the SystemOne route decision: the router's `model_id` pick, the `ranked_models` expected-utility ranking, `best_value_model` / `auto_model_pick`, the per-turn auto-application in the session, and the headless `--model auto` override. Shim responses carrying those keys are now ignored. Route records and evidence lines carry no model verdict under any mode (regression-tested). `model_selection = "auto"` stays parseable for compatibility but behaves exactly like `pinned`, with a one-time deprecation note in the log. What the decision layer still decides: tier, reasoning effort, loop caps, tool/MCP ranking and pruning, plan ranking, second opinions, and its own D1 tier call.

# Grok Local 0.9.1

- Web search connection fields in Settings: alongside the provider picker, the SearXNG address (`searxng_url`), Tavily API key (`tavily_api_key`), and Brave API key (`brave_api_key`) are now editable text fields in Settings -> Agent. They write the same `[toolset.web_search]` section of config.toml; clearing a field removes the key, and the save toast never echoes API keys.

# Grok Local 0.9.0

- Web search provider settings: the web_search tool can now use SearXNG at a configured address, Tavily, or Brave. Set them in Settings -> Agent -> "Web search provider", or in config.toml under `[toolset.web_search]` (`provider`, `searxng_url`, `tavily_api_key`, `brave_api_key`). The `SEARXNG_URL` env var still wins over the config address. Before this, the SearXNG address was compiled in as `http://127.0.0.1:8888` with no config or settings surface, so a SearXNG server on another machine could not be used at all.
- Also fixed: the settings test harnesses gained the missing arms for the `decision_enabled` / `decision_model` settings, so the settings suites are green again.

# Grok Local 0.8.0

- Anti doom-looping for local models: upstream recovery only acted on server-reported repetition triggers, which LM Studio never sends. The chat-completions sampler now detects tail repetition in the reasoning stream itself and aborts with the same doom-loop failure the session recovery already handles — the looping attempt is discarded and resampled within the existing `[doom_loop_recovery]` budget (default on; `enabled`, `max_threshold`, `max_retries`, `window_tokens` apply as before).

# Grok Local 0.7.1

- Fixed the pinned model being second-guessed: with `model_selection = "pinned"`, SystemOne no longer records or displays a model advisory or ranking — no model verdict is emitted at all.
- Fixed subagent model selection under a pin: subagents and workflow agents always inherit the pinned session model; the subagent tool no longer offers a model choice, and explicit model picks are rejected.

# Grok Local 0.7.0

- SystemOne decision layer release: D1 effort allocation with in-loop `/decide` tiebreaks, `model_selection` pinning, and routed thinking (set `thinking = "auto"` to let routed effort apply). Offline-first: no xAI login, telemetry, or remote fetch.
- Startup, `--version`, and `/session-info` show Grok Local and Grok Build versions together.
- `grok-local update` installs our GitHub releases; `grok-local update --upstream` overlay-merges xai-org/grok-build without replacing LM Studio, SearxNG, or `~/.grok-local`.

# Grok Local 0.4.10

- Synced with grok-build 1.0.38 (agent profiles on resume, daemon workflows and memory tools, session directory across machines, plus upstream fixes). LM Studio inference, SearxNG search, `~/.grok-local` isolation, and the `grok-local` binary name are unchanged.
- Carried uncommitted local work into the sync: cross-host SearxNG tailnet docs and regression coverage, and local catalog wait/refresh handling on auth change.

# Grok Local 0.4.9

- Added `LM_STUDIO_API_KEY` environment variable support for token-protected LM Studio servers. When set, the value is used as the Bearer token for both model discovery and chat completions. When unset or blank, falls back to the default `lm-studio` token for backward compatibility with unprotected instances.
- Fixed VTE shortcut handling and local reasoning-effort controls.

# Grok Local 0.4.8

- Fixed internal updater activation and rollback paths to manage `grok-local` separately from the official `grok` command.

# Grok Local 0.4.7

- Added a safe installer that installs only `grok-local` and leaves the official `grok` command unchanged.

- Added pre-install safety checks: SHA-256 verification, free-space validation, update locking, executable health checks, atomic replacement, previous-binary backups, rollback support, release-note preview, and dry-run support.

- Fixed the local fork startup update prompt so it no longer offers an xAI upstream version or routes `Ctrl+U` through the upstream installer.

- Auto-update now keeps xAI upstream checks separate from local fork releases. `grok-local` automatically updates only from the local fork, while upstream source changes remain available through `grok-local update --upstream`.

## Features

- Startup, `--version`, and `/session-info` show **Grok Local** and **Grok Build** versions together.
- `grok-local update` installs binaries from [Franzferdinan51/local-grok-cli releases](https://github.com/Franzferdinan51/local-grok-cli/releases).
- `grok-local update --upstream` overlay-merges [xai-org/grok-build](https://github.com/xai-org/grok-build) without replacing LM Studio, SearxNG, `~/.grok-local`, or the `grok-local` name.
- Welcome changelog lists Grok Local notes first, then the current Grok Build notes.
