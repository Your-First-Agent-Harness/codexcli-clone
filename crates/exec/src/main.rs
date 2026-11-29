//! Headless CLI and newline-delimited JSON protocol.

use clap::{Parser, Subcommand};
use harness_rs_core::{add, RolloutStore};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Write};

const BANNER: &str = "harness-rs-exec v0.0.1 — clean-room headless agent (Day 1 skeleton)";

#[derive(Debug, Parser)]
#[command(
    name = "harness-rs-exec",
    version,
    about = "Clean-room headless Codex-like agent"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Use the stable JSONL protocol instead of a subcommand.
    #[arg(long)]
    jsonl: bool,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Start a new chat turn.
    Chat { prompt: Option<String> },
    /// Resume an append-only rollout.
    Resume { rollout: String },
    /// Execute a one-shot prompt.
    Exec { prompt: Option<String> },
}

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
        "chat" | "exec" | "turn" => match request.input.or(request.prompt) {
            Some(text) if !text.trim().is_empty() => ProtocolMessage::Result { command, text },
            _ => error(
                "missing_input",
                "request requires non-empty input or prompt",
            ),
        },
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

fn run_command(command: Command) -> i32 {
    match command {
        Command::Chat { prompt } | Command::Exec { prompt } => {
            if let Some(prompt) = prompt.filter(|p| !p.trim().is_empty()) {
                println!("{prompt}");
                0
            } else {
                eprintln!("prompt is required");
                2
            }
        }
        Command::Resume { rollout } => match RolloutStore::open(rollout).resume() {
            Ok(session) => {
                println!(
                    "resumed {} ({} records, {} items, {} ops)",
                    session.metadata().id,
                    session.records().len(),
                    session.state().items.len(),
                    session.state().ops.len()
                );
                0
            }
            Err(error) => {
                eprintln!("resume failed: {error}");
                1
            }
        },
    }
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    if cli.jsonl {
        if let Err(error) = run_protocol() {
            eprintln!("protocol failed: {error}");
            std::process::exit(1);
        }
        return;
    }
    let Some(command) = cli.command else {
        println!("{BANNER}");
        println!("hello from harness-rs (core::add(2, 3) = {})", add(2, 3));
        return;
    };
    std::process::exit(run_command(command));
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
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
    #[test]
    fn help_snapshot_is_stable() {
        let mut command = Cli::command();
        let mut bytes = Vec::new();
        command.write_long_help(&mut bytes).unwrap();
        let help = String::from_utf8(bytes).unwrap();
        assert!(help.contains("chat"));
        assert!(help.contains("resume"));
        assert!(help.contains("exec"));
    }
}
