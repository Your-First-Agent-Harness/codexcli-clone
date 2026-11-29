# harness-rs release checklist

用于 D27 质量门禁及后续版本发布。D030 v0.1.0 final release prep 在 D030 分支完成；每次发布在干净工作树执行，并将命令输出保存到 `evidence/`。

## D030 v0.1.0 final release sign-off

- [x] 全量验证命令通过；详见 [`docs/release-d030-checklist.md`](release-d030-checklist.md) 与 `evidence/d030-*`。
- [x] 版本标签准备材料已审阅；详见 [`docs/release-v0.1.0-prep.md`](release-v0.1.0-prep.md)。
- [x] 复盘、净室台账和 ADR 已纳入发布审阅范围。
- [ ] 维护者在合并后的目标提交上创建 `v0.1.0`；本次 D030 仅提交，不创建 tag、不 push、不 merge。

## 必过门禁

- [ ] `cargo test --workspace`：所有单元、集成和文档测试通过；记录 workspace 测试总数。
- [ ] `cargo fmt --all -- --check`：无格式差异。
- [ ] `cargo clippy --workspace --all-targets --all-features -- -D warnings`：零 warning。
- [ ] `cargo doc --workspace --all-features --no-deps`：公共 API 文档生成成功且无 warning。
- [ ] 覆盖率工具可用时运行 `cargo llvm-cov --workspace --all-features --all-targets --fail-under-lines 70`；不可用时，以测试总数、关键路径测试清单和对应 evidence 作为 D27 的替代指标，并在 ledger 说明原因。

## 功能与安全回归

- [ ] `cargo run -p harness-rs-exec -- --help` 输出稳定。
- [ ] exec JSONL 集成测试通过。
- [ ] 路径穿越、相似前缀、符号链接和 argv 注入回归通过。
- [ ] rollout append/replay/resume 回归通过。
- [ ] 无真实 provider 密钥、用户数据或未审查生成物进入提交。

## 发布记录

- [ ] 更新 `CHANGELOG.md`（如存在）和对应 release note。
- [ ] 更新 `logs/dNN.md`、`evidence/dNN-*` 与 `evidence/dNN-ledger.jsonl`。
- [ ] 检查 `git diff --check`、`git status`，确认只包含预期文件。
- [ ] 由维护者审阅净室台账与 ADR，再创建 tag/发布 commit。

D030 的实际命令、结果和限制记录在 `docs/release-d030-checklist.md`；覆盖率工具不可用，因此未宣称覆盖率百分比。
