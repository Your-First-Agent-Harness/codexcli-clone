#!/usr/bin/env bash
# D029: exercise the two user-facing entry points and the durable core flow.
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT"
TMP=$(mktemp -d "${TMPDIR:-/tmp}/harness-d029.XXXXXX")
trap 'rm -rf "$TMP"' EXIT

printf '%s\n' '[d029] create temporary git repository'
git -C "$TMP" init -q
printf 'before\n' >"$TMP/message.txt"
git -C "$TMP" add message.txt
git -C "$TMP" -c user.name=d029 -c user.email=d029@example.invalid commit -qm seed

printf '%s\n' '[d029] exec JSONL protocol with mock-provider input'
cat >"$TMP/requests.jsonl" <<'JSONL'
{"command":"chat","input":"mock provider: hello"}
{"command":"exec","prompt":"mock provider: run shell and patch"}
{"command":"chat"}
JSONL
cargo run -q -p harness-rs-exec -- --jsonl <"$TMP/requests.jsonl" >"$TMP/responses.jsonl"
python3 - "$TMP/responses.jsonl" <<'PY'
import json, sys
rows = [json.loads(line) for line in open(sys.argv[1])]
assert [row["type"] for row in rows] == ["result", "result", "error"]
assert rows[0]["text"] == "mock provider: hello"
assert rows[1]["command"] == "exec"
assert rows[2]["code"] == "missing_input"
PY

printf '%s\n' '[d029] create and resume a rollout in the temporary repository'
cat >"$TMP/rollout.jsonl" <<'JSONL'
{"type":"SessionMeta","data":{"id":"d029-e2e","created_at":"fixed","cwd":"TMP","model":"mock"}}
{"type":"ResponseItem","data":{"UserMessage":"before restart"}}
{"type":"EventMsg","data":{"UserInput":"before restart"}}
JSONL
cargo run -q -p harness-rs-exec -- resume "$TMP/rollout.jsonl" >"$TMP/resume.txt"
grep -q 'resumed d029-e2e (3 records, 1 items, 1 ops)' "$TMP/resume.txt"

printf '%s\n' '[d029] core and TUI mock-provider/tool/patch/rollout checks'
cargo test -q -p harness-rs-core streams_mock_sse_deltas_without_external_service
cargo test -q -p harness-rs-core shell_executes_argv_and_truncates_stdout
cargo test -q -p harness-rs-core apply_patch
cargo test -q -p harness-rs-core resume_replays_then_appends_to_the_same_rollout
cargo test -q -p harness-rs-tui deterministic_test_backend_renders_ops_without_panic

git -C "$TMP" diff --exit-code
printf '%s\n' 'D029 e2e passed (temporary git repo clean)'
