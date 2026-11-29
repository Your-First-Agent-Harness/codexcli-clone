//! Cross-thread operation events with an asynchronous receiving side.
//!
//! The channel is deliberately unbounded: producers such as tool workers must
//! not block while the UI (or another consumer) is between render ticks.

use crate::Op;
use tokio::sync::mpsc;

/// The sending half of an operation event stream.
#[derive(Clone, Debug)]
pub struct EventSender {
    sender: mpsc::UnboundedSender<Op>,
}

/// The asynchronous receiving half of an operation event stream.
pub struct EventStream {
    receiver: mpsc::UnboundedReceiver<Op>,
}

/// Create a cross-thread operation event channel.
///
/// Events are yielded in the order in which the channel accepts them. Once
/// every [`EventSender`] is dropped, [`EventStream::next`] returns `None`.
pub fn channel() -> (EventSender, EventStream) {
    let (sender, receiver) = mpsc::unbounded_channel();
    (EventSender { sender }, EventStream { receiver })
}

impl EventSender {
    /// Publish an operation, returning `false` if the stream was closed.
    pub fn send(&self, event: Op) -> bool {
        self.sender.send(event).is_ok()
    }
}

impl EventStream {
    /// Wait asynchronously for the next operation, or return `None` on close.
    pub async fn next(&mut self) -> Option<Op> {
        self.receiver.recv().await
    }

    /// Collect all remaining operations until all senders are dropped.
    pub async fn collect(mut self) -> Vec<Op> {
        let mut events = Vec::new();
        while let Some(event) = self.receiver.recv().await {
            events.push(event);
        }
        events
    }
}

/// Names which make the operation-specific API explicit at call sites.
pub type OpEventSender = EventSender;
/// Names which make the operation-specific API explicit at call sites.
pub type OpEventStream = EventStream;
/// Construct an operation event stream.
pub fn op_event_channel() -> (OpEventSender, OpEventStream) {
    channel()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[tokio::test]
    async fn preserves_order_from_a_cross_thread_producer() {
        let (sender, mut stream) = op_event_channel();
        let producer = thread::spawn(move || {
            for event in [
                Op::UserInput("hello".into()),
                Op::AssistantDelta("world".into()),
                Op::TurnFinished,
            ] {
                assert!(sender.send(event));
            }
        });

        let mut received = Vec::new();
        while let Some(event) = stream.next().await {
            received.push(event);
            if received.len() == 3 {
                break;
            }
        }
        producer.join().expect("producer should finish");
        assert_eq!(
            received,
            vec![
                Op::UserInput("hello".into()),
                Op::AssistantDelta("world".into()),
                Op::TurnFinished,
            ]
        );
    }

    #[tokio::test]
    async fn stream_closes_after_last_sender_is_dropped() {
        let (sender, mut stream) = op_event_channel();
        assert!(sender.send(Op::TurnFinished));
        drop(sender);
        assert_eq!(stream.next().await, Some(Op::TurnFinished));
        assert_eq!(stream.next().await, None);
    }
}
