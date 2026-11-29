//! Headless newline-delimited JSON protocol for one-shot turns.

use harness_rs_core::{add, RolloutStore};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Write};

const BANNER: &str = "harness-rs-exec v0.0.1 — clean-room headless agent (Day 1 skeleton)";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TurnRequest {
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    input: Option<String>,
    #[serde(default)]
    prompt: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ProtocolMessage {
    Result { command: String, text: String },
    Error { code: String, message: String },
}

fn handle(line: &str) -> ProtocolMessage {
    let request: TurnRequest = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(parse_error) => return error("invalid_json", parse_error.to_string()),
    };
    let command = request.command.unwrap_or_else(|| "chat".into());
    match command.as_str() {
        "chat" | "exec" | "turn" => {
            let text = request.input.or(request.prompt);
            match text {
                Some(text) if !text.trim().is_empty() => ProtocolMessage::Result { command, text },
                _ => error(
                    "missing_input",
                    "request requires non-empty input or prompt",
                ),
            }
        }
        other => error("unknown_command", format!("unsupported command: {other}")),
    }
}

fn error(code: impl Into<String>, message: impl Into<String>) -> ProtocolMessage {
    ProtocolMessage::Error {
        code: code.into(),
        message: message.into(),
    }
}

fn run_protocol() -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        serde_json::to_writer(&mut stdout, &handle(&line)).map_err(io::Error::other)?;
        stdout.write_all(b"\n")?;
        stdout.flush()?;
    }
    Ok(())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--jsonl") {
        let protocol = tokio::task::spawn_blocking(run_protocol);
        tokio::select! {
            result = protocol => match result {
                Ok(Ok(())) => {}
                Ok(Err(error)) => { eprintln!("protocol failed: {error}"); std::process::exit(1); }
                Err(error) => { eprintln!("protocol task failed: {error}"); std::process::exit(1); }
            },
            signal = tokio::signal::ctrl_c() => match signal {
                Ok(()) => eprintln!("received SIGINT; shutting down gracefully"),
                Err(error) => { eprintln!("signal handler failed: {error}"); std::process::exit(1); }
            },
        }
        return;
    }
    let command = args.first().map(String::as_str).unwrap_or("hello");
    match command {
        "hello" => {
            println!("{BANNER}");
            println!("hello from harness-rs (core::add(2, 3) = {})", add(2, 3));
        }
        "resume" => {
            let Some(path) = args.get(1) else {
                eprintln!("usage: resume <rollout.jsonl>");
                std::process::exit(2);
            };
            match RolloutStore::open(path).resume() {
                Ok(session) => println!(
                    "resumed {} ({} records, {} items, {} ops)",
                    session.metadata().id,
                    session.records().len(),
                    session.state().items.len(),
                    session.state().ops.len()
                ),
                Err(error) => {
                    eprintln!("resume failed: {error}");
                    std::process::exit(1);
                }
            }
        }
        other => {
            eprintln!("unknown command: {other}");
            eprintln!("available: hello | resume <rollout.jsonl> | --jsonl");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_returns_structured_turn_result() {
        let output = serde_json::to_value(handle(r#"{"command":"chat","input":"hello"}"#)).unwrap();
        assert_eq!(output["type"], "result");
        assert_eq!(output["text"], "hello");
    }

    #[test]
    fn protocol_returns_structured_errors() {
        let output = serde_json::to_value(handle(r#"{"command":"exec"}"#)).unwrap();
        assert_eq!(output["type"], "error");
        assert_eq!(output["code"], "missing_input");
    }
}
