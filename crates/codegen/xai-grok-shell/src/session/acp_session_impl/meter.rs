//! Model-facing context meter (FreeHand port, dev branch 2026-12-07).
//!
//! Adapted from microsoft/FreeHand (MIT): after every turn its model
//! sees its own meter — context size, tokens, cost, elapsed time —
//! because a model that can see its context pressure can pace itself,
//! summarize early, or ask for a trim before the harness has to
//! compact for it. grok-local shows context usage to the USER in the
//! pager; the model itself was blind to it. This closes that gap:
//! once per turn, before the sampler runs, the previous turn's real
//! usage is pushed to the model as a system reminder.
//!
//! Data comes from the session signals snapshot (the same numbers
//! the pager's context display uses) — no new accounting. The line
//! is skipped until a real usage report exists (never on turn one)
//! and for subagent sessions, whose context is the parent's concern.

use super::*;

impl SessionActor {
    /// Push the one-line context meter for this turn, when real usage
    /// data from a previous turn exists.
    pub(super) async fn maybe_push_model_meter(&self) {
        if self.startup_hints.is_subagent {
            return;
        }
        let Some(signals) = self.signals_handle().snapshot().await else {
            return;
        };
        if signals.context_tokens_used == 0 || signals.context_window_tokens == 0 {
            return;
        }
        let line = format_meter_line(
            signals.context_tokens_used,
            signals.context_window_tokens,
            signals.compaction_count,
        );
        self.push_system_reminder(&line);
    }
}

/// The meter line itself. Pure for testability.
pub(super) fn format_meter_line(tokens_used: u64, window: u64, compactions: u32) -> String {
    let pct = ((tokens_used.saturating_mul(100)) / window.max(1)).min(100);
    let mut line = format!(
        "Context meter: {tokens_used} of {window} tokens used ({pct}% of the context window) after the last turn."
    );
    if compactions > 0 {
        line.push_str(&format!(
            " The harness has compacted this session {compactions} time(s)."
        ));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::format_meter_line;

    #[test]
    fn meter_line_reports_usage_and_percent() {
        let line = format_meter_line(41_203, 128_000, 0);
        assert!(line.contains("41203"), "{line}");
        assert!(line.contains("128000"), "{line}");
        assert!(line.contains("(32%"), "{line}");
        assert!(!line.contains("compacted"), "{line}");
    }

    #[test]
    fn meter_line_mentions_compactions_when_they_happened() {
        let line = format_meter_line(120_000, 128_000, 2);
        assert!(line.contains("(93%"), "{line}");
        assert!(line.contains("compacted this session 2 time(s)"), "{line}");
    }

    #[test]
    fn meter_line_never_exceeds_100_percent() {
        let line = format_meter_line(200_000, 128_000, 0);
        assert!(line.contains("(100%"), "{line}");
    }
}
