//! Hosted search providers (Tavily, Brave) for the web_search tool.
//!
//! Grok Local's default backend is a user-run SearXNG instance
//! (see `searxng.rs`). Users who prefer a hosted provider can pick
//! Tavily or Brave in `[toolset.web_search] provider` and supply the
//! matching API key; these clients speak those providers' JSON APIs
//! and render hits in the same markdown shape as the SearXNG path.

use std::time::Duration;

use super::searxng::SearxngHit;

pub const TAVILY_BASE_URL: &str = "https://api.tavily.com";
pub const BRAVE_BASE_URL: &str = "https://api.search.brave.com";

/// Hosted APIs are slower than a LAN SearXNG; give them more room
/// than the 8s local timeout.
pub fn hosted_search_timeout() -> Duration {
    Duration::from_secs(20)
}

/// Parse a Tavily `/search` response body into ordered hits.
/// Shape: `{ "results": [{ "title", "url", "content", .. }] }`.
pub fn parse_tavily_results(body: &serde_json::Value) -> Vec<SearxngHit> {
    parse_hit_array(body.get("results"), "content")
}

/// Parse a Brave Web Search response body into ordered hits.
/// Shape: `{ "web": { "results": [{ "title", "url", "description" }] } }`.
pub fn parse_brave_results(body: &serde_json::Value) -> Vec<SearxngHit> {
    parse_hit_array(
        body.get("web").and_then(|w| w.get("results")),
        "description",
    )
}

fn parse_hit_array(results: Option<&serde_json::Value>, snippet_key: &str) -> Vec<SearxngHit> {
    let Some(results) = results.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut hits = Vec::with_capacity(results.len());
    let mut seen = std::collections::HashSet::new();
    for item in results {
        let url = item
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if url.is_empty() || !seen.insert(url.clone()) {
            continue;
        }
        let title = item
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let snippet = item
            .get(snippet_key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        hits.push(SearxngHit {
            title,
            url,
            snippet,
        });
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tavily_parse_dedupes_and_maps_content() {
        let body = serde_json::json!({
            "results": [
                {"title": "A", "url": "https://a.example/1", "content": "first", "score": 0.9},
                {"title": "A dup", "url": "https://a.example/1", "content": "dup", "score": 0.8},
                {"title": "B", "url": "https://b.example/2", "content": "second", "score": 0.7}
            ]
        });
        let hits = parse_tavily_results(&body);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].snippet, "first");
        assert_eq!(hits[1].title, "B");
    }

    #[test]
    fn brave_parse_maps_description() {
        let body = serde_json::json!({
            "web": {"results": [
                {"title": "A", "url": "https://a.example/1", "description": "first"},
                {"title": "", "url": "", "description": "no url skipped"}
            ]}
        });
        let hits = parse_brave_results(&body);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].snippet, "first");
    }

    #[test]
    fn parse_empty_shapes_yield_no_hits() {
        assert!(parse_tavily_results(&serde_json::json!({})).is_empty());
        assert!(parse_brave_results(&serde_json::json!({"web": {}})).is_empty());
    }
}
