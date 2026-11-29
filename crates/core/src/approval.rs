//! Four-level shell approval policy and append-only decision ledger.

use crate::tools::ShellArguments;
use serde::{Deserialize, Serialize};

/// Approval modes exposed by the Codex-style CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApprovalPolicy {
    Untrusted,
    OnFailure,
    OnRequest,
    Never,
}

/// The result of evaluating a tool call before it is spawned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ApprovalDecision {
    Allow,
    Ask,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub tool: String,
    pub argv: Vec<String>,
    /// Whether the caller explicitly requested an approval prompt.
    pub requested: bool,
    /// Whether this is a retry after a failed execution.
    pub failed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRecord {
    pub sequence: usize,
    pub request: ApprovalRequest,
    pub policy: ApprovalPolicy,
    pub decision: ApprovalDecision,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalLedger {
    records: Vec<ApprovalRecord>,
}

impl ApprovalPolicy {
    /// Evaluate a request deterministically. `untrusted` is intentionally a
    /// prompt-first mode; `never` is useful for unattended execution.
    pub fn decide(self, requested: bool, failed: bool) -> ApprovalDecision {
        match self {
            Self::Untrusted => ApprovalDecision::Ask,
            Self::OnFailure => {
                if failed {
                    ApprovalDecision::Ask
                } else {
                    ApprovalDecision::Allow
                }
            }
            Self::OnRequest => {
                if requested {
                    ApprovalDecision::Ask
                } else {
                    ApprovalDecision::Allow
                }
            }
            Self::Never => ApprovalDecision::Allow,
        }
    }

    pub fn evaluate(self, request: ApprovalRequest) -> ApprovalRecord {
        ApprovalRecord {
            sequence: 0,
            decision: self.decide(request.requested, request.failed),
            policy: self,
            request,
        }
    }
}

impl ApprovalLedger {
    pub fn record(&mut self, mut record: ApprovalRecord) -> ApprovalDecision {
        record.sequence = self.records.len();
        let decision = record.decision;
        self.records.push(record);
        decision
    }

    pub fn records(&self) -> &[ApprovalRecord] {
        &self.records
    }
    pub fn log(&self) -> &[ApprovalRecord] {
        &self.records
    }
    pub fn ledger(&self) -> &[ApprovalRecord] {
        &self.records
    }
}

/// Convenience API used by the shell integration and by callers that already
/// decoded shell arguments.
pub fn evaluate_shell(
    policy: ApprovalPolicy,
    args: &ShellArguments,
    requested: bool,
    failed: bool,
    ledger: &mut ApprovalLedger,
) -> ApprovalDecision {
    let request = ApprovalRequest {
        tool: "shell".into(),
        argv: args.argv.clone(),
        requested,
        failed,
    };
    ledger.record(policy.evaluate(request))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_policies_follow_the_decision_table() {
        let cases = [
            (
                ApprovalPolicy::Untrusted,
                false,
                false,
                ApprovalDecision::Ask,
            ),
            (
                ApprovalPolicy::OnFailure,
                false,
                false,
                ApprovalDecision::Allow,
            ),
            (
                ApprovalPolicy::OnFailure,
                false,
                true,
                ApprovalDecision::Ask,
            ),
            (
                ApprovalPolicy::OnRequest,
                false,
                false,
                ApprovalDecision::Allow,
            ),
            (
                ApprovalPolicy::OnRequest,
                true,
                false,
                ApprovalDecision::Ask,
            ),
            (ApprovalPolicy::Never, true, true, ApprovalDecision::Allow),
        ];
        for (policy, requested, failed, expected) in cases {
            assert_eq!(policy.decide(requested, failed), expected);
        }
    }

    #[test]
    fn ledger_is_append_only_and_numbered() {
        let mut ledger = ApprovalLedger::default();
        let args = ShellArguments {
            argv: vec!["echo".into(), "ok".into()],
            timeout_ms: None,
            max_output_bytes: None,
        };
        evaluate_shell(ApprovalPolicy::Never, &args, false, false, &mut ledger);
        evaluate_shell(ApprovalPolicy::Untrusted, &args, false, false, &mut ledger);
        assert_eq!(ledger.records()[0].sequence, 0);
        assert_eq!(ledger.records()[1].sequence, 1);
        assert_eq!(ledger.log(), ledger.ledger());
    }
}
