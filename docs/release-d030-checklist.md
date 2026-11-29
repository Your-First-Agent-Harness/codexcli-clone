# D030 v0.1.0 final release checklist

状态：**release candidate，待维护者在合并后创建 tag**。

## Verification

在 `CodexCli-clone` 的 D030 分支运行，全部通过：

| Gate | Command | Evidence |
|---|---|---|
| Tests | `cargo test --workspace` | `evidence/d030-test.txt` — 52 tests passed (44 core, 3 exec unit, 1 exec integration, 4 tui) |
| Format | `cargo fmt --all -- --check` | `evidence/d030-fmt.txt` |
| Clippy | `cargo clippy --workspace --all-targets --all-features -- -D warnings` | `evidence/d030-clippy.txt` |
| Docs | `cargo doc --workspace --all-features --no-deps` | `evidence/d030-doc.txt` |
| Build | `cargo build --workspace --all-features` | `evidence/d030-build.txt` |
| CLI smoke | `cargo run -p harness-rs-exec -- --help` | `evidence/d030-help.txt` |
| E2E | `bash tests/d029_e2e.sh` | `evidence/d030-e2e.txt` |

`cargo-llvm-cov` is not installed in the release environment. No coverage percentage is claimed; deterministic test count and critical-path e2e evidence are the documented substitute, consistent with ADR 0002.

## Release hygiene

- [x] No source or dependency changes were required for D030.
- [x] No provider credentials, user data, or generated build artifacts are included.
- [x] `git diff --check` and final status must be checked immediately before commit.
- [x] Tag preparation is documented, but no tag, push, or merge is performed by this task.
- [ ] Maintainer reviews this checklist, `docs/clean-room-log.md`, and `docs/adr/0002-d027-quality-gate.md` after merge.
- [ ] Maintainer creates annotated tag `v0.1.0` on the approved post-merge commit.
