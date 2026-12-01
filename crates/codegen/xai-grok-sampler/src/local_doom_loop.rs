//! Local doom-loop detection for the Chat Completions path.
//!
//! The Responses path relies on server-reported triggers (the server
//! answers the `x-grok-doom-loop-check` header with
//! `tail_repetition:{t}@thinking` labels). Chat Completions backends
//! such as LM Studio never report any, so this detector computes the
//! same trigger locally from the accumulated reasoning text: when the
//! tail of the thinking stream settles into a tight exact repetition,
//! it produces the identical `tail_repetition:{t}@thinking` signal so
//! the existing recovery policy and session resample logic engage
//! unchanged.

use xai_grok_sampling_types::DoomLoopSignal;

/// Minimum accumulated reasoning length before detection runs at all.
const MIN_TEXT_CHARS: usize = 192;
/// Re-run detection only after the reasoning text grows by at least
/// this many bytes since the previous check (cheap incremental gate).
const RECHECK_GROWTH_BYTES: usize = 128;
/// Detection window: only the last this-many chars are examined.
const WINDOW_CHARS: usize = 8192;
/// Smallest repetition period, in chars, worth calling a loop.
const MIN_PERIOD_CHARS: usize = 16;
/// The window must hold at least this many full periods, and the final
/// this-many period-blocks must be byte-identical.
const REQUIRED_PERIODS: usize = 3;

/// Incremental tail-repetition detector over the reasoning channel.
///
/// Feed it the full accumulated reasoning text after each chunk via
/// [`Self::observe`]; it returns a signal at most once (latched).
pub(crate) struct LocalDoomLoopDetector {
    /// Byte length of the reasoning text at the last detection run.
    last_checked_bytes: usize,
    fired: bool,
}

impl LocalDoomLoopDetector {
    pub(crate) fn new() -> Self {
        Self {
            last_checked_bytes: 0,
            fired: false,
        }
    }

    /// Observe the accumulated reasoning text. Returns the doom-loop
    /// signal the first time a confident tail repetition is present.
    pub(crate) fn observe(&mut self, reasoning: &str) -> Option<DoomLoopSignal> {
        if self.fired {
            return None;
        }
        if reasoning.len() < MIN_TEXT_CHARS
            || reasoning.len().saturating_sub(self.last_checked_bytes) < RECHECK_GROWTH_BYTES
        {
            return None;
        }
        self.last_checked_bytes = reasoning.len();
        let signal = detect_tail_repetition(reasoning)?;
        self.fired = true;
        Some(signal)
    }
}

/// Detect an exact tail repetition in the last [`WINDOW_CHARS`] chars
/// of `reasoning` and translate it into a `tail_repetition:{t}@thinking`
/// signal, where `t` is the period measured in rough tokens (chars / 4).
fn detect_tail_repetition(reasoning: &str) -> Option<DoomLoopSignal> {
    // Last up-to-WINDOW_CHARS chars; iterating from the end keeps this
    // proportional to the window, not the whole text, and stays on
    // char boundaries by construction.
    let window: Vec<char> = reasoning
        .chars()
        .rev()
        .take(WINDOW_CHARS)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let n = window.len();
    if n < MIN_TEXT_CHARS {
        return None;
    }

    // KMP prefix function: pi[i] is the length of the longest proper
    // border of window[..=i], so n - pi[n-1] is the smallest period of
    // the whole window.
    let mut pi: Vec<usize> = Vec::with_capacity(n);
    pi.push(0);
    for i in 1..n {
        let mut j = pi.get(i - 1).copied().unwrap_or(0);
        while j > 0 && window.get(i) != window.get(j) {
            j = pi.get(j - 1).copied().unwrap_or(0);
        }
        if window.get(i) == window.get(j) {
            j += 1;
        }
        pi.push(j);
    }
    let period = n - pi.last().copied().unwrap_or(0);
    if period < MIN_PERIOD_CHARS || n < REQUIRED_PERIODS * period {
        return None;
    }

    // Verify directly: the final REQUIRED_PERIODS period-blocks must
    // be byte-identical (the KMP period alone also matches near-periodic
    // text whose tail merely resembles its prefix).
    let tail = window.get(n - REQUIRED_PERIODS * period..)?;
    let mut blocks = tail.chunks_exact(period);
    let first = blocks.next()?;
    if blocks.any(|block| block != first) {
        return None;
    }
    // A repeating blank block is a stalled stream, not a reasoning loop.
    if first.iter().all(|c| c.is_whitespace()) {
        return None;
    }

    let threshold = (period / 4).max(2);
    let raw = format!("tail_repetition:{threshold}@thinking");
    let signal = DoomLoopSignal::parse(&raw);
    debug_assert!(matches!(
        signal.kind,
        xai_grok_sampling_types::DoomLoopSignalKind::TailRepetition(_)
    ));
    Some(signal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xai_grok_sampling_types::DoomLoopSignalKind;

    #[test]
    fn repeated_sentence_fires_with_period_derived_threshold() {
        // 45-char period, repeated 10x.
        let sentence = "I need to check the configuration once more. ";
        assert_eq!(sentence.chars().count(), 45);
        let text = sentence.repeat(10);
        let mut detector = LocalDoomLoopDetector::new();
        let signal = detector
            .observe(&text)
            .expect("a tight repeated sentence is a doom loop");
        assert_eq!(signal.channel, "thinking");
        // t = max(2, 45 / 4) = 11.
        assert_eq!(signal.kind, DoomLoopSignalKind::TailRepetition(11));
        assert_eq!(signal.raw, "tail_repetition:11@thinking");
        // Latched: never fires twice.
        assert!(detector.observe(&text).is_none());
    }

    #[test]
    fn varied_prose_does_not_fire() {
        let text = concat!(
            "First I should read the failing test to see what it expects. ",
            "The assertion compares the rendered label against a fixture, ",
            "so the bug is probably in how the label is formatted upstream. ",
            "Let me look at the formatter and check whether it trims spaces. ",
            "It does not, which explains the mismatch on the second line. ",
            "I will adjust the comparison instead of changing the output, ",
            "because three other call sites rely on the current spacing. ",
            "After that I need to run the wider suite to catch regressions.",
        );
        assert!(text.chars().count() >= 192);
        let mut detector = LocalDoomLoopDetector::new();
        assert!(detector.observe(text).is_none());
    }

    #[test]
    fn short_text_does_not_fire() {
        let sentence = "I need to check the configuration once more. ";
        let text = sentence.repeat(3); // 135 chars < 192 minimum.
        let mut detector = LocalDoomLoopDetector::new();
        assert!(detector.observe(&text).is_none());
    }

    #[test]
    fn repeated_whitespace_does_not_fire() {
        // 17-char whitespace-only period, well over the minimums.
        let block = "                \n";
        assert_eq!(block.chars().count(), 17);
        let text = block.repeat(30);
        let mut detector = LocalDoomLoopDetector::new();
        assert!(detector.observe(&text).is_none());
        // Plain repeated newlines (period 1) never fire either.
        let newlines = "\n".repeat(500);
        let mut detector = LocalDoomLoopDetector::new();
        assert!(detector.observe(&newlines).is_none());
    }

    #[test]
    fn long_period_repetition_does_not_fire() {
        // A ~300-char unique block repeated 2.5x: the window cannot
        // hold 3 full periods, so this is not a tight tail loop.
        let block = concat!(
            "When the sampler stalls I want to compare the timestamps ",
            "of the last few chunks against the idle deadline, because ",
            "a transport that keeps sending empty keepalive frames will ",
            "look alive to the outer timer while making no real progress ",
            "whatsoever, and that distinction decides whether the right ",
            "response is to wait, to retry, or to fail the attempt fast.",
        );
        let block_chars = block.chars().count();
        assert!(
            (300..=400).contains(&block_chars),
            "block is {block_chars} chars"
        );
        let partial: String = block.chars().take(block_chars / 2).collect();
        let text = format!("{block}{block}{partial}");
        let mut detector = LocalDoomLoopDetector::new();
        assert!(detector.observe(&text).is_none());
    }
}
