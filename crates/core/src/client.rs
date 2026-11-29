//! Small, provider-neutral chat completion client with deterministic SSE parsing.

use futures_util::StreamExt;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Serialize)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub stream: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatToolCall {
    pub index: usize,
    pub id: Option<String>,
    pub name: Option<String>,
    pub arguments: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatDelta {
    pub text: String,
    pub tool_calls: Vec<ChatToolCall>,
    pub finish_reason: Option<String>,
}

#[derive(Debug)]
pub enum ClientError {
    Request(reqwest::Error),
    Http {
        status: reqwest::StatusCode,
        body: String,
    },
    Body(reqwest::Error),
    InvalidUtf8(std::str::Utf8Error),
    InvalidEvent(serde_json::Error),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Request(e) => write!(f, "request failed: {e}"),
            Self::Http { status, body } => write!(f, "HTTP {status}: {body}"),
            Self::Body(e) => write!(f, "response body failed: {e}"),
            Self::InvalidUtf8(e) => write!(f, "SSE is not UTF-8: {e}"),
            Self::InvalidEvent(e) => write!(f, "invalid chat SSE event: {e}"),
        }
    }
}
impl std::error::Error for ClientError {}

#[derive(Debug, Deserialize)]
struct WireEvent {
    choices: Vec<WireChoice>,
}
#[derive(Debug, Deserialize)]
struct WireChoice {
    delta: Option<WireDelta>,
    finish_reason: Option<String>,
}
#[derive(Debug, Deserialize)]
struct WireDelta {
    content: Option<String>,
    tool_calls: Option<Vec<WireToolCall>>,
}
#[derive(Debug, Deserialize)]
struct WireToolCall {
    index: usize,
    id: Option<String>,
    function: Option<WireFunction>,
}
#[derive(Debug, Deserialize)]
struct WireFunction {
    name: Option<String>,
    arguments: Option<String>,
}

/// POST a streaming chat request and decode each SSE data event as it arrives.
/// The function retains event order and returns only after the stream completes.
pub async fn stream_chat(
    client: &Client,
    endpoint: &str,
    request: &ChatRequest,
) -> Result<Vec<ChatDelta>, ClientError> {
    let response = client
        .post(endpoint)
        .json(request)
        .send()
        .await
        .map_err(ClientError::Request)?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.map_err(ClientError::Body)?;
        return Err(ClientError::Http { status, body });
    }

    let mut bytes = response.bytes_stream();
    let mut pending = Vec::new();
    let mut output = Vec::new();
    while let Some(chunk) = bytes.next().await {
        let chunk = chunk.map_err(ClientError::Body)?;
        pending.extend_from_slice(&chunk);
        while let Some(pos) = pending.windows(2).position(|w| w == b"\n\n") {
            let event = pending.drain(..pos + 2).collect::<Vec<_>>();
            if let Some(delta) = parse_event(&event)? {
                output.push(delta);
            }
        }
    }
    if !pending.iter().all(|byte| byte.is_ascii_whitespace()) {
        return Err(ClientError::InvalidEvent(
            serde_json::from_str::<WireEvent>("incomplete SSE event").unwrap_err(),
        ));
    }
    Ok(output)
}

fn parse_event(event: &[u8]) -> Result<Option<ChatDelta>, ClientError> {
    let text = std::str::from_utf8(event).map_err(ClientError::InvalidUtf8)?;
    let mut data = String::new();
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("data:") {
            data.push_str(value.trim_start());
        }
    }
    if data.is_empty() || data == "[DONE]" {
        return Ok(None);
    }
    let parsed: WireEvent = serde_json::from_str(&data).map_err(ClientError::InvalidEvent)?;
    let choice = parsed.choices.first();
    Ok(choice.map(|choice| {
        let delta = choice.delta.as_ref();
        ChatDelta {
            text: delta
                .and_then(|delta| delta.content.clone())
                .unwrap_or_default(),
            tool_calls: delta
                .and_then(|delta| delta.tool_calls.as_ref())
                .into_iter()
                .flatten()
                .map(|call| ChatToolCall {
                    index: call.index,
                    id: call.id.clone(),
                    name: call
                        .function
                        .as_ref()
                        .and_then(|function| function.name.clone()),
                    arguments: call
                        .function
                        .as_ref()
                        .and_then(|function| function.arguments.clone())
                        .unwrap_or_default(),
                })
                .collect(),
            finish_reason: choice.finish_reason.clone(),
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn streams_mock_sse_deltas_without_external_service() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 1024];
            let _ = socket.read(&mut request).await.unwrap();
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n")
                .await
                .unwrap();
            socket
                .write_all(b"data: {\"choices\":[{\"delta\":{\"content\":\"hel\"}}]}\n\n")
                .await
                .unwrap();
            socket.write_all(b"data: {\"choices\":[{\"delta\":{\"content\":\"lo\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n").await.unwrap();
        });
        let request = ChatRequest {
            model: "mock".into(),
            messages: vec![],
            stream: true,
        };
        let deltas = stream_chat(&Client::new(), &format!("http://{address}"), &request)
            .await
            .unwrap();
        assert_eq!(
            deltas,
            vec![
                ChatDelta {
                    text: "hel".into(),
                    tool_calls: vec![],
                    finish_reason: None
                },
                ChatDelta {
                    text: "lo".into(),
                    tool_calls: vec![],
                    finish_reason: Some("stop".into())
                }
            ]
        );
    }

    #[test]
    fn malformed_event_is_typed_error() {
        assert!(matches!(
            parse_event(b"data: nope\n\n"),
            Err(ClientError::InvalidEvent(_))
        ));
    }
}
