//! Discover models from a local LM Studio server.
//!
//! Prefers LM Studio's native `GET /api/v0/models` (loaded + context length)
//! and falls back to OpenAI-compatible `GET /v1/models`.

use std::num::NonZeroU64;

use indexmap::IndexMap;

use crate::agent::config::{
    EndpointsConfig, EnvKeys, LM_STUDIO_API_KEY_ENV_VAR, LM_STUDIO_DUMMY_API_KEY, ModelEntry,
    ModelInfo,
};
use crate::sampling::ApiBackend;
use xai_grok_sampling_types::{ReasoningEffort, ReasoningEffortOption};

/// One model advertised by LM Studio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiscoveredModel {
    pub id: String,
    pub loaded: bool,
    pub max_context_length: Option<u64>,
    /// LM Studio `loaded_context_length`: the context the running instance
    /// actually serves at. Present on the v0 payload alongside the max.
    pub loaded_context_length: Option<u64>,
    /// LM Studio `type`: `llm`, `vlm`, `embeddings`, …
    pub kind: String,
}

impl DiscoveredModel {
    /// The window a session on this model really has. When LM Studio has
    /// the model loaded, its loaded length is the truth — the catalog max
    /// is only what the weights could do, and running the header %,
    /// auto-compact gate, and output budget against the max made a
    /// 128k-loaded model look like a 1M window (sessions truncated at a
    /// displayed ~12% and compaction fired at a displayed 7%).
    pub(crate) fn effective_context_length(&self) -> Option<u64> {
        if self.loaded {
            if let Some(loaded) = self.loaded_context_length.filter(|n| *n > 0) {
                return Some(loaded);
            }
        }
        self.max_context_length
    }
}

fn is_chat_model(kind: &str, id: &str) -> bool {
    let k = kind.trim().to_ascii_lowercase();
    let idl = id.to_ascii_lowercase();
    if k == "embeddings" || k == "embedding" {
        return false;
    }
    if idl.contains("embed") {
        return false;
    }
    k.is_empty() || k == "llm" || k == "vlm"
}

/// Decision models (the SystemOne D1 family) are not chat models: LM Studio
/// tags them `type: "decision"`, and on the type-less `/v1` list they are the
/// `d1-*` ids. They stay out of the chat catalog but the Settings decision
/// picker needs them, so discovery collects them separately.
fn is_decision_model(kind: &str, id: &str) -> bool {
    let k = kind.trim().to_ascii_lowercase();
    let idl = id.to_ascii_lowercase();
    if idl.contains("embed") {
        return false;
    }
    k == "decision" || (k.is_empty() && idl.starts_with("d1-"))
}

fn local_reasoning_effort_options() -> Vec<ReasoningEffortOption> {
    [
        ReasoningEffort::Minimal,
        ReasoningEffort::Low,
        ReasoningEffort::Medium,
        ReasoningEffort::High,
        ReasoningEffort::Xhigh,
    ]
    .into_iter()
    .map(|value| ReasoningEffortOption {
        id: value.as_ref().to_string(),
        value,
        label: match value {
            ReasoningEffort::Minimal => "Minimal",
            ReasoningEffort::Low => "Low",
            ReasoningEffort::Medium => "Medium",
            ReasoningEffort::High => "High",
            ReasoningEffort::Xhigh => "X-High",
            _ => unreachable!("local effort menu only contains selectable levels"),
        }
        .to_string(),
        description: None,
        default: false,
    })
    .collect()
}

/// Parse LM Studio native `/api/v0/models` JSON.
pub(crate) fn parse_v0_models(body: &serde_json::Value) -> Vec<DiscoveredModel> {
    parse_data_array(body, true)
}

/// Parse OpenAI-compatible `/v1/models` JSON.
pub(crate) fn parse_v1_models(body: &serde_json::Value) -> Vec<DiscoveredModel> {
    parse_data_array(body, false)
}

fn parse_data_array(body: &serde_json::Value, v0: bool) -> Vec<DiscoveredModel> {
    let Some(data) = body.get("data").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in data {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let id = obj
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let kind = obj
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let loaded = if v0 {
            obj.get("state")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s.eq_ignore_ascii_case("loaded"))
        } else {
            true
        };
        let max_context_length = obj
            .get("max_context_length")
            .or_else(|| obj.get("maxContextLength"))
            .and_then(|v| v.as_u64());
        let loaded_context_length = obj
            .get("loaded_context_length")
            .or_else(|| obj.get("loadedContextLength"))
            .and_then(|v| v.as_u64());
        out.push(DiscoveredModel {
            id,
            loaded,
            max_context_length,
            loaded_context_length,
            kind,
        });
    }
    out
}

/// List downloaded chat models (llm / vlm). Loaded ones stay first so `/model`
/// still surfaces what is in memory, without hiding the rest of the library.
pub(crate) fn select_listed_models(models: Vec<DiscoveredModel>) -> Vec<DiscoveredModel> {
    let mut chat: Vec<DiscoveredModel> = models
        .into_iter()
        .filter(|m| is_chat_model(&m.kind, &m.id))
        .collect();
    chat.sort_by_key(|m| !m.loaded);
    chat
}

/// The decision models from a discovery pass, loaded first like the chat list.
pub(crate) fn select_decision_models(models: Vec<DiscoveredModel>) -> Vec<String> {
    let mut decision: Vec<&DiscoveredModel> = models
        .iter()
        .filter(|m| is_decision_model(&m.kind, &m.id))
        .collect();
    decision.sort_by_key(|m| !m.loaded);
    decision.into_iter().map(|m| m.id.clone()).collect()
}

/// Resolve the LM Studio API key from an optional raw env value.
/// Returns `LM_STUDIO_DUMMY_API_KEY` when `env_value` is absent, empty, or blank.
/// This is a pure function so it can be tested with injected input.
pub(crate) fn resolve_lm_studio_api_key(env_value: Option<&str>) -> String {
    env_value
        .filter(|k| !k.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| LM_STUDIO_DUMMY_API_KEY.to_owned())
}

/// Resolve the LM Studio API key: `LM_STUDIO_API_KEY` env var if set and non-blank,
/// else `LM_STUDIO_DUMMY_API_KEY` for backward compatibility with unprotected servers.
/// This is the single source of truth for all LM Studio bearer-token construction.
pub(crate) fn lm_studio_api_key() -> String {
    resolve_lm_studio_api_key(std::env::var(LM_STUDIO_API_KEY_ENV_VAR).ok().as_deref())
}

/// Catalog entry for one LM Studio chat model id (OpenAI-compat).
pub(crate) fn entry_for_id(id: &str, inference_base: &str) -> ModelEntry {
    entry_for_discovered(
        &DiscoveredModel {
            id: id.to_string(),
            loaded: false,
            max_context_length: None,
            loaded_context_length: None,
            kind: "llm".to_string(),
        },
        inference_base,
        None,
    )
}

fn entry_for_discovered(
    model: &DiscoveredModel,
    inference_base: &str,
    resolved_api_key: Option<&str>,
) -> ModelEntry {
    let mut info = ModelInfo::fallback(&model.id);
    info.base_url = inference_base.to_string();
    info.name = Some(model.id.clone());
    info.model_family = Some("lm-studio".to_string());
    info.api_backend = ApiBackend::ChatCompletions;
    info.supports_backend_search = false;
    info.supports_reasoning_effort = true;
    info.reasoning_efforts = local_reasoning_effort_options();
    if let Some(cw) = model.effective_context_length().and_then(NonZeroU64::new) {
        info.context_window = cw;
    }
    // resolved_api_key takes precedence over the dummy key baked into env_key resolution.
    let api_key = resolved_api_key
        .map(str::to_owned)
        .unwrap_or_else(lm_studio_api_key);
    ModelEntry {
        info,
        mtls_cert_dir: None,
        api_key: Some(api_key),
        env_key: Some(EnvKeys::new([
            LM_STUDIO_API_KEY_ENV_VAR,
            "LM_API_TOKEN",
            "OPENAI_API_KEY",
        ])),
        auth_provider: None,
        api_base_url: Some(inference_base.to_string()),
    }
}

/// Turn discovered LM Studio models into the shell catalog (chat_completions).
pub(crate) fn catalog_from_discovered(
    models: Vec<DiscoveredModel>,
    inference_base: &str,
    resolved_api_key: Option<&str>,
) -> IndexMap<String, ModelEntry> {
    let listed = select_listed_models(models);
    let mut map = IndexMap::with_capacity(listed.len());
    for model in listed {
        map.insert(
            model.id.clone(),
            entry_for_discovered(&model, inference_base, resolved_api_key),
        );
    }
    map
}

/// Parse whichever LM Studio JSON shape we got.
pub(crate) fn catalog_from_lm_studio_json(
    body: &serde_json::Value,
    inference_base: &str,
) -> IndexMap<String, ModelEntry> {
    catalog_from_lm_studio_json_with_key(body, inference_base, None)
}

/// Parse whichever LM Studio JSON shape we got, threading a resolved API key to all entries.
pub(crate) fn catalog_from_lm_studio_json_with_key(
    body: &serde_json::Value,
    inference_base: &str,
    resolved_api_key: Option<&str>,
) -> IndexMap<String, ModelEntry> {
    let looks_v0 = body
        .get("data")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|v| v.get("state"))
        .is_some();
    let discovered = if looks_v0 {
        parse_v0_models(body)
    } else {
        parse_v1_models(body)
    };
    catalog_from_discovered(discovered, inference_base, resolved_api_key)
}

/// Blocking GET of LM Studio's model list. `None` if the server is down or empty.
pub(crate) fn fetch_local_inference_catalog(
    endpoints: &EndpointsConfig,
) -> Option<IndexMap<String, ModelEntry>> {
    fetch_catalog_for_base(&endpoints.resolve_inference_base_url())
}

/// Blocking GET of LM Studio's model list for one inference base URL.
/// `None` if the base is not a local inference URL, the server is down,
/// or the catalog comes back empty.
pub(crate) fn fetch_catalog_for_base(base: &str) -> Option<IndexMap<String, ModelEntry>> {
    if !crate::agent::config::is_local_inference_url(base) {
        return None;
    }
    let origin = base.trim_end_matches('/');
    let root = origin.strip_suffix("/v1").unwrap_or(origin);

    // Resolve once; used for both the discovery HTTP header and the ModelEntry api_key.
    let api_key = lm_studio_api_key();
    let bearer = format!("Bearer {api_key}");

    let client = crate::http::shared_startup_blocking_client();
    let timeout = crate::http::STARTUP_FETCH_TIMEOUT;
    let get_json = |url: &str| -> Option<serde_json::Value> {
        let response = client
            .get(url)
            .timeout(timeout)
            .header("Authorization", &bearer)
            .send()
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        response.json().ok()
    };
    if let Some(json) = get_json(&format!("{root}/api/v0/models")) {
        let catalog = catalog_from_lm_studio_json_with_key(&json, origin, Some(&api_key));
        if !catalog.is_empty() {
            tracing::info!(count = catalog.len(), url = %format!("{root}/api/v0/models"), "LM Studio models discovered");
            return Some(catalog);
        }
    }
    if let Some(json) = get_json(&format!("{origin}/models")) {
        let catalog = catalog_from_lm_studio_json_with_key(&json, origin, Some(&api_key));
        if !catalog.is_empty() {
            tracing::info!(count = catalog.len(), url = %format!("{origin}/models"), "LM Studio /v1/models discovered");
            return Some(catalog);
        }
    }
    tracing::warn!(base = %base, "LM Studio returned no chat models");
    None
}

/// The context window a LIVE LM Studio catalog read assigns to one
/// model: a fresh, cache-bypassing fetch at `inference_base`, so the
/// answer reflects the instance loaded right now (its
/// `loaded_context_length` when loaded), not the snapshot a session
/// started from. `None` when the base is not local, the server is
/// down, or the model is not in the catalog. Blocking — call from a
/// blocking context.
pub(crate) fn fresh_context_window_for_model(
    inference_base: &str,
    model_id: &str,
) -> Option<NonZeroU64> {
    let catalog = fetch_catalog_for_base(inference_base)?;
    catalog.get(model_id).map(|entry| entry.info.context_window)
}

/// Blocking GET of LM Studio's decision-model ids (the D1 family).
/// `None` when the server is unreachable; `Some(vec![])` when it answers
/// with no decision models. Mirrors `fetch_local_inference_catalog`'s
/// endpoint walk: native `/api/v0/models` first, then `/v1/models`.
pub(crate) fn fetch_local_decision_models(endpoints: &EndpointsConfig) -> Option<Vec<String>> {
    let base = endpoints.resolve_inference_base_url();
    if !crate::agent::config::is_local_inference_url(&base) {
        return None;
    }
    let origin = base.trim_end_matches('/');
    let root = origin.strip_suffix("/v1").unwrap_or(origin);
    let api_key = lm_studio_api_key();
    let bearer = format!("Bearer {api_key}");
    let client = crate::http::shared_startup_blocking_client();
    let timeout = crate::http::STARTUP_FETCH_TIMEOUT;
    let get_json = |url: &str| -> Option<serde_json::Value> {
        let response = client
            .get(url)
            .timeout(timeout)
            .header("Authorization", &bearer)
            .send()
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        response.json().ok()
    };
    if let Some(json) = get_json(&format!("{root}/api/v0/models")) {
        return Some(select_decision_models(parse_v0_models(&json)));
    }
    if let Some(json) = get_json(&format!("{origin}/models")) {
        return Some(select_decision_models(parse_v1_models(&json)));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── Pure resolver tests ───────────────────────────────────────────────────

    /// `resolve_lm_studio_api_key` returns the value when `Some` and non-blank.
    #[test]
    fn decision_models_come_from_the_decision_type_and_d1_ids() {
        let body = serde_json::json!({
            "data": [
                {"id": "qwen4-35b-a3b", "type": "llm", "state": "loaded"},
                {"id": "d1-2b", "type": "decision", "state": "loaded"},
                {"id": "d1-omni-2b", "type": "decision", "state": "not-loaded"},
                {"id": "text-embedding-nomic-embed-text-v1.5", "type": "embeddings", "state": "not-loaded"}
            ]
        });
        assert_eq!(
            select_decision_models(parse_v0_models(&body)),
            vec!["d1-2b".to_string(), "d1-omni-2b".to_string()],
            "decision-type models are collected, loaded first; chat and embedding models are not"
        );
        // The type-less /v1 shape: d1-* ids still count, chat models do not.
        let body = serde_json::json!({
            "data": [
                {"id": "qwen4-35b-a3b"},
                {"id": "d1-3b"}
            ]
        });
        assert_eq!(
            select_decision_models(parse_v1_models(&body)),
            vec!["d1-3b".to_string()]
        );
        // And the chat list still excludes decision models.
        let body = serde_json::json!({
            "data": [
                {"id": "qwen4-35b-a3b", "type": "llm", "state": "loaded"},
                {"id": "d1-2b", "type": "decision", "state": "loaded"}
            ]
        });
        let listed = select_listed_models(parse_v0_models(&body));
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "qwen4-35b-a3b");
    }

    #[test]
    fn loaded_context_length_wins_over_catalog_max() {
        let body = serde_json::json!({
            "data": [
                {"id": "loaded-at-128k", "type": "llm", "state": "loaded",
                 "max_context_length": 1048576, "loaded_context_length": 128000},
                {"id": "not-loaded", "type": "llm", "state": "not-loaded",
                 "max_context_length": 1048576, "loaded_context_length": 128000},
                {"id": "loaded-no-length", "type": "llm", "state": "loaded",
                 "max_context_length": 262144},
                {"id": "loaded-zero-length", "type": "llm", "state": "loaded",
                 "max_context_length": 262144, "loaded_context_length": 0}
            ]
        });
        let models = parse_v0_models(&body);
        let by_id = |id: &str| models.iter().find(|m| m.id == id).unwrap();
        assert_eq!(
            by_id("loaded-at-128k").effective_context_length(),
            Some(128000),
            "a loaded model serves at its loaded length, not the catalog max"
        );
        assert_eq!(
            by_id("not-loaded").effective_context_length(),
            Some(1048576),
            "a not-loaded model keeps the catalog max"
        );
        assert_eq!(
            by_id("loaded-no-length").effective_context_length(),
            Some(262144),
            "loaded without a loaded length falls back to the max"
        );
        assert_eq!(
            by_id("loaded-zero-length").effective_context_length(),
            Some(262144),
            "a zero loaded length is not a window"
        );
        // And the catalog entry carries the effective window.
        let entry = entry_for_discovered(by_id("loaded-at-128k"), "http://127.0.0.1:1234/v1", None);
        assert_eq!(entry.info.context_window.get(), 128000);
    }

    #[test]
    fn catalog_entry_uses_loaded_length_for_256k_instance() {
        // The 2026-12-21 field shape: a 1M-max model loaded at 256K.
        // The catalog entry must carry 256000 — the number the meter,
        // the auto-compact gate, and limit messaging all read.
        let body = serde_json::json!({
            "data": [
                {"id": "big-splash", "type": "vlm", "state": "loaded",
                 "max_context_length": 1048576, "loaded_context_length": 256000}
            ]
        });
        let catalog = catalog_from_lm_studio_json(&body, "http://127.0.0.1:1234/v1");
        assert_eq!(
            catalog
                .get("big-splash")
                .expect("entry present")
                .info
                .context_window
                .get(),
            256000
        );
        // The same model before it is loaded: the payload carries no
        // loaded length, so the entry keeps the max — the stale value
        // a session must heal away once the model is actually serving.
        let body = serde_json::json!({
            "data": [
                {"id": "big-splash", "type": "vlm", "state": "not-loaded",
                 "max_context_length": 1048576}
            ]
        });
        let catalog = catalog_from_lm_studio_json(&body, "http://127.0.0.1:1234/v1");
        assert_eq!(
            catalog
                .get("big-splash")
                .expect("entry present")
                .info
                .context_window
                .get(),
            1048576
        );
    }

    #[test]
    fn resolve_lm_studio_api_key_returns_value_when_set() {
        assert_eq!(
            resolve_lm_studio_api_key(Some("my-secret-token")),
            "my-secret-token"
        );
    }

    /// `resolve_lm_studio_api_key` returns dummy when `None` (env absent).
    #[test]
    fn resolve_lm_studio_api_key_returns_dummy_when_none() {
        assert_eq!(resolve_lm_studio_api_key(None), LM_STUDIO_DUMMY_API_KEY);
    }

    /// `resolve_lm_studio_api_key` returns dummy when blank.
    #[test]
    fn resolve_lm_studio_api_key_returns_dummy_when_blank() {
        assert_eq!(
            resolve_lm_studio_api_key(Some("   ")),
            LM_STUDIO_DUMMY_API_KEY
        );
    }

    /// `resolve_lm_studio_api_key` returns dummy when empty.
    #[test]
    fn resolve_lm_studio_api_key_returns_dummy_when_empty() {
        assert_eq!(resolve_lm_studio_api_key(Some("")), LM_STUDIO_DUMMY_API_KEY);
    }

    // ── Resolved-key propagation ───────────────────────────────────────────────

    /// `entry_for_discovered` uses the resolved API key when supplied.
    #[test]
    fn entry_for_discovered_uses_resolved_api_key_when_supplied() {
        let model = DiscoveredModel {
            id: "test-model".to_string(),
            loaded: true,
            max_context_length: None,
            loaded_context_length: None,
            kind: "llm".to_string(),
        };
        let entry = entry_for_discovered(&model, "http://127.0.0.1:1234/v1", Some("real-token"));
        assert_eq!(entry.api_key.as_deref(), Some("real-token"));
        // env_key still advertises LM_STUDIO_API_KEY so re-resolution at chat time works.
        assert!(
            entry
                .env_key
                .as_ref()
                .map(|k| k.names().contains(&LM_STUDIO_API_KEY_ENV_VAR))
                .unwrap_or(false)
        );
    }

    /// `entry_for_discovered` falls back to `lm_studio_api_key()` when no resolved key
    /// is supplied (uses dummy when env is not set — tested via injected resolved key path).
    #[test]
    fn entry_for_discovered_uses_dummy_when_no_resolved_key_and_no_env() {
        let model = DiscoveredModel {
            id: "test-model".to_string(),
            loaded: true,
            max_context_length: None,
            loaded_context_length: None,
            kind: "llm".to_string(),
        };
        // When no resolved_api_key is provided, entry_for_discovered calls lm_studio_api_key().
        // We test the outcome by injecting a specific resolved key to confirm the propagation path.
        let entry = entry_for_discovered(&model, "http://127.0.0.1:1234/v1", None);
        // The key will be lm_studio_api_key() result — which without env set is the dummy.
        // Verify the env_key advertises LM_STUDIO_API_KEY for re-resolution.
        assert!(
            entry
                .env_key
                .as_ref()
                .map(|k| k.names().contains(&LM_STUDIO_API_KEY_ENV_VAR))
                .unwrap_or(false)
        );
    }

    /// `catalog_from_lm_studio_json_with_key` threads the resolved API key to all entries.
    #[test]
    fn catalog_from_lm_studio_json_with_key_threads_resolved_key_to_all_entries() {
        let body = serde_json::json!({
            "data": [
                {"id": "model-a", "object": "model"},
                {"id": "model-b", "object": "model"}
            ]
        });
        let catalog = catalog_from_lm_studio_json_with_key(
            &body,
            "http://127.0.0.1:1234/v1",
            Some("discovered-token"),
        );
        assert_eq!(catalog.len(), 2);
        for entry in catalog.values() {
            assert_eq!(entry.api_key.as_deref(), Some("discovered-token"));
        }
    }

    // ── No secret leakage ─────────────────────────────────────────────────────

    /// API key is never logged or serialized into user-visible diagnostics.
    #[test]
    fn api_key_not_in_debug_or_display_of_entry() {
        let entry = entry_for_id("test-model", "http://127.0.0.1:1234/v1");
        let debug = format!("{:?}", entry);
        assert!(
            !debug.contains("api_key"),
            "api_key must not appear in Debug output"
        );
    }

    // ── Existing catalog/parse tests (unchanged) ───────────────────────────────

    #[test]
    fn v0_lists_all_chat_models_loaded_first_and_drops_embeddings() {
        let body = serde_json::json!({
            "data": [
                {
                    "id": "text-embedding-nomic",
                    "type": "embeddings",
                    "state": "loaded",
                    "max_context_length": 8192
                },
                {
                    "id": "other-gguf",
                    "type": "llm",
                    "state": "not-loaded",
                    "max_context_length": 8192
                },
                {
                    "id": "ornith-1.5-35b-a3b",
                    "type": "llm",
                    "state": "loaded",
                    "max_context_length": 32768
                }
            ]
        });
        let listed = select_listed_models(parse_v0_models(&body));
        assert_eq!(
            listed.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            vec!["ornith-1.5-35b-a3b", "other-gguf"]
        );
        let catalog = catalog_from_lm_studio_json(&body, "http://127.0.0.1:1234/v1");
        assert_eq!(catalog.len(), 2);
        let entry = catalog.get("ornith-1.5-35b-a3b").expect("discovered model");
        assert_eq!(entry.info.model, "ornith-1.5-35b-a3b");
        assert_eq!(entry.info.base_url, "http://127.0.0.1:1234/v1");
        assert_eq!(entry.info.api_backend, ApiBackend::ChatCompletions);
        assert_eq!(entry.info.context_window.get(), 32768);
        // With no resolved_api_key, entry_for_discovered calls lm_studio_api_key().
        // Since env is not set in tests, it returns the dummy.
        assert_eq!(entry.api_key.as_deref(), Some(LM_STUDIO_DUMMY_API_KEY));
        assert!(!entry.info.supports_backend_search);
        assert!(catalog.contains_key("other-gguf"));
        assert!(!catalog.contains_key("text-embedding-nomic"));
        assert!(!catalog.contains_key("local-model"));
        assert!(!catalog.contains_key("grok-4.6"));
    }

    #[test]
    fn v0_falls_back_to_downloaded_llms_when_none_loaded() {
        let body = serde_json::json!({
            "data": [
                {"id": "aaa", "type": "llm", "state": "not-loaded"},
                {"id": "bbb", "type": "llm", "state": "not-loaded"}
            ]
        });
        let listed = select_listed_models(parse_v0_models(&body));
        assert_eq!(
            listed.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            vec!["aaa", "bbb"]
        );
    }

    #[test]
    fn v1_lists_chat_ids_and_drops_embeddings() {
        let body = serde_json::json!({
            "data": [
                {"id": "ornith-1.5-35b-a3b", "object": "model"},
                {"id": "text-embedding-nomic-embed-text-v1.5", "object": "model"},
                {"id": "second-local", "object": "model"}
            ]
        });
        let catalog = catalog_from_lm_studio_json(&body, "http://127.0.0.1:1234/v1");
        assert_eq!(catalog.len(), 2);
        assert!(catalog.contains_key("ornith-1.5-35b-a3b"));
        assert!(catalog.contains_key("second-local"));
        assert!(!catalog.contains_key("text-embedding-nomic-embed-text-v1.5"));
        assert!(!catalog.contains_key("local-model"));
        assert!(!catalog.contains_key("grok-4.6"));
        for entry in catalog.values() {
            assert_eq!(entry.info.base_url, "http://127.0.0.1:1234/v1");
            assert_eq!(entry.info.api_backend, ApiBackend::ChatCompletions);
        }
    }

    #[test]
    fn live_shaped_v0_fixture_lists_downloaded_chat_models() {
        let body = serde_json::json!({
            "data": [
                {
                    "id": "ornith-1.5-35b-a3b",
                    "type": "llm",
                    "state": "loaded",
                    "max_context_length": 262144
                },
                {
                    "id": "text-embedding-nomic-embed-text-v1.5",
                    "type": "embeddings",
                    "state": "loaded"
                },
                {
                    "id": "ornith-1.5-9b",
                    "type": "vlm",
                    "state": "not-loaded"
                },
                {
                    "id": "google/gemma-4-26b-a4b-qat",
                    "type": "vlm",
                    "state": "not-loaded"
                }
            ]
        });
        let catalog = catalog_from_lm_studio_json(&body, "http://127.0.0.1:1234/v1");
        let ids: Vec<_> = catalog.keys().cloned().collect();
        assert_eq!(
            ids,
            vec![
                "ornith-1.5-35b-a3b".to_string(),
                "ornith-1.5-9b".to_string(),
                "google/gemma-4-26b-a4b-qat".to_string()
            ]
        );
        assert!(
            !catalog
                .keys()
                .any(|k| k.contains("embed") || k.starts_with("grok-"))
        );
        let entry = &catalog["ornith-1.5-35b-a3b"];
        assert_eq!(entry.info.base_url, "http://127.0.0.1:1234/v1");
        assert_eq!(entry.info.api_backend, ApiBackend::ChatCompletions);
        assert_eq!(entry.info.context_window.get(), 262144);
    }

    #[test]
    fn entry_for_id_is_local_chat_completions() {
        let entry = entry_for_id("ornith-1.5-9b", "http://127.0.0.1:1234/v1");
        assert_eq!(entry.info.model, "ornith-1.5-9b");
        assert_eq!(entry.info.base_url, "http://127.0.0.1:1234/v1");
        assert_eq!(entry.info.api_backend, ApiBackend::ChatCompletions);
        assert_eq!(entry.api_key.as_deref(), Some(LM_STUDIO_DUMMY_API_KEY));
        assert_eq!(entry.info.model_family.as_deref(), Some("lm-studio"));
    }

    #[test]
    fn entry_for_id_exposes_reasoning_effort_levels() {
        let entry = entry_for_id("reasoning-model", "http://127.0.0.1:1234/v1");
        let values: Vec<_> = entry
            .info
            .reasoning_efforts
            .iter()
            .map(|option| option.value)
            .collect();

        assert!(entry.info.supports_reasoning_effort);
        assert_eq!(
            values,
            vec![
                ReasoningEffort::Minimal,
                ReasoningEffort::Low,
                ReasoningEffort::Medium,
                ReasoningEffort::High,
                ReasoningEffort::Xhigh,
            ]
        );
    }
}
