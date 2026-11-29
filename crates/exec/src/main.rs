//! 无头执行入口(Day 1 骨架)。
//!
//! 对标 codex-rs 的 exec/cli 无头模式;D20 在此实现行分隔 JSONL 协议。
//! 当前解析最小子命令并复用 core 的 rollout API。

use harness_rs_core::{add, RolloutStore};

const BANNER: &str = "harness-rs-exec v0.0.1 — clean-room headless agent (Day 1 skeleton)";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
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
            eprintln!("available: hello | resume <rollout.jsonl>");
            std::process::exit(1);
        }
    }
}
