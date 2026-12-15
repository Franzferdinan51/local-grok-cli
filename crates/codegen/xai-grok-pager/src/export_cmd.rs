use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::acp::meta::NotificationMeta;
use crate::acp::tracker::AcpUpdateTracker;
use crate::scrollback::export::{html_escape, render_blocks_to_html, render_blocks_to_markdown};
use crate::scrollback::state::ScrollbackState;

#[derive(Debug, clap::Args, Clone)]
pub struct ExportArgs {
    /// Session ID to export
    pub session_id: String,
    /// Output file path (default: stdout)
    pub output: Option<PathBuf>,
    /// Copy to clipboard instead of writing to stdout
    #[arg(long, short)]
    pub clipboard: bool,
    /// Output format: Markdown transcript, or a single self-contained
    /// HTML file (inline CSS, no external resources, transcript content
    /// always escaped — safe to share or archive)
    #[arg(long, value_enum, default_value_t = ExportFormat::Md)]
    pub format: ExportFormat,
}

#[derive(Debug, Clone, Copy, Default, clap::ValueEnum)]
pub enum ExportFormat {
    #[default]
    Md,
    Html,
}

/// Wrap an HTML body fragment in the standalone export document: inline
/// CSS only (light + dark via prefers-color-scheme), no scripts, no
/// external references — the file works offline, forever.
fn html_document(session_id: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>grok-local session {}</title>\n<style>\n{}\n</style>\n</head>\n<body>\n<main>\n<h1>grok-local session {}</h1>\n{}\n</main>\n</body>\n</html>\n",
        html_escape(session_id),
        EXPORT_CSS,
        html_escape(session_id),
        body
    )
}

const EXPORT_CSS: &str = "body { font-family: -apple-system, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif; \
margin: 0; padding: 2rem 1rem; line-height: 1.55; background: #fff; color: #1a1a1a; }\
main { max-width: 52rem; margin: 0 auto; }\
h1 { font-size: 1.25rem; }\
.turn { border: 1px solid #ddd; border-radius: 8px; padding: 0.75rem 1rem; margin: 1rem 0; }\
.turn > h2 { font-size: 0.85rem; text-transform: uppercase; letter-spacing: 0.05em; margin: 0 0 0.5rem; color: #666; }\
.turn.user { background: #f4f7fb; }\
.user-text { white-space: pre-wrap; margin: 0; }\
.turn.tools li { font-family: ui-monospace, Menlo, Consolas, monospace; font-size: 0.85rem; }\
pre { overflow-x: auto; background: #f5f5f5; padding: 0.75rem; border-radius: 6px; }\
code { font-family: ui-monospace, Menlo, Consolas, monospace; font-size: 0.9em; }\
@media (prefers-color-scheme: dark) { body { background: #16181d; color: #e8e8e8; } \
.turn { border-color: #333; } .turn > h2 { color: #999; } .turn.user { background: #1d2733; } \
pre { background: #22252c; } }";

pub fn run(args: ExportArgs) -> Result<()> {
    tracing::info!(session_id = %args.session_id, "export_cmd: starting session export");

    let updates = xai_grok_shell::session::storage::load_updates_for_replay(&args.session_id)?
        .with_context(|| format!("Session '{}' not found.", args.session_id))?;

    let mut tracker = AcpUpdateTracker::new();
    let mut scrollback = ScrollbackState::new();
    let replay_meta = NotificationMeta {
        is_replay: true,
        ..Default::default()
    };

    for update in updates {
        tracker.handle_update(update, &replay_meta, &mut scrollback);
    }

    let blocks: Vec<_> = (0..scrollback.len())
        .filter_map(|i| scrollback.entry(i).map(|e| &e.block))
        .collect();
    let md = match args.format {
        ExportFormat::Md => render_blocks_to_markdown(blocks.iter().copied()),
        ExportFormat::Html => {
            let body = render_blocks_to_html(blocks.iter().copied());
            if body.is_empty() {
                body
            } else {
                html_document(&args.session_id, &body)
            }
        }
    };

    if md.is_empty() {
        anyhow::bail!(
            "Session '{}' has no conversation content to export",
            args.session_id
        );
    }

    if let Some(path) = args.output {
        let expanded = PathBuf::from(shellexpand::tilde(&path.to_string_lossy()).as_ref());
        if let Some(parent) = expanded.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create {}", parent.display()))?;
        }
        std::fs::write(&expanded, &md)
            .with_context(|| format!("Failed to write {}", expanded.display()))?;
        tracing::info!(
            session_id = %args.session_id,
            path = %expanded.display(),
            bytes = md.len(),
            "export_cmd: wrote transcript to file"
        );
        eprintln!("Conversation exported to {}", expanded.display());
    } else if args.clipboard {
        let _ = crate::clipboard::copy_text(&md);
        let lines = md.lines().count();
        tracing::info!(
            session_id = %args.session_id,
            bytes = md.len(),
            lines,
            "export_cmd: copied transcript to clipboard"
        );
        eprintln!(
            "Conversation copied to clipboard ({} chars, {} lines)",
            md.len(),
            lines
        );
    } else {
        std::io::stdout().write_all(md.as_bytes())?;
        std::io::stdout().write_all(b"\n")?;
    }

    Ok(())
}
