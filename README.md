# harness-rs(CodexCli-clone)

学习标签目录 `CodexCli-clone`,对外代号 **harness-rs**:用 Rust 从零净室实现的沙箱化终端 Agent Harness,对标 [`openai/codex`](https://github.com/openai/codex) 的 Rust 线(Apache-2.0,研究 pin `rust-v0.172.0`)。

## MVP 范围

chat wire 单 provider、turn loop、rollout jsonl 持久化与 resume、shell + apply_patch、四档审批策略、MockSandbox(真实 Landlock/Seatbelt 为 stretch)、ratatui 最小 TUI、plan mode、exec 无头 JSONL。

## 快速开始(Day 1 骨架)

```bash
cargo test
cargo run -p harness-rs-exec -- hello
cargo fmt --all -- --check
```

需要真实模型时使用根目录 `.env.example` 的 `HARNESS_*` 变量;默认测试全部离线 mock。Day 1 骨架仅用 Rust 标准库,零外部依赖。

## 导航

- [30 天路线图](roadmap/roadmap-30d.md)
- [研究笔记 00 总览](docs/research/00-overview.md)
- [第三方署名](THIRD_PARTY_NOTICES.md) · [净室台账](docs/clean-room-log.md)
- 共用约定见仓库根 `shared/conventions.md`
