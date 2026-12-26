//! `trim_context` — model-managed context compaction (FreeHand port).
//!
//! The model calls this tool when its own context is carrying material it
//! no longer needs (dead ends, bulky tool output it already extracted the
//! value from, superseded plans). The tool only RECORDS the request: it
//! emits a `ContextTrimRequested` notification, the notification bridge
//! sets the session's shared pending flag, and the session actor runs the
//! existing compaction path at the next pre-sampling point in the turn
//! loop with trigger source `model_requested`. The threshold auto-compact
//! stays underneath as the safety net — this tool is the model steering
//! the same engine, not a second compaction engine.

use crate::notification::types::ContextTrimRequested;
use crate::types::resources::NotificationHandle;
use crate::types::tool::{ToolKind, ToolNamespace};

pub const TRIM_CONTEXT_TOOL_NAME: &str = "trim_context";

/// Input for the `trim_context` tool.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct TrimContextInput {
    #[serde(default)]
    #[schemars(
        description = "Optional short note on why the context should be trimmed now (recorded in the session log)."
    )]
    pub reason: Option<String>,
}

/// Output of the `trim_context` tool: the request was recorded; the
/// compaction itself runs at the next pre-sampling point.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TrimContextOutput {
    pub message: String,
}

impl xai_tool_runtime::ToolOutput for TrimContextOutput {}

impl From<TrimContextOutput> for crate::types::output::ToolOutput {
    fn from(output: TrimContextOutput) -> Self {
        Self::Text(output.message.into())
    }
}

/// `trim_context` tool: records a model-requested compaction.
#[derive(Debug, Default)]
pub struct TrimContextTool;

impl crate::types::tool_metadata::ToolMetadata for TrimContextTool {
    fn kind(&self) -> ToolKind {
        ToolKind::Other
    }

    fn tool_namespace(&self) -> ToolNamespace {
        ToolNamespace::GrokBuild
    }

    /// The Other kind defaults to mutating; this tool writes nothing
    /// itself (the harness runs the compaction), so it is read-only —
    /// keep in step with the Tool::capabilities() value (registry
    /// consistency test).
    fn is_read_only(&self) -> bool {
        true
    }

    fn emitted_notifications(&self) -> &'static [&'static str] {
        &["ContextTrimRequested"]
    }

    fn description_template(&self) -> &str {
        r#"Use this tool when your context is carrying material you no longer need — dead-end exploration, bulky tool output you have already extracted the value from, or superseded plans — and you want the harness to compact the conversation (summarize the earlier turns) before continuing. Compaction runs at the next sampling point, so it is safe to call mid-task: finish the current tool step, and the compaction happens before the next model call. The summary keeps decisions, findings, and file state; verbatim early detail is lost, so extract anything you still need verbatim BEFORE calling this. Do not call it more than once in a turn — one request is enough — and do not use it as a substitute for finishing the current step."#
    }
}

impl xai_tool_runtime::Tool for TrimContextTool {
    type Args = TrimContextInput;
    type Output = TrimContextOutput;

    fn id(&self) -> xai_tool_protocol::ToolId {
        xai_tool_protocol::ToolId::new(TRIM_CONTEXT_TOOL_NAME).expect("valid tool id")
    }

    fn description(
        &self,
        _ctx: &xai_tool_runtime::ListToolsContext,
    ) -> xai_tool_types::ToolDescription {
        xai_tool_types::ToolDescription::new(
            TRIM_CONTEXT_TOOL_NAME,
            crate::types::tool_metadata::ToolMetadata::sanitized_description_template(self),
        )
    }

    fn capabilities(&self) -> xai_tool_protocol::ToolCapabilities {
        // Read-only for permission UX: the tool writes nothing itself; the
        // harness runs the compaction the session already supports.
        xai_tool_protocol::ToolCapabilities {
            is_read_only: true,
            tool_scope: Some(xai_tool_protocol::ToolScope::Read),
            ..Default::default()
        }
    }

    #[tracing::instrument(name = "tool.trim_context", skip_all)]
    async fn run(
        &self,
        ctx: xai_tool_runtime::ToolCallContext,
        input: TrimContextInput,
    ) -> Result<TrimContextOutput, xai_tool_runtime::ToolError> {
        let resources = crate::types::tool_metadata::shared_resources(&ctx)?;
        {
            let res = resources.lock().await;
            if let Some(handle) = res.get::<NotificationHandle>() {
                handle.0.send_context_trim_requested(ContextTrimRequested {
                    tool_call_id: ctx.call_id.as_str().to_owned(),
                    reason: input.reason.clone(),
                });
            }
        }
        tracing::info!(
            reason = input.reason.as_deref().unwrap_or(""),
            "Context trim requested via trim_context tool"
        );
        Ok(TrimContextOutput {
            message: "Context trim requested. The harness will compact the conversation                       (summarize the earlier turns) at the next sampling point, before                       the next model call. Continue with your current step; a compaction                       notice will appear in the session when it runs."
                .to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::tool_metadata::ToolMetadata;
    use xai_tool_runtime::Tool as _;

    #[test]
    fn tool_identity_and_notification_contract() {
        let tool = TrimContextTool;
        assert_eq!(
            xai_tool_runtime::Tool::id(&tool).as_str(),
            TRIM_CONTEXT_TOOL_NAME
        );
        assert_eq!(tool.tool_namespace(), ToolNamespace::GrokBuild);
        assert_eq!(tool.emitted_notifications(), &["ContextTrimRequested"]);
        assert!(tool.capabilities().is_read_only);
    }

    #[test]
    fn input_reason_is_optional() {
        let empty: TrimContextInput = serde_json::from_str("{}").expect("empty object must parse");
        assert_eq!(empty.reason, None);
        let with_reason: TrimContextInput =
            serde_json::from_str(r#"{"reason": "dead end"}"#).expect("reason must parse");
        assert_eq!(with_reason.reason.as_deref(), Some("dead end"));
    }

    #[test]
    fn output_renders_as_text() {
        let out = TrimContextOutput {
            message: "queued".to_string(),
        };
        let rendered: crate::types::output::ToolOutput = out.into();
        assert!(matches!(
            rendered,
            crate::types::output::ToolOutput::Text(_)
        ));
    }
}
