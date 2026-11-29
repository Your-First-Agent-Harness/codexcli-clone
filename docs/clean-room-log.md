# 净室台账 - harness-rs

规则见 shared/conventions.md §1。每个研究/实现批次登记一行。

| 批次 | 日期 | 阅读的上游 pin 路径 | 产出模块 | 是否复制代码 | AI 提示是否含上游源码 | 备注 |
|---|---|---|---|---|---|---|
| B0 | 2026-11-28 | 仅仓库树与 README | docs/research/00-overview.md | 否 | 否 | D0 结构核验 |
| B1 | 2026-11-28 | Rust 基础、Result 与 typed error 行为笔记 | crates/core/src/lib.rs、logs/d02.md | 否 | 否 | parse_count 独立练习与错误链边界 |
| B2 | 2026-11-28 | Thread/ConversationItem/Op 行为笔记 | crates/core/src/lib.rs、logs/d03.md | 否 | 否 | ThreadState 与 UI operation 事件独立设计 |
| B7 | 2026-11-29 | 单 turn delta→ThreadState→Op channel 行为笔记 | crates/core/src/turn_runner.rs、logs/d08.md | 否 | 否 | 可注入 delta、状态先更新后广播独立设计 |
| B3 | 2026-11-28 | config.toml/provider env 行为约定 | crates/core/src/config.rs、logs/d04.md | 否 | 否 | serde TOML 配置、HARNESS_* 覆盖与密钥脱敏独立设计 |
| B4 | 2026-11-28 | D5 reqwest/SSE interface requirements; no upstream source | crates/core/src/client.rs, evidence/d005-test.txt | 否 | 否 | Deterministic loopback SSE mock; typed deltas and transport/parse errors |
| B5 | 2026-11-28 | D6 serde round-trip and message model requirements; no upstream source | crates/core/src/lib.rs, logs/d06.md | 否 | 否 | Explicit serde contract, all message/event variants round-trip, unknown thread fields rejected |
| B6 | 2026-11-28 | D7 cross-thread async event delivery requirements; no upstream source | crates/core/src/events.rs, logs/d07.md | 否 | 否 | Unbounded Tokio channel preserves accepted order and closes after the final sender is dropped |
| B8 | 2026-11-29 | D9 typed tool contract and registry behavior requirements; no upstream source | crates/core/src/tools.rs, logs/d09.md | 否 | 否 | Async JSON tool dispatch, unique names, deterministic registry ordering, typed errors |
| B9 | 2026-11-29 | D10 argv process behavior, timeout/truncation requirements; no upstream source | crates/core/src/tools.rs, logs/d10.md | 否 | 否 | Tokio process wrapper with typed spawn/timeout/non-zero errors; offline echo/sleep tests |
| B10 | 2026-11-29 | D11 chat wire tool_calls and multi-turn dispatch behavior; no upstream source | crates/core/src/client.rs, crates/core/src/turn_runner.rs, logs/d11.md | 否 | 否 | Streamed tool-call fragments are assembled by index and dispatched through ToolRegistry; offline evidence |
| B11 | 2026-11-29 | D024 public HTTP retry/backoff and pre-stream replay requirements; no upstream source | crates/core/src/client.rs, logs/d24.md | 否 | 否 | Typed 429/5xx/network errors, bounded exponential backoff, deterministic loopback mocks, and no retry after stream start |
