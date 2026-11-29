//! Single-turn orchestration over the chat client, thread state, and Op events.

use crate::client::{stream_chat, ChatDelta, ChatRequest, ClientError};
use crate::events::EventSender;
use crate::tools::{ToolError, ToolRegistry};
use crate::{ConversationItem, Op, ThreadState};
use reqwest::Client;
use serde_json::Value;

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
        self.state.push_user(user_input);
        self.emit_last();

        for delta in deltas {
            if !delta.text.is_empty() {
                self.state.append_assistant_delta(delta.text);
                self.emit_last();
            }
        }

        self.state.ops.push(Op::TurnFinished);
        self.emit_last();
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
