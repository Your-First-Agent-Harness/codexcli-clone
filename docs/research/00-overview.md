# 研究笔记 00 - 总览:openai/codex(Rust 线)

## 元信息
- 上游:`github.com/openai/codex`,Apache-2.0,D0(2026-11-28)核验 star 136,646,活跃
- 研究 pin:`rust-v0.172.0`
- 技术栈:Rust workspace(早期 TypeScript 版在 `codex/`,已弃用,主体为 `codex-rs/`)
- 净室批次:B0(D0 结构核验)

## 1. crate 地图(D0 实测,已从早期单 core 膨胀为多 crate)

| crate / 路径 | 职责 | 关注度 |
|---|---|---|
| `core` | 引擎库:thread、turn、client、配置、apply_patch、compact | 高,贯穿全程 |
| `core/src/codex_thread.rs` | thread 主驱动(早期 codex.rs 的演进) | 高,D6-D8 |
| `core/src/agent/`(含 turn、turn_metrics、child_config) | 单 turn 流程与子代理配置 | 高,D7-D8 |
| `core/src/client.rs`、`client_common.rs` | HTTP 客户端、wire 协议、流式解析 | 高,D5 |
| `core/src/config/` | config.toml 模型、permissions、network、schema.md(配置文档) | 高,D4/D12 |
| `core/src/apply_patch.rs` + `core/assets/tools/` | 自研补丁格式与工具提示词 | 高,D15-16 |
| `core/src/compact*.rs` | 上下文压缩系列 | 中,D25 |
| `tools/` | 工具体系独立 crate | 高,D9-D10 |
| `sandboxing/`、`cli/src/debug_sandbox/`(seatbelt)、`windows-sandbox-rs/` | 沙箱抽象与平台后端 | 高(只读设计),D13 |
| `thread-store/`、`state/`、`app-server-protocol/.../rollout.rs` | rollout 持久化与 resume | 高,D17-18 |
| `tui/` | ratatui+crossterm 界面 | 中,D21-22 |
| `exec/`、`cli/` | 无头 JSONL 与主 CLI | 高,D20 |
| `codex-mcp/` | MCP server 与沙箱元数据 | stretch |
| `user-verification/`、`user-input/` | 审批交互抽象 | 中,D12 |
| `worktree/`、`skills/`、`voice-host/`、`app-server*/` | 扩展能力 | 不研究/裁剪 |

## 2. 关键抽象(待精读补签名)

- Thread/turn:Submission 驱动一次 turn;ThreadState 组请求、流式解析模型响应、分派工具调用;`Op` 枚举向 UI 推事件
- rollout:会话落盘 jsonl(SessionMeta / response_item / event_msg 三类记录),resume 靠重放
- 沙箱策略:read-only / workspace-write(默认)/ danger-full-access;审批:untrusted / on-failure / on-request / never
- provider:每个 provider 配 base_url、env_key、wire_api(responses | chat);本项目只实现 chat
- apply_patch:类 unified-diff 的多文件增删改补丁,一次工具调用完成

## 3. MVP 裁剪(对接 harness-rs)

保留:chat wire、turn loop、rollout+resume、shell、apply_patch、四档审批、MockSandbox、ratatui 最小 TUI、plan mode、exec JSONL。
砍:responses wire、真实 Seatbelt/Landlock/Windows 沙箱(stretch)、MCP server 化、worktree、语音、app-server、远程/云能力。

## 4. 阅读顺序(对应路线图)

D4 config → D5 client → D6-D8 thread/turn/Op → D9-D11 tools → D12 permissions → D13 sandboxing(设计精读) → D15-16 apply_patch → D17-18 thread-store rollout → D20 exec → D21-22 tui。

## 5. 开放问题
- pin 版本中 turn 循环与 Op 事件的确切枚举变体(D7 读 `agent/` 与 tui 消费侧对账)
- MockSandbox 与真实沙箱共享的 trait 边界(D13 先画 trait 再决定 stretch 接入点)
- Rust 1.96 下 reqwest SSE 与 tokio 取消的配合(D5/D23 实测)
- 覆盖率工具的版本与 CI 固化方式；D027 先以 51 个通过测试和关键路径矩阵作为可审计替代，见 [质量门禁研究](07-quality-gates.md) 与 [ADR 0002](../adr/0002-d027-quality-gate.md)
