# v0.1.0 tag preparation

## Scope

`v0.1.0` is the first release candidate for the clean-room `harness-rs` MVP: offline mock-provider chat/turn execution, rollout resume, shell and patch tools, approval policy, mock sandbox, deterministic TUI, and headless JSONL execution.

## Candidate

- Branch: `D030`
- Base before release docs: `3e1a325d547e8f5587c009edd5420a89bcb4dc23`
- Planned tag: `v0.1.0`
- Required order: review checklist and evidence → merge approved D030 commit → create annotated tag → publish release.

This task intentionally stops before merge, tag, and push.

## Release notes

- Deterministic, offline test suite across core, exec, and TUI crates.
- JSONL exec protocol and rollout resume are covered by subprocess/e2e evidence.
- Shell execution uses argv-safe dispatch with approval and sandbox evidence.
- Apply-patch transactions, retry/error typing, cancellation, plan approval, and context trimming are tested.
- Coverage percentage is not claimed because `cargo-llvm-cov` is not installed; the release records the test count and critical-path evidence instead.

## Maintainer commands after merge

```sh
git show --check HEAD
git tag -a v0.1.0 -m "Release v0.1.0"
git push origin v0.1.0
```

Do not run these commands until the maintainer has reviewed `docs/release-d030-checklist.md`, the clean-room log, and ADR 0002.
