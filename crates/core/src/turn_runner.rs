//! Single-turn orchestration over the chat client, thread state, and Op events.

use crate::approval::{evaluate_shell, ApprovalDecision, ApprovalLedger, ApprovalPolicy};
use crate::cancellation::CancellationToken;
use crate::client::{stream_chat, ChatDelta, ChatRequest, ClientError};
use crate::events::EventSender;
use crate::plan::PlanStore;
use crate::sandbox::{Sandbox, SandboxCommand, SandboxError, SandboxOutput};
use crate::tools::{ShellArguments, ToolError, ToolRegistry};
use crate::{ConversationItem, Op, ThreadState};
use reqwest::Client;
use serde_json::Value;
use std::fmt;

/// Drives one user submission through a finite stream of assistant deltas.
///
/// The delta iterator is intentionally injectable so tests can run without a
/// network service. Every operation is applied to `state` before it is sent to
/// the UI event channel, keeping the two views in lockstep.
#[derive(Debug)]
pub struct TurnRunner {
    pub state: ThreadState,
    events: EventSender,
}

impl TurnRunner {
    pub fn new(state: ThreadState, events: EventSender) -> Self {
        Self { state, events }
    }

    pub fn run<I>(&mut self, user_input: impl Into<String>, deltas: I)
    where
        I: IntoIterator<Item = ChatDelta>,
    {
        self.run_with_cancellation(user_input, deltas, &CancellationToken::new());
    }

    pub fn run_with_cancellation<I>(
        &mut self,
        user_input: impl Into<String>,
        deltas: I,
        token: &CancellationToken,
    ) where
        I: IntoIterator<Item = ChatDelta>,
    {
        self.state.push_user(user_input);
        self.emit_last();
        for delta in deltas {
            if token.is_cancelled() {
                return;
            }
            if !delta.text.is_empty() {
                self.state.append_assistant_delta(delta.text);
                self.emit_last();
            }
        }
        if !token.is_cancelled() {
            self.state.ops.push(Op::TurnFinished);
            self.emit_last();
        }
    }

    /// Run the same flow using the existing HTTP streaming client.
    pub async fn run_client(
        &mut self,
        client: &Client,
        endpoint: &str,
        request: &ChatRequest,
        user_input: impl Into<String>,
    ) -> Result<(), ClientError> {
        let deltas = stream_chat(client, endpoint, request).await?;
        self.run(user_input, deltas);
        Ok(())
    }

    /// Runs scripted/provider deltas, dispatching every complete tool call.
    /// A tool call is a turn boundary: its result is recorded so the caller can
    /// send the updated conversation back to the model for the next turn.
    pub async fn run_with_tools<I>(
        &mut self,
        user_input: impl Into<String>,
        deltas: I,
        registry: &ToolRegistry,
    ) -> Result<(), ToolError>
    where
        I: IntoIterator<Item = ChatDelta>,
    {
        self.state.push_user(user_input);
        self.emit_last();
        let mut calls =
            std::collections::BTreeMap::<usize, (Option<String>, String, String)>::new();
        for delta in deltas {
            if !delta.text.is_empty() {
                self.state.append_assistant_delta(delta.text);
                self.emit_last();
            }
            for call in delta.tool_calls {
                let entry = calls.entry(call.index).or_insert_with(|| {
                    (
                        call.id.clone(),
                        call.name.clone().unwrap_or_default(),
                        String::new(),
                    )
                });
                if entry.0.is_none() {
                    entry.0 = call.id;
                }
                if !call.name.as_deref().unwrap_or_default().is_empty() {
                    entry.1 = call.name.unwrap();
                }
                entry.2.push_str(&call.arguments);
            }
        }
        for (_, (_, name, arguments)) in calls {
            let parsed: Value = serde_json::from_str(&arguments)
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?;
            self.state.items.push(ConversationItem::ToolCall {
                name: name.clone(),
                arguments,
            });
            self.state.ops.push(Op::ToolStarted { name: name.clone() });
            self.emit_last();
            let result = registry.dispatch(&name, parsed).await?;
            self.state.items.push(ConversationItem::ToolResult {
                name: name.clone(),
                output: result.output.clone(),
            });
            self.state.ops.push(Op::ToolFinished {
                name,
                output: result.output,
            });
            self.emit_last();
        }
        self.state.ops.push(Op::TurnFinished);
        self.emit_last();
        Ok(())
    }

    fn emit_last(&self) {
        if let Some(operation) = self.state.ops.last() {
            // A closed UI channel must not invalidate the committed thread.
            let _ = self.events.send(operation.clone());
        }
    }
}

/// Deterministic core runner for a shell turn. It composes the approval gate
/// and sandbox boundary before committing tool events to the thread.
#[derive(Debug)]
pub struct CoreRunner<S> {
    pub state: ThreadState,
    pub sandbox: S,
    pub approvals: ApprovalLedger,
    policy: ApprovalPolicy,
    pub plan: PlanStore,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreRunnerError {
    ApprovalRequired,
    Sandbox(SandboxError),
}

impl fmt::Display for CoreRunnerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ApprovalRequired => write!(f, "approval required for shell command"),
            Self::Sandbox(error) => write!(f, "sandbox execution failed: {error}"),
        }
    }
}

impl std::error::Error for CoreRunnerError {}

impl From<SandboxError> for CoreRunnerError {
    fn from(error: SandboxError) -> Self {
        Self::Sandbox(error)
    }
}

impl<S: Sandbox> CoreRunner<S> {
    pub fn new(state: ThreadState, sandbox: S, policy: ApprovalPolicy) -> Self {
        Self {
            state,
            sandbox,
            approvals: ApprovalLedger::default(),
            policy,
            plan: PlanStore::new(),
        }
    }

    /// Approve the current plan. Until this is called, shell execution is blocked.
    pub fn approve_plan(&self) {
        self.plan.approve();
    }

    /// Run one shell request without spawning a host process. Approval is
    /// recorded first; the sandbox is only touched after an Allow decision.
    pub fn run_shell(
        &mut self,
        user_input: impl Into<String>,
        cwd: impl Into<std::path::PathBuf>,
        args: ShellArguments,
        requested: bool,
        failed: bool,
    ) -> Result<SandboxOutput, CoreRunnerError> {
        self.state.push_user(user_input);
        if let Some(plan) = self.plan.get() {
            if !plan.approved {
                return Err(CoreRunnerError::ApprovalRequired);
            }
        }
        let decision = evaluate_shell(self.policy, &args, requested, failed, &mut self.approvals);
        if decision == ApprovalDecision::Ask {
            return Err(CoreRunnerError::ApprovalRequired);
        }
        let command = SandboxCommand {
            argv: args.argv.clone(),
            cwd: cwd.into(),
        };
        self.state.items.push(ConversationItem::ToolCall {
            name: "shell".into(),
            arguments: serde_json::to_string(&args).expect("shell arguments serialize"),
        });
        self.state.ops.push(Op::ToolStarted {
            name: "shell".into(),
        });
        let output = self.sandbox.execute(command)?;
        let rendered = serde_json::to_string(&output).expect("sandbox output serializes");
        self.state.items.push(ConversationItem::ToolResult {
            name: "shell".into(),
            output: rendered.clone(),
        });
        self.state.ops.push(Op::ToolFinished {
            name: "shell".into(),
            output: rendered,
        });
        self.state.ops.push(Op::TurnFinished);
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::op_event_channel;

    #[tokio::test]
    async fn scripted_stream_updates_state_and_emits_ordered_ops() {
        let (sender, mut stream) = op_event_channel();
        let mut runner = TurnRunner::new(ThreadState::default(), sender);
        runner.run(
            "hello",
            [
                ChatDelta {
                    text: "hel".into(),
                    tool_calls: vec![],
                    finish_reason: None,
                },
                ChatDelta {
                    text: "lo".into(),
                    tool_calls: vec![],
                    finish_reason: Some("stop".into()),
                },
            ],
        );
        let mut events = Vec::new();
        for _ in 0..4 {
            events.push(stream.next().await.expect("turn event"));
        }
        assert_eq!(
            runner.state.items,
            vec![
                crate::ConversationItem::UserMessage("hello".into()),
                crate::ConversationItem::AssistantMessage("hello".into()),
            ]
        );
        assert_eq!(events, runner.state.ops);
        assert_eq!(events.last(), Some(&Op::TurnFinished));
    }

    #[tokio::test]
    async fn dispatches_scripted_tool_call_and_records_result() {
        let (sender, mut stream) = op_event_channel();
        let mut registry = ToolRegistry::new();
        registry.register(crate::tools::ShellTool::new()).unwrap();
        let mut runner = TurnRunner::new(ThreadState::default(), sender);
        runner
            .run_with_tools(
                "run",
                [ChatDelta {
                    text: String::new(),
                    tool_calls: vec![crate::client::ChatToolCall {
                        index: 0,
                        id: Some("call".into()),
                        name: Some("shell".into()),
                        arguments: r#"{"argv":["echo","ok"]}"#.into(),
                    }],
                    finish_reason: Some("tool_calls".into()),
                }],
                &registry,
            )
            .await
            .unwrap();
        let mut events = Vec::new();
        for _ in 0..4 {
            events.push(stream.next().await.unwrap());
        }
        assert!(matches!(events[1], Op::ToolStarted { ref name } if name == "shell"));
        assert!(matches!(events[2], Op::ToolFinished { ref output, .. } if output.contains("ok")));
        assert!(matches!(
            runner.state.items.last(),
            Some(ConversationItem::ToolResult { .. })
        ));
    }

    #[test]
    fn core_runner_composes_approval_and_mock_sandbox_deterministically() {
        let sandbox = crate::MockSandbox::new()
            .allow_cwd("/work")
            .intercept_success(vec!["printf".into(), "ok".into()], "ok");
        let mut runner = CoreRunner::new(ThreadState::default(), sandbox, ApprovalPolicy::Never);
        let output = runner
            .run_shell(
                "run command",
                "/work/project",
                ShellArguments {
                    argv: vec!["printf".into(), "ok".into()],
                    timeout_ms: None,
                    max_output_bytes: None,
                },
                false,
                false,
            )
            .expect("approved command should execute in mock sandbox");
        assert_eq!(output.stdout, "ok");
        assert_eq!(runner.approvals.ledger().len(), 1);
        assert_eq!(runner.sandbox.ledger().len(), 1);
        assert_eq!(runner.state.ops.last(), Some(&Op::TurnFinished));
    }

    #[test]
    fn core_runner_requires_plan_approval_before_execution() {
        let sandbox = crate::MockSandbox::new()
            .allow_cwd("/work")
            .intercept_success(vec!["printf".into(), "ok".into()], "ok");
        let mut runner = CoreRunner::new(ThreadState::default(), sandbox, ApprovalPolicy::Never);
        runner
            .plan
            .update(
                vec![crate::PlanStep {
                    step: "run the command".into(),
                    status: crate::PlanStepStatus::InProgress,
                }],
                Some("execution requires explicit approval".into()),
            )
            .unwrap();
        let args = ShellArguments {
            argv: vec!["printf".into(), "ok".into()],
            timeout_ms: None,
            max_output_bytes: None,
        };
        assert_eq!(
            runner.run_shell("run", "/work", args.clone(), false, false),
            Err(CoreRunnerError::ApprovalRequired)
        );
        assert!(runner.sandbox.ledger().is_empty());
        runner.approve_plan();
        assert_eq!(
            runner
                .run_shell("run", "/work", args, false, false)
                .unwrap()
                .stdout,
            "ok"
        );
    }

    #[test]
    fn core_runner_never_touches_sandbox_when_approval_is_required() {
        let sandbox = crate::MockSandbox::new().allow_cwd("/work");
        let mut runner =
            CoreRunner::new(ThreadState::default(), sandbox, ApprovalPolicy::Untrusted);
        assert_eq!(
            runner.run_shell(
                "run command",
                "/work",
                ShellArguments {
                    argv: vec!["printf".into(), "ok".into()],
                    timeout_ms: None,
                    max_output_bytes: None
                },
                false,
                false
            ),
            Err(CoreRunnerError::ApprovalRequired)
        );
        assert_eq!(runner.sandbox.ledger().len(), 0);
        assert_eq!(runner.approvals.ledger().len(), 1);
    }

    #[test]
    fn cancellation_stops_turn_without_commit_marker() {
        let (sender, _stream) = op_event_channel();
        let mut runner = TurnRunner::new(ThreadState::default(), sender);
        let token = CancellationToken::new();
        token.cancel();
        runner.run_with_cancellation(
            "cancelled",
            [ChatDelta {
                text: "ignored".into(),
                tool_calls: vec![],
                finish_reason: None,
            }],
            &token,
        );
        assert_eq!(runner.state.ops, vec![Op::UserInput("cancelled".into())]);
    }

    #[tokio::test]
    async fn empty_deltas_still_complete_a_turn() {
        let (sender, mut stream) = op_event_channel();
        let mut runner = TurnRunner::new(ThreadState::default(), sender);
        runner.run("ping", std::iter::empty());
        let events = vec![
            stream.next().await.expect("user event"),
            stream.next().await.expect("finish event"),
        ];
        assert_eq!(events, vec![Op::UserInput("ping".into()), Op::TurnFinished]);
    }
}
