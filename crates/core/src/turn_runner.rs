//! Single-turn orchestration over the chat client, thread state, and Op events.

use crate::client::{stream_chat, ChatDelta, ChatRequest, ClientError};
use crate::events::EventSender;
use crate::{Op, ThreadState};
use reqwest::Client;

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
                    finish_reason: None,
                },
                ChatDelta {
                    text: "lo".into(),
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
