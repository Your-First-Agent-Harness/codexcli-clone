# 研究笔记 07：质量门禁与可复现证据

## 结论

D027 对当前 workspace 采用四项可复现门禁：workspace tests、rustfmt、clippy（全部 target/features 且 warning 即失败）和 workspace rustdoc。覆盖率工具尚未纳入锁定 toolchain，因此本日不伪造覆盖率百分比；以 51 个通过测试和关键路径矩阵记录测试深度，并把 `cargo llvm-cov` 列为可用时的发布要求。

## 关键路径矩阵

| 区域 | 证据 | 测试数/范围 |
|---|---|---|
| core | `evidence/d027-test.txt` | 43：审批、配置、SSE/retry、turn、工具/argv、sandbox、patch、rollout、取消 |
| exec | `evidence/d027-test.txt` | 4：3 unit + JSONL 子进程集成 |
| tui | `evidence/d027-test.txt` | 4：事件循环、approval panel、diff、TestBackend |
| 文档 | `evidence/d027-doc.txt` | workspace doc generation succeeds; 0 doc-tests |

## 取舍

测试数量是可审计的回归信号，但不是代码行覆盖率。发布清单要求在未来固定 `cargo llvm-cov` 的版本和 CI 环境后，改用实际覆盖率阈值。该决策记录在 [ADR 0002](../adr/0002-d027-quality-gate.md)。
