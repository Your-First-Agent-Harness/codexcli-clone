//! 无头执行入口(Day 1 骨架)。
//!
//! 对标 codex-rs 的 exec/cli 无头模式;D20 在此实现行分隔 JSONL 协议。
//! 当前仅解析子命令并复用 core 的热身函数验证链路。

use harness_rs_core::add;

const BANNER: &str = "harness-rs-exec v0.0.1 — clean-room headless agent (Day 1 skeleton)";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("hello");

    match command {
        "hello" => {
            println!("{BANNER}");
            println!("hello from harness-rs (core::add(2, 3) = {})", add(2, 3));
        }
        other => {
            eprintln!("unknown command: {other}");
            eprintln!("available: hello");
            std::process::exit(1);
        }
    }
}
