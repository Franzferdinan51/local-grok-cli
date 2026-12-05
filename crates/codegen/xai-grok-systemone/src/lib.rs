//! Native SystemOne routing for grok-local.
//!
//! This crate bakes the SystemOne "speed stack" dispatcher directly into the
//! Rust binary so it works out-of-the-box with zero manual setup: no external
//! Python adapter to wire, no config entries to add, no shim to launch by hand.
//!
//! What it does, per task:
//! - [`ensure_router`]: probes `http://127.0.0.1:8765/healthz`; if the router is
//!   down it starts the SystemOne shim itself (detached, lock-guarded).
//! - [`route_for_task`]: POSTs the task to the router and maps the returned
//!   tier to a reasoning effort and loop caps, mirroring the semantics of the
//!   `grok-local-acp-adapter` v0.5.2 (`integrations/grok-local-acp-adapter/`).
//! - [`suggest_mcp_servers`] / [`prune_allowlist`]: route-driven MCP server
//!   suggestions, with conservative opt-in pruning.
//!
//! # Decision surfaces (Phase 3)
//!
//! Newer shims attach a scored surface to the route: `uncertain`, `margin`,
//! `calibrated_probabilities`,
//! advisory), `ranked_tools` with `tool_scoring` (`"full"` | `"skipped"`).
//! - [`RouteDecision::uncertain`] disables pruning unconditionally.
//! - [`RouteDecision::has_shim_tool_ranking`]: when true, the shim's ranked
//!   tools drive MCP/server suggestions (see
//!   [`suggest::suggestions_from_ranked_tools`]).
//! - [`rank_plans`] scores candidate plans via `POST /v1/systemone/rank-plans`
//!   (advisory, fail-open).
//!
//! Older shims omit these keys: absence is "not present", never an error.
//!
//! # Thinking levels (v0.5.1)
//!
//! [`ThinkingMode`] is the user's thinking setting: `Auto` (the router picks
//! the effort per task, and may reach `XHigh`/`Ultra` for heavy work) or a
//! pinned level (`Off | Low | Medium | High | XHigh | Ultra`). [`ModelSelection`]
//! (`Auto | Pinned`) is a fully independent control: the two never influence
//! each other. The routing layer only *resolves* these settings to concrete
//! values; all UI lives outside this crate (kept deliberately separate so the
//! agent-flow work can build on this layer without touching UI code).
//!
//! # Fail-open contract
//!
//! Every public entry point is infallible from the caller's perspective: if the
//! router is unreachable, errors, times out, or is disabled, the caller gets a
//! default decision and the session proceeds exactly as if routing did not
//! exist. Nothing here may break a session.
//!
//! # Kill-switches
//!
//! - `GROK_LOCAL_SYSTEMONE=0` (also `false`/`off`/`no`): disables ALL routing
//!   behavior — no probe, no shim start, no route call, no pruning.
//! - `GROK_LOCAL_SYSTEMONE_NO_AUTOSTART=1`: probe only, never start the shim.
//! - `GROK_LOCAL_SYSTEMONE_PRUNE=1`: opts in to conservative MCP pruning
//!   (off by default).
//! - `~/.grok-local/config.toml` `[systemone]` section: `enabled`, `urls`,
//!   `timeout_secs`, `default_effort`, `auto_start_shim`, `shim_port`,
//!   `prune_mcp_servers`, `prune_min_confidence`, `thinking`, `model_selection`.
//!
//! # Model selection
//!
//! The router's model pick (`model_id`) and the expected-utility ranking
//! model picks are never applied: the decision layer does not choose models (P0-3). The old ranked-models surface was removed; earlier text said it could drive selection **only** when the user
//! opted into [`ModelSelection::Auto`] — and only for ids that resolve
//! against the caller's model catalog (explicit user configuration always
//! wins; unknown ids keep the current model; fail-open throughout).
//! The standing no-unload rule — never unload a model the user loaded
//! themselves — is enforced because this crate has no load/unload code
//! path at all: model selection names a model for the caller to route
//! inference to, exactly like a user-typed model id.

pub mod config;
pub mod decide;
pub mod records;
pub mod route;
pub mod shim;
pub mod state;
pub mod suggest;

pub use config::SystemOneConfig;
pub use decide::{
    BatchItemResult, BatchResults, DecideDecision, DecideError, DecideType, PermuteRun,
    PermuteVerdict, batch, decide, permute,
};
pub use records::{record_decide_decision, record_route_decision};
pub use route::{
    DEFAULT_DECISION_MODEL, DEFAULT_FAST_MODEL, Effort, ModelSelection, PlanInput, PlanRanking,
    RankedTool, RouteDecision, RouteSource, SecondOpinion, ThinkingMode, Tier, rank_plans,
    route_for_task,
};
pub use shim::{RouterStatus, ensure_router};
pub use state::LastRoute;
pub use suggest::{
    McpServerInfo, ServerSuggestion, inventory_from_config, prune_allowlist,
    suggest_and_maybe_prune, suggest_mcp_servers, suggestion_detail, suggestions_from_ranked_tools,
};
