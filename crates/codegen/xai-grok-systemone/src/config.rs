//! Configuration for native SystemOne routing.
//!
//! Sources, in increasing precedence:
//! 1. Built-in defaults (mirror the `grok-local-acp-adapter` v0.5.2 `[speed]` defaults).
//! 2. `~/.grok-local/config.toml` `[systemone]` section.
//! 3. Environment variables (the kill-switches live here and always win).
//!
//! Fail-open: any unreadable file or unparsable value is ignored and the
//! default is kept. A bad config must never break a session.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::route::{Effort, ModelSelection, ThinkingMode};

/// Master kill-switch. `0`/`false`/`off`/`no` (case-insensitive) disables ALL
/// SystemOne behavior: no probe, no shim start, no route call, no pruning.
pub const ENV_KILL_SWITCH: &str = "GROK_LOCAL_SYSTEMONE";
/// Opt-in conservative MCP pruning: `1`/`true`/`on`/`yes` enables it.
pub const ENV_PRUNE: &str = "GROK_LOCAL_SYSTEMONE_PRUNE";
/// Comma-separated router URLs; overrides the config file.
pub const ENV_URLS: &str = "GROK_LOCAL_SYSTEMONE_URLS";
/// Router HTTP timeout, in seconds.
pub const ENV_TIMEOUT_SECS: &str = "GROK_LOCAL_SYSTEMONE_TIMEOUT_SECS";
/// `1`/`true`: probe the router but never start the shim automatically.
pub const ENV_NO_AUTOSTART: &str = "GROK_LOCAL_SYSTEMONE_NO_AUTOSTART";
/// Override the shim release directory (default: `$SYSTEMONE_RELEASE_DIR`, then
/// `~/systemone-release`).
pub const ENV_RELEASE_DIR: &str = "SYSTEMONE_RELEASE_DIR";
/// Override the Python interpreter used to launch the shim (default: `python3.11`).
pub const ENV_PYTHON: &str = "SYSTEMONE_PYTHON";
/// Override the thinking level (`off|low|medium|high|xhigh|ultra|auto`).
/// Highest precedence after the kill-switch: lets one-shot invocations pin
/// thinking without touching the config file.
pub const ENV_THINKING: &str = "GROK_LOCAL_SYSTEMONE_THINKING";
/// Override the model selection (`auto|pinned`). Same precedence as
/// [`ENV_THINKING`].
pub const ENV_MODEL_SELECTION: &str = "GROK_LOCAL_SYSTEMONE_MODEL_SELECTION";
/// Cost bias sent on route requests (`economy|balanced|quality`).
/// Unset/blank/invalid means "let the shim default" (`balanced`).
pub const ENV_COST_BIAS: &str = "GROK_LOCAL_SYSTEMONE_COST_BIAS";
/// `0`/`false`/`off`/`no` (case-insensitive) disables the Jeff-1 second
/// decision head: the `:8079` fallback endpoint is dropped and routing is
/// GLiClass-only. `1`/`true`/`on`/`yes` (or unset) keeps it on.
pub const ENV_JEFF1: &str = "SYSTEMONE_JEFF1";

/// Default router endpoint: the local SystemOne shim. The `:8079` decision
/// sidecar answers typed decisions (`/v1/systemone/decide`), not route calls,
/// so it is never a route fallback — `jeff1_enabled` is kept for API
/// compatibility and ignored here.
fn default_urls(_jeff1_enabled: bool) -> Vec<String> {
    vec!["http://127.0.0.1:8765/v1/systemone/route".to_string()]
}

#[derive(Debug, Clone)]
pub struct SystemOneConfig {
    /// Master switch. When false, [`SystemOneConfig::routing_active`] is false
    /// and callers must skip routing entirely.
    pub enabled: bool,
    /// Router endpoints, tried in order.
    pub urls: Vec<String>,
    /// Per-request HTTP timeout.
    pub timeout: Duration,
    /// Effort used when the router is unreachable (fail-open) or returns no tier.
    pub default_effort: Effort,
    /// When true and the router is down, start the shim automatically.
    pub auto_start_shim: bool,
    /// Port the shim is probed/started on.
    pub shim_port: u16,
    /// Opt-in: prune the per-session MCP server list to the route's suggestions.
    pub prune_mcp_servers: bool,
    /// Minimum route confidence for pruning to engage.
    pub prune_min_confidence: f64,
    /// Thinking-level setting: `Auto` (router decides per task) or a pinned
    /// level. Fully independent from [`SystemOneConfig::model_selection`].
    pub thinking: ThinkingMode,
    /// Model-selection setting: `Auto` (SystemOne picks per task — advisory
    /// only, the session never switches) or `Pinned` (use the session's
    /// active model). Fully independent from [`SystemOneConfig::thinking`].
    pub model_selection: ModelSelection,
    /// Jeff-1 second decision head. When false, the `:8079` fallback
    /// endpoint is dropped (unless `urls` were explicitly customized) and
    /// routing is GLiClass-only. Env: `SYSTEMONE_JEFF1`.
    pub jeff1_enabled: bool,
    /// Cost bias for `/v1/systemone/route` (`economy|balanced|quality`).
    /// `None` omits the key and the shim defaults to `balanced`.
    /// Env: `GROK_LOCAL_SYSTEMONE_COST_BIAS`; config file: `cost_bias`.
    pub cost_bias: Option<String>,
    /// Decision model for the SystemOne routing layer (D1 team).
    /// D1 handles routing decisions; the main model executes.
    /// Env: SYSTEMONE_DECISION_MODEL; config: decision_model.
    pub decision_model: String,
    /// Fast fallback decision model. Env: SYSTEMONE_FAST_DECISION_MODEL.
    pub fast_decision_model: String,
}

impl Default for SystemOneConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            urls: default_urls(true),
            timeout: Duration::from_secs(3),
            // Fail-open effort mirrors grok-local's own default_reasoning_effort.
            default_effort: Effort::High,
            auto_start_shim: true,
            shim_port: 8765,
            prune_mcp_servers: false,
            prune_min_confidence: 0.85,
            thinking: ThinkingMode::Auto,
            model_selection: ModelSelection::Pinned,
            jeff1_enabled: true,
            cost_bias: None,
            decision_model: crate::route::DEFAULT_DECISION_MODEL.to_string(),
            fast_decision_model: crate::route::DEFAULT_FAST_MODEL.to_string(),
        }
    }
}

/// Normalize a cost-bias value: lowercase `economy|balanced|quality`, else `None`.
pub fn normalize_cost_bias(raw: &str) -> Option<String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "economy" | "balanced" | "quality" => Some(raw.trim().to_ascii_lowercase()),
        _ => None,
    }
}

impl SystemOneConfig {
    /// Load from defaults + `$GROK_HOME/config.toml` `[systemone]` + env.
    pub fn load() -> Self {
        Self::load_from(&xai_dirs::grok_home())
    }

    /// Load with an explicit grok home (used by tests).
    pub fn load_from(grok_home: &Path) -> Self {
        let mut cfg = Self::default();
        let path = grok_home.join("config.toml");
        // NOTE: a full document must parse as `toml::Table`; `Value::from_str`
        // only parses a single TOML value and rejects `[section]` headers.
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(table) = text.parse::<toml::Table>()
            && let Some(section) = table.get("systemone")
        {
            cfg.apply_toml(section);
        }
        cfg.apply_env();
        // Jeff-1 must be resolved before urls are finalized: disabling it
        // drops the `:8079` fallback unless the user set custom urls.
        cfg.reconcile_jeff1_urls();
        cfg
    }

    /// Keep `urls` consistent with `jeff1_enabled` when the URL list is still
    /// one of the defaults: disabling Jeff-1 drops the `:8079` fallback.
    /// Explicit custom URLs are never rewritten.
    fn reconcile_jeff1_urls(&mut self) {
        if self.urls == default_urls(true) || self.urls == default_urls(false) {
            self.urls = default_urls(self.jeff1_enabled);
        }
    }

    /// True when routing should run at all. The single gate callers check.
    pub fn routing_active(&self) -> bool {
        self.enabled && !self.urls.is_empty()
    }

    /// Path of the config file this was loaded from (for diagnostics).
    pub fn config_path() -> PathBuf {
        xai_dirs::grok_home().join("config.toml")
    }

    /// Persist a thinking-level setting to `[systemone] thinking` in the
    /// config file (read-modify-write; other keys preserved). Fail-open:
    /// returns `false` on any IO/parse error, `true` on success.
    pub fn save_thinking(mode: ThinkingMode) -> bool {
        Self::save_systemone_key("thinking", mode.as_str(), "save_thinking")
    }

    /// Persist a model-selection setting to `[systemone] model_selection`.
    /// Fail-open: returns `false` on any IO/parse error, `true` on success.
    pub fn save_model_selection(sel: ModelSelection) -> bool {
        Self::save_systemone_key("model_selection", sel.as_str(), "save_model_selection")
    }

    /// Persist the decision-model setting to `[systemone] decision_model`.
    /// Fail-open: returns `false` on any IO/parse error, `true` on success.
    pub fn save_decision_model(model: &str) -> bool {
        Self::save_systemone_key("decision_model", model, "save_decision_model")
    }

    /// Persist the master decision-layer switch to `[systemone] enabled`
    /// (the same flag the env kill-switch drives; [`Self::routing_active`]
    /// gates every decide/route/suggest entry point on it). Audited like
    /// every other `[systemone]` write. Fail-open.
    pub fn save_enabled(enabled: bool) -> bool {
        Self::save_systemone_key_at_with_source(
            &xai_dirs::grok_home(),
            "enabled",
            toml::Value::Boolean(enabled),
            "save_enabled",
        )
    }

    fn save_systemone_key(key: &str, value: &str, source: &str) -> bool {
        Self::save_systemone_key_at_with_source(
            &xai_dirs::grok_home(),
            key,
            toml::Value::String(value.to_string()),
            source,
        )
    }

    /// Persist a `[systemone]` string key (read-modify-write; other keys
    /// preserved) against an explicit grok home. Used by tests and the
    /// onboarding wizard. Fail-open: `false` on any IO/parse error.
    pub fn save_systemone_key_at(home: &Path, key: &str, value: toml::Value) -> bool {
        Self::save_systemone_key_at_with_source(home, key, value, "save_systemone_key_at")
    }

    /// Like [`SystemOneConfig::save_systemone_key_at`], but records
    /// `source` (the trigger: which command/flow asked for the write) in
    /// the config-changes audit log. Pin/default changes must never be
    /// silent again (P0-2): every change of a `[systemone]` key through
    /// this writer lands in `<home>/config-changes.log` with its old
    /// value, new value, and trigger.
    pub fn save_systemone_key_at_with_source(
        home: &Path,
        key: &str,
        value: toml::Value,
        source: &str,
    ) -> bool {
        let path = home.join("config.toml");
        if let Some(parent) = path.parent()
            && std::fs::create_dir_all(parent).is_err()
        {
            return false;
        }
        let mut table: toml::Table = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| t.parse().ok())
            .unwrap_or_default();
        let section = table
            .entry("systemone".to_string())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        let old_value = section.get(key).cloned();
        if let Some(map) = section.as_table_mut() {
            map.insert(key.to_string(), value.clone());
        } else {
            return false;
        }
        let text = table.to_string();
        // Write atomically-ish: temp file + rename, so a crash can't corrupt
        // the user's config.
        let tmp = path.with_extension("toml.tmp");
        if std::fs::write(&tmp, text).is_err() {
            return false;
        }
        let ok = std::fs::rename(&tmp, &path).is_ok();
        if ok && old_value.as_ref() != Some(&value) {
            append_config_audit(
                home,
                &format!("systemone.{key}"),
                old_value.as_ref(),
                &value,
                source,
            );
        }
        ok
    }

    /// Persist a `[systemone]` boolean key (same fail-open contract as
    /// [`SystemOneConfig::save_systemone_key_at`]).
    pub fn save_systemone_bool_at(home: &Path, key: &str, value: bool) -> bool {
        Self::save_systemone_key_at(home, key, toml::Value::Boolean(value))
    }

    fn apply_toml(&mut self, section: &toml::Value) {
        let get = |key: &str| section.get(key);
        if let Some(v) = get("enabled").and_then(toml::Value::as_bool) {
            self.enabled = v;
        }
        if let Some(urls) = get("urls").and_then(toml::Value::as_array) {
            let parsed: Vec<String> = urls
                .iter()
                .filter_map(toml::Value::as_str)
                .map(str::to_string)
                .collect();
            if !parsed.is_empty() {
                self.urls = parsed;
            }
        }
        if let Some(secs) = get("timeout_secs").and_then(toml::Value::as_integer)
            && secs > 0
        {
            self.timeout = Duration::from_secs(secs as u64);
        }
        if let Some(effort) = get("default_effort")
            .and_then(toml::Value::as_str)
            .and_then(Effort::parse)
        {
            self.default_effort = effort;
        }
        if let Some(v) = get("auto_start_shim").and_then(toml::Value::as_bool) {
            self.auto_start_shim = v;
        }
        if let Some(port) = get("shim_port").and_then(toml::Value::as_integer)
            && (1..=65535).contains(&port)
        {
            self.shim_port = port as u16;
        }
        if let Some(v) = get("prune_mcp_servers").and_then(toml::Value::as_bool) {
            self.prune_mcp_servers = v;
        }
        if let Some(conf) = get("prune_min_confidence").and_then(toml::Value::as_float)
            && (0.0..=1.0).contains(&conf)
        {
            self.prune_min_confidence = conf;
        }
        if let Some(mode) = get("thinking")
            .and_then(toml::Value::as_str)
            .and_then(ThinkingMode::parse)
        {
            self.thinking = mode;
        }
        if let Some(sel) = get("model_selection")
            .and_then(toml::Value::as_str)
            .and_then(ModelSelection::parse)
        {
            self.model_selection = sel;
        }
        if let Some(v) = get("jeff1_enabled").and_then(toml::Value::as_bool) {
            self.jeff1_enabled = v;
        }
        if let Some(bias) = get("cost_bias")
            .and_then(toml::Value::as_str)
            .and_then(normalize_cost_bias)
        {
            self.cost_bias = Some(bias);
        }
        if let Some(m) = get("decision_model").and_then(toml::Value::as_str) {
            let m = m.trim();
            if !m.is_empty() {
                self.decision_model = m.to_string();
            }
        }
        if let Some(m) = get("fast_decision_model").and_then(toml::Value::as_str) {
            let m = m.trim();
            if !m.is_empty() {
                self.fast_decision_model = m.to_string();
            }
        }
    }

    fn apply_env(&mut self) {
        if let Some(v) = std::env::var(ENV_KILL_SWITCH)
            .ok()
            .and_then(|s| parse_bool(&s))
        {
            self.enabled = v;
        }
        if let Some(v) = std::env::var(ENV_PRUNE).ok().and_then(|s| parse_bool(&s)) {
            self.prune_mcp_servers = v;
        }
        if let Some(v) = std::env::var(ENV_NO_AUTOSTART)
            .ok()
            .and_then(|s| parse_bool(&s))
        {
            self.auto_start_shim = !v;
        }
        if let Ok(raw) = std::env::var(ENV_URLS) {
            let parsed: Vec<String> = raw
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            if !parsed.is_empty() {
                self.urls = parsed;
            }
        }
        if let Ok(raw) = std::env::var(ENV_TIMEOUT_SECS)
            && let Ok(secs) = raw.trim().parse::<u64>()
            && secs > 0
        {
            self.timeout = Duration::from_secs(secs);
        }
        // Session-scoped overrides (e.g. set by CLI flags for one invocation).
        // These win over the config file; slash commands (`/thinking`,
        // `/effort`, `/model`) write the file instead so the setting persists.
        if let Ok(raw) = std::env::var(ENV_THINKING)
            && let Some(mode) = ThinkingMode::parse(&raw)
        {
            self.thinking = mode;
        }
        if let Ok(raw) = std::env::var(ENV_MODEL_SELECTION)
            && let Some(sel) = ModelSelection::parse(&raw)
        {
            self.model_selection = sel;
        }
        if let Some(v) = std::env::var(ENV_JEFF1).ok().and_then(|s| parse_bool(&s)) {
            self.jeff1_enabled = v;
        }
        if let Ok(raw) = std::env::var(ENV_COST_BIAS)
            && let Some(bias) = normalize_cost_bias(&raw)
        {
            self.cost_bias = Some(bias);
        }
        if let Ok(m) = std::env::var("SYSTEMONE_DECISION_MODEL") {
            let m = m.trim();
            if !m.is_empty() {
                self.decision_model = m.to_string();
            }
        }
        if let Ok(m) = std::env::var("SYSTEMONE_FAST_DECISION_MODEL") {
            let m = m.trim();
            if !m.is_empty() {
                self.fast_decision_model = m.to_string();
            }
        }
    }
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serializes tests that mutate process env (cargo runs tests in parallel).
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn scrub_speed_env() {
        for key in [
            ENV_KILL_SWITCH,
            ENV_PRUNE,
            ENV_URLS,
            ENV_TIMEOUT_SECS,
            ENV_NO_AUTOSTART,
            ENV_THINKING,
            ENV_MODEL_SELECTION,
            ENV_JEFF1,
            ENV_COST_BIAS,
        ] {
            unsafe { std::env::remove_var(key) };
        }
    }

    #[test]
    fn kill_switch_values_parse() {
        for s in ["0", "false", "off", "no", "FALSE", " Off "] {
            assert_eq!(parse_bool(s), Some(false), "{s}");
        }
        for s in ["1", "true", "on", "yes", "TRUE"] {
            assert_eq!(parse_bool(s), Some(true), "{s}");
        }
        assert_eq!(parse_bool("maybe"), None);
        assert_eq!(parse_bool(""), None);
    }

    #[test]
    fn defaults_mirror_adapter() {
        let cfg = SystemOneConfig::default();
        assert!(cfg.enabled);
        assert_eq!(cfg.urls.len(), 1);
        assert!(cfg.urls[0].ends_with("/v1/systemone/route"));
        assert_eq!(cfg.timeout, Duration::from_secs(3));
        assert_eq!(cfg.default_effort, Effort::High);
        assert!(cfg.auto_start_shim);
        assert!(!cfg.prune_mcp_servers);
        assert!(cfg.routing_active());
        // v0.5.1 defaults: router-driven thinking, pinned model.
        assert_eq!(cfg.thinking, ThinkingMode::Auto);
        assert_eq!(cfg.model_selection, ModelSelection::Pinned);
        // Jeff-1 second head on by default; the :8079 sidecar is never a
        // route fallback (it serves typed decisions, not /v1/systemone/route).
        assert!(cfg.jeff1_enabled);
        // D1 team: decision layer defaults to d1-2b, fast fallback d1-omni-2b.
        assert_eq!(cfg.decision_model, "d1-2b");
        assert_eq!(cfg.fast_decision_model, "d1-omni-2b");
    }

    #[test]
    fn jeff1_env_off_drops_fallback_only() {
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        scrub_speed_env();
        unsafe { std::env::set_var(ENV_JEFF1, "0") };
        let cfg = SystemOneConfig::load_from(dir.path());
        assert!(!cfg.jeff1_enabled);
        assert_eq!(cfg.urls.len(), 1);
        assert!(cfg.urls[0].contains(":8765"));
        scrub_speed_env();
    }

    #[test]
    fn cost_bias_env_and_file_parse() {
        assert_eq!(normalize_cost_bias("economy"), Some("economy".into()));
        assert_eq!(normalize_cost_bias(" Quality "), Some("quality".into()));
        assert_eq!(normalize_cost_bias("turbo"), None);
        assert_eq!(normalize_cost_bias(""), None);

        let _guard = ENV_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "[systemone]\ncost_bias = \"economy\"\n",
        )
        .unwrap();
        scrub_speed_env();
        let cfg = SystemOneConfig::load_from(dir.path());
        assert_eq!(cfg.cost_bias.as_deref(), Some("economy"));
        // Env wins over the file; invalid env keeps the file value.
        unsafe { std::env::set_var(ENV_COST_BIAS, "quality") };
        let cfg = SystemOneConfig::load_from(dir.path());
        assert_eq!(cfg.cost_bias.as_deref(), Some("quality"));
        unsafe { std::env::set_var(ENV_COST_BIAS, "turbo") };
        let cfg = SystemOneConfig::load_from(dir.path());
        assert_eq!(cfg.cost_bias.as_deref(), Some("economy"));
        scrub_speed_env();
    }

    #[test]
    fn jeff1_off_keeps_explicit_custom_urls() {
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "[systemone]\njeff1_enabled = false\nurls = [\"http://127.0.0.1:9999/v1/systemone/route\"]\n",
        )
        .unwrap();
        scrub_speed_env();
        let cfg = SystemOneConfig::load_from(dir.path());
        assert!(!cfg.jeff1_enabled);
        // Explicit urls win: reconcile must not clobber them.
        assert_eq!(cfg.urls, vec!["http://127.0.0.1:9999/v1/systemone/route"]);
        scrub_speed_env();
    }

    #[test]
    fn save_key_at_roundtrip() {
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        scrub_speed_env();
        assert!(SystemOneConfig::save_systemone_bool_at(
            dir.path(),
            "jeff1_enabled",
            false
        ));
        assert!(SystemOneConfig::save_systemone_key_at(
            dir.path(),
            "model_selection",
            toml::Value::String("auto".to_string())
        ));
        let cfg = SystemOneConfig::load_from(dir.path());
        assert!(!cfg.jeff1_enabled);
        assert_eq!(cfg.model_selection, ModelSelection::Auto);
        // Only the shim endpoint remains when Jeff-1 is off and urls are default.
        assert_eq!(cfg.urls.len(), 1);
        scrub_speed_env();
    }

    #[test]
    fn save_key_at_writes_audit_log_with_old_new_and_source() {
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        scrub_speed_env();
        // First write: no old value. Second write: old value recorded.
        assert!(SystemOneConfig::save_systemone_key_at_with_source(
            dir.path(),
            "model_selection",
            toml::Value::String("auto".to_string()),
            "test_trigger",
        ));
        assert!(SystemOneConfig::save_systemone_key_at_with_source(
            dir.path(),
            "model_selection",
            toml::Value::String("pinned".to_string()),
            "test_trigger",
        ));
        // A no-change write must NOT add an audit line.
        assert!(SystemOneConfig::save_systemone_key_at_with_source(
            dir.path(),
            "model_selection",
            toml::Value::String("pinned".to_string()),
            "test_trigger",
        ));
        let log = std::fs::read_to_string(dir.path().join("config-changes.log"))
            .expect("audit log must exist after a pin change");
        let lines: Vec<&str> = log.lines().collect();
        assert_eq!(lines.len(), 2, "one line per actual change: {log}");
        assert!(
            lines[0].contains("\"key\":\"systemone.model_selection\""),
            "{log}"
        );
        assert!(lines[0].contains("\"old\":null"), "{log}");
        assert!(lines[0].contains("\"source\":\"test_trigger\""), "{log}");
        assert!(lines[1].contains("\"old\":\"'auto'\""), "{log}");
        assert!(lines[1].contains("\"new\":\"'pinned'\""), "{log}");
        scrub_speed_env();
    }

    #[test]
    fn toml_section_applies() {
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            [
                "[systemone]",
                "enabled = false",
                "timeout_secs = 7",
                "default_effort = \"low\"",
                "prune_mcp_servers = true",
                "prune_min_confidence = 0.9",
                "shim_port = 9999",
                "thinking = \"ultra\"",
                "model_selection = \"auto\"",
                "urls = [\"http://127.0.0.1:9999/v1/systemone/route\"]",
                "",
            ]
            .join("\n"),
        )
        .unwrap();
        // Scrub env so the test is hermetic.
        scrub_speed_env();
        let cfg = SystemOneConfig::load_from(dir.path());
        assert!(!cfg.enabled);
        assert!(!cfg.routing_active());
        assert_eq!(cfg.timeout, Duration::from_secs(7));
        assert_eq!(cfg.default_effort, Effort::Low);
        assert!(cfg.prune_mcp_servers);
        assert_eq!(cfg.prune_min_confidence, 0.9);
        assert_eq!(cfg.shim_port, 9999);
        assert_eq!(cfg.urls, vec!["http://127.0.0.1:9999/v1/systemone/route"]);
        assert_eq!(cfg.thinking, ThinkingMode::Fixed(Effort::Ultra));
        assert_eq!(cfg.model_selection, ModelSelection::Auto);
    }

    #[test]
    fn bad_toml_values_keep_defaults() {
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "[systemone]\ntimeout_secs = -3\nshim_port = 99999\ndefault_effort = \"turbo\"\nurls = []\nthinking = \"ludicrous\"\nmodel_selection = \"grok-4\"\n",
        )
        .unwrap();
        scrub_speed_env();
        let cfg = SystemOneConfig::load_from(dir.path());
        assert_eq!(cfg.timeout, Duration::from_secs(3));
        assert_eq!(cfg.shim_port, 8765);
        assert_eq!(cfg.default_effort, Effort::High);
        assert_eq!(cfg.urls.len(), 1);
        assert_eq!(cfg.thinking, ThinkingMode::Auto);
        assert_eq!(cfg.model_selection, ModelSelection::Pinned);
    }

    #[test]
    fn env_thinking_and_model_selection_override_file() {
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "[systemone]\nthinking = \"low\"\nmodel_selection = \"pinned\"\n",
        )
        .unwrap();
        scrub_speed_env();
        unsafe {
            std::env::set_var(ENV_THINKING, "ultra");
            std::env::set_var(ENV_MODEL_SELECTION, "auto");
        }
        let cfg = SystemOneConfig::load_from(dir.path());
        assert_eq!(cfg.thinking, ThinkingMode::Fixed(Effort::Ultra));
        assert_eq!(cfg.model_selection, ModelSelection::Auto);
        // Invalid values are ignored, the file value stands.
        unsafe { std::env::set_var(ENV_THINKING, "ludicrous") };
        let cfg = SystemOneConfig::load_from(dir.path());
        assert_eq!(cfg.thinking, ThinkingMode::Fixed(Effort::Low));
        scrub_speed_env();
    }

    #[test]
    fn env_kill_switch_wins_over_file() {
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "[systemone]\nenabled = true\n",
        )
        .unwrap();
        scrub_speed_env();
        unsafe { std::env::set_var(ENV_KILL_SWITCH, "0") };
        let cfg = SystemOneConfig::load_from(dir.path());
        assert!(!cfg.routing_active());
        unsafe { std::env::remove_var(ENV_KILL_SWITCH) };
        let cfg = SystemOneConfig::load_from(dir.path());
        assert!(cfg.routing_active());
    }
}

/// Sanitize a value for the single-line audit log: backslashes become
/// `/` and quotes become `'` so the line stays one parseable JSON-ish
/// object. Audit values are model ids / effort levels / flags, so this
/// lossy rendering loses nothing that matters.
fn audit_sanitize(value: &toml::Value) -> String {
    value
        .to_string()
        .replace('\\', "/")
        .replace('"', "'")
        .replace('\n', " ")
}

/// Append one line to `<home>/config-changes.log` recording a config
/// persistence (unix time, key, old value, new value, trigger source),
/// and mirror it to tracing. Best-effort: an audit failure never blocks
/// or fails the config write it describes.
pub fn append_config_audit(
    home: &Path,
    key: &str,
    old: Option<&toml::Value>,
    new: &toml::Value,
    source: &str,
) {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let old_s = old.map(audit_sanitize);
    let line = format!(
        "{{\"ts\":{ts},\"key\":\"{key}\",\"old\":{},\"new\":\"{}\",\"source\":\"{source}\"}}\n",
        old_s
            .as_ref()
            .map(|s| format!("\"{s}\""))
            .unwrap_or_else(|| "null".to_string()),
        audit_sanitize(new),
    );
    tracing::info!(
        key,
        source,
        "config change persisted (see config-changes.log)"
    );
    use std::io::Write as _;
    let path = home.join("config-changes.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = f.write_all(line.as_bytes());
    }
}
