# D030 retrospective — v0.1.0 final release prep

## Outcome

The 30-day CodexCli-clone MVP reached a release candidate on D030. The final validation suite passed without source changes. This work records the evidence and prepares, but does not create, the `v0.1.0` tag.

## What went well

- The workspace stayed offline-first and deterministic; all automated checks use mock providers.
- Quality gates introduced in D027 and the D029 temporary-repository e2e flow made final validation repeatable.
- Typed errors, append-only approval/sandbox ledgers, rollout replay, and transactional patching provide inspectable failure boundaries.
- Evidence is kept beside each milestone, making the release decision auditable.

## What was deliberately deferred

- Real Landlock/Seatbelt integration remains outside the MVP; `MockSandbox` is the tested boundary.
- A pinned coverage tool is not available in this environment, so no coverage percentage is reported.
- Provider-backed/live smoke tests and production packaging are not release gates for this offline candidate.

## Follow-ups for P4

1. Pin and run `cargo-llvm-cov` in CI, then replace the documented coverage proxy.
2. Add platform-specific real sandbox adapters and security tests.
3. Add CI matrix coverage for supported Rust versions and operating systems.
4. Define public configuration/provider compatibility and packaging policy before a production release.

## Handoff

The maintainer should review the release checklist, clean-room log, and ADR 0002; merge the approved D030 commit; then create the annotated `v0.1.0` tag. No tag, push, or merge was performed here.
