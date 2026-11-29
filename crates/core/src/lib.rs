//! Clean-room core primitives for a Codex-like turn engine.

use serde::{Deserialize, Serialize};
use std::fmt;

pub mod apply_patch;
pub mod approval;
pub mod cancellation;
pub mod client;
pub mod config;
pub mod context;
pub mod events;
pub mod plan;
pub mod rollout;
pub mod sandbox;
pub mod tools;
pub mod turn_runner;

pub use approval::{
    ApprovalDecision, ApprovalLedger, ApprovalPolicy, ApprovalRecord, ApprovalRequest,
};
pub use cancellation::CancellationToken;
pub use plan::{ExecutionPlan, PlanError, PlanStep, PlanStepStatus, PlanStore, UpdatePlanTool};
pub use rollout::{
    EventMsg, ResponseItem, ResumedRollout, RolloutError, RolloutRecord, RolloutReplay,
    RolloutStore, SessionMeta,
};
pub use sandbox::{
    MockSandbox, Sandbox, SandboxCommand, SandboxError, SandboxEvidence, SandboxOutput,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    Empty,
    InvalidNumber,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "input is empty"),
            Self::InvalidNumber => write!(f, "input is not a valid integer"),
        }
    }
}
impl std::error::Error for ParseError {}

pub fn parse_count(input: &str) -> Result<i64, ParseError> {
    let value = input.trim();
    if value.is_empty() {
        return Err(ParseError::Empty);
    }
    value.parse().map_err(|_| ParseError::InvalidNumber)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConversationItem {
    UserMessage(String),
    AssistantMessage(String),
    ToolCall { name: String, arguments: String },
    ToolResult { name: String, output: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    UserInput(String),
    AssistantDelta(String),
    ToolStarted { name: String },
    ToolFinished { name: String, output: String },
    TurnFinished,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThreadState {
    pub items: Vec<ConversationItem>,
    pub ops: Vec<Op>,
}

impl ThreadState {
    pub fn push_user(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.items.push(ConversationItem::UserMessage(text.clone()));
        self.ops.push(Op::UserInput(text));
    }

    pub fn push_assistant(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.items
            .push(ConversationItem::AssistantMessage(text.clone()));
        self.ops.push(Op::AssistantDelta(text));
    }

    /// Append a streamed assistant fragment to the current assistant message.
    pub fn append_assistant_delta(&mut self, text: impl Into<String>) {
        let text = text.into();
        match self.items.last_mut() {
            Some(ConversationItem::AssistantMessage(message)) => message.push_str(&text),
            _ => self
                .items
                .push(ConversationItem::AssistantMessage(text.clone())),
        }
        self.ops.push(Op::AssistantDelta(text));
    }
}

pub fn add(left: i64, right: i64) -> i64 {
    left + right
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_count_accepts_whitespace() {
        assert_eq!(parse_count(" 42 "), Ok(42));
    }
    #[test]
    fn parse_count_reports_typed_errors() {
        assert_eq!(parse_count(""), Err(ParseError::Empty));
        assert_eq!(parse_count("x"), Err(ParseError::InvalidNumber));
    }
    #[test]
    fn thread_records_items_and_ops() {
        let mut thread = ThreadState::default();
        thread.push_user("hello");
        thread.push_assistant("hi");
        assert_eq!(thread.items.len(), 2);
        assert_eq!(
            thread.ops,
            vec![
                Op::UserInput("hello".into()),
                Op::AssistantDelta("hi".into())
            ]
        );
    }

    #[test]
    fn thread_state_json_round_trip_preserves_all_message_variants() {
        let state = ThreadState {
            items: vec![
                ConversationItem::UserMessage("hello".into()),
                ConversationItem::AssistantMessage("hi".into()),
                ConversationItem::ToolCall {
                    name: "read_file".into(),
                    arguments: r#"{"path":"README.md"}"#.into(),
                },
                ConversationItem::ToolResult {
                    name: "read_file".into(),
                    output: "contents".into(),
                },
            ],
            ops: vec![
                Op::UserInput("hello".into()),
                Op::AssistantDelta("hi".into()),
                Op::ToolStarted {
                    name: "read_file".into(),
                },
                Op::ToolFinished {
                    name: "read_file".into(),
                    output: "contents".into(),
                },
                Op::TurnFinished,
            ],
        };

        let encoded = serde_json::to_string(&state).expect("state should serialize");
        let decoded: ThreadState =
            serde_json::from_str(&encoded).expect("state should deserialize");
        assert_eq!(decoded, state);
    }

    #[test]
    fn thread_state_rejects_unknown_top_level_fields() {
        let error = serde_json::from_str::<ThreadState>(r#"{"items":[],"ops":[],"extra":true}"#)
            .expect_err("unknown state fields must not be silently ignored");
        assert!(error.to_string().contains("unknown field"));
    }
}
