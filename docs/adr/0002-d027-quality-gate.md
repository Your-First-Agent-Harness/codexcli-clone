# ADR 0002: D027 quality gate uses deterministic test count when coverage tooling is unavailable

- Status: Accepted
- Date: 2026-11-29
- Scope: D027 release-readiness gate

## Context

The D027 roadmap asks for clippy, documentation comments, and coverage. The workspace is intentionally offline-friendly and does not currently pin a coverage tool or add a coverage service. Introducing one only for this gate would add a toolchain dependency and make the clean-room build less reproducible.

## Decision

The hard gates are workspace tests, rustfmt, clippy with `-D warnings`, and workspace documentation. For coverage, D027 records the deterministic test count and the exercised critical-path matrix as an interim proxy. A future release may replace this proxy with `cargo llvm-cov` after pinning the tool and its CI environment. Missing public API documentation should be fixed rather than suppressed.

D027 recorded 51 passing tests across core (43), exec (3 unit + 1 integration), and tui (4), plus successful doc-tests (0). The critical paths include approvals, sandbox containment, argv execution, patch transactions, rollout replay/resume, cancellation, JSONL protocol, and TUI rendering.

## Consequences

- The gate is reproducible with the repository's Rust toolchain and no network-only service.
- Test count is not line coverage and must not be represented as a percentage.
- The release checklist explicitly requires a real coverage run when `cargo llvm-cov` is available, and requires the substitution to be disclosed in evidence and the ledger.
