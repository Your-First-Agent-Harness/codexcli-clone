# harness-rs 30 天开发路线图(对标 openai/codex)

- 研究 pin:`openai/codex@rust-v0.172.0`(Apache-2.0;D0 已核验,上游已模块化为多 crate)
- 技术栈:Rust stable / cargo workspace(crates: core、exec、tui)
- 上游结构备注:主循环在 `codex-rs/core/src/codex_thread.rs` 与 `agent/`(turn);沙箱抽到 `codex-rs/sandboxing/` 与 `cli/src/debug_sandbox/`;工具在 `codex-rs/tools/` 与 `core/src/apply_patch.rs`;持久化在 `thread-store/`、`state/`;TUI 在 `tui/`,无头/CLI 在 `cli/`、`exec/`;MCP 在 `codex-mcp/`
- MVP 边界:chat wire 单 provider、turn loop、rollout jsonl + resume、shell + apply_patch、四档审批、MockSandbox(真实 Landlock/Seatbelt 为 stretch)、ratatui 最小 TUI、plan mode、exec 无头 JSONL
- 周主题:W1 Rust 热身+workspace+HTTP / W2 turn loop+工具+审批 / W3 补丁+rollout+TUI / W4 硬化 / D29-30 e2e

| Day | 当日目标 | 上游阅读点(pin rust-v0.172.0) | 交付物 | 验收命令 |
|---|---|---|---|---|
| D1 | workspace 骨架可运行 | `codex-rs/Cargo.toml` workspace 布局 | core/tui/exec 三 crate 占位 | `cargo test && cargo run -p harness-rs-exec -- hello` |
| D2 | Rust 热身:所有权/Result/thiserror | Rust Book 前 6 章(语言基础,非上游) | 解析器/错误链练习单测 | `cargo test` 绿 |
| D3 | tokio 热身:spawn/channel/select | tokio 官方 tutorial | 并发小练习 + 笔记 | 练习测试绿 |
| D4 | config.toml + provider 信息 | `core/src/config/mod.rs`、`network_config.rs` | serde 配置、env 读取 | 配置单测绿 |
| D5 | reqwest + chat SSE 流式客户端 | `core/src/client.rs`、`client_common.rs` | stream_chat(mockito 模拟 SSE) | mock 集成测试绿;LIVE 冒烟(gated) |
| D6 | ThreadState 与消息枚举 | `core/src/codex_thread.rs`、`thread-context-ids/` | ConversationItem/ResponseItem | serde round-trip 测试绿 |
| D7 | Op 事件枚举 + channel 推 UI | `core/src/agent/`(turn 与事件) | 事件通道(周 checkpoint) | 收集 Op 的测试绿 |
| D8 | turn loop v1(无工具流式回合) | `agent/` turn 驱动、Submission 语义 | 单回合流程 | mock SSE 驱动测试绿 |
| D9 | Tool trait + 注册表 | `codex-rs/tools/` 组织方式 | trait + registry | 单测绿 |
| D10 | shell 工具(argv、超时、截断) | tools 中的 shell 实现、`shell-command/` | tokio::process 封装 | 超时/失败测试绿 |
| D11 | chat wire tool_calls 解析与分派 | turn 中的工具分派段 | 多回合 loop 直到 finish | 脚本化 mock 多轮测试绿 |
| D12 | 审批策略四档 | `core/src/config/permissions.rs`、`user-verification/` | untrusted/on-failure/on-request/never | 表驱动单测绿 |
| D13 | Sandbox trait + MockSandbox | `sandboxing/`、`cli/src/debug_sandbox/seatbelt.rs`(只读设计) | cwd 允许列表/命令拦截模拟 | 违规拦截测试绿 |
| D14 | 集成 checkpoint:shell+审批+mock 沙箱 | 重读笔记 01/03/04 | 端到端 mock 场景 | 场景测试绿 |
| D15 | apply_patch 解析器(unified diff 子集) | `core/src/apply_patch.rs`、`core/assets/tools/` | 多文件 add/update/delete 解析 | golden fixture 测试绿 |
| D16 | 补丁应用 + 原子写 + 回滚 | apply_patch 执行路径 | 应用器 | tempdir 测试绿(含失败回滚) |
| D17 | rollout 持久化 | `thread-store/`、`app-server-protocol/.../rollout.rs` | `~/.harness-rs/sessions/**/rollout-*.jsonl` | 写/解析测试绿 |
| D18 | resume:重放 rollout 重建线程 | rollout resume 路径、`state/` | `resume <id>` | 杀进程后 resume 集成测试绿 |
| D19 | plan mode + update_plan 工具 | 上游 plan mode 与工具约束 | 计划清单 + 执行前批准门 | 计划门控测试绿 |
| D20 | exec crate:无头 JSONL 进出 | `codex-rs/exec/`(或 cli 无头入口) | 行分隔 JSON 协议 | 子进程驱动测试绿 |
| D21 | ratatui TUI 骨架:消费 Op 的事件循环 | `codex-rs/tui/` | crossterm+ratatui 主循环 | 后端无 panic 测试 + 手动检查 |
| D22 | TUI 审批面板与 diff 渲染 | tui 的审批/补丁界面 | y/n 对话框、补丁高亮 | 手动清单入日志 |
| D23 | 取消与优雅退出 | turn 取消传播、`async-utils/` | CancellationToken 式取消、SIGINT 清理 | 取消测试绿 |
| D24 | 重试退避、429、错误类型收敛 | client 错误处理 | thiserror 分类 + backoff | mock 故障注入绿 |
| D25 | 上下文装配与裁剪、clap 命令收口 | thread 请求组装、`compact*.rs` | chat/resume/exec 子命令 | `--help` 快照 + 单测绿 |
| D26 | 安全对抗:路径穿越、argv 注入、沙箱绕过 | sandboxing 设计原意 | 对抗测试组 | 对抗套件全绿 |
| D27 | clippy 零告警、doc 注释、覆盖率 | — | 质量门禁、发布清单、ADR、证据台账 | `cargo test --workspace`、`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --all-features -- -D warnings`、`cargo doc --workspace --all-features --no-deps` 绿；覆盖率工具未锁定时记录测试数，不宣称百分比 |
| D28 | 20 轮 soak + 崩溃恢复 | — | 稳定性测试 | soak + kill/resume 绿 |
| D29 | 临时 git 仓库 e2e(exec 与 TUI 两入口) | shared/e2e/README.md | e2e 脚本 | 通用夹具验收全过(mock + LIVE) |
| D30 | 复盘、tag v0.1.0、交接 P4 | — | retrospective、tag | tag + 清单签字 |

## 预定义裁剪清单(落后时按序砍)
1. 真实 Landlock/Seatbelt(保留 MockSandbox,D13)
2. ratatui TUI(D21-22,只保留 exec 无头)
3. plan mode(D19)
4. responses wire(本来就是 stretch,不实现)
