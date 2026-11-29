//! Deterministic sandbox boundary used by tools and offline tests.
//!
//! `Sandbox` deliberately owns policy decisions (working-directory allowlists
//! and command interception), so a real backend can later replace
//! `MockSandbox` without changing tool contracts.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxCommand {
    pub argv: Vec<String>,
    pub cwd: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxOutput {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxError {
    EmptyCommand,
    CwdNotAllowed(PathBuf),
    NotIntercepted(Vec<String>),
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyCommand => write!(f, "sandbox command must contain a program"),
            Self::CwdNotAllowed(cwd) => {
                write!(f, "sandbox cwd is not allowlisted: {}", cwd.display())
            }
            Self::NotIntercepted(argv) => {
                write!(f, "sandbox command is not intercepted: {}", argv.join(" "))
            }
        }
    }
}
impl std::error::Error for SandboxError {}

/// A command execution backend. Implementations must not run a command before
/// checking its working directory and applying their command policy.
pub trait Sandbox: Send + Sync {
    fn execute(&mut self, command: SandboxCommand) -> Result<SandboxOutput, SandboxError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxEvidence {
    pub sequence: usize,
    pub command: SandboxCommand,
    pub result: Result<SandboxOutput, String>,
}

/// In-memory policy backend: only allowlisted directories and explicitly
/// registered argv vectors can be used. It never spawns a host process.
#[derive(Debug, Default, Clone)]
pub struct MockSandbox {
    cwd_allowlist: Vec<PathBuf>,
    commands: BTreeMap<Vec<String>, SandboxOutput>,
    evidence: Vec<SandboxEvidence>,
}

impl MockSandbox {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn allow_cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd_allowlist.push(normalize(&cwd.into()));
        self
    }

    pub fn allowlist(&self) -> &[PathBuf] {
        &self.cwd_allowlist
    }

    pub fn intercept(mut self, argv: Vec<String>, output: SandboxOutput) -> Self {
        self.commands.insert(argv, output);
        self
    }

    pub fn intercept_success(self, argv: Vec<String>, stdout: impl Into<String>) -> Self {
        self.intercept(
            argv,
            SandboxOutput {
                status: 0,
                stdout: stdout.into(),
                stderr: String::new(),
            },
        )
    }

    pub fn evidence(&self) -> &[SandboxEvidence] {
        &self.evidence
    }
    pub fn log(&self) -> &[SandboxEvidence] {
        &self.evidence
    }
    pub fn ledger(&self) -> &[SandboxEvidence] {
        &self.evidence
    }

    fn allowed(&self, cwd: &Path) -> bool {
        let cwd = normalize(cwd);
        self.cwd_allowlist.iter().any(|root| {
            let mut cwd_components = cwd.components();
            root.components()
                .all(|component| cwd_components.next() == Some(component))
        })
    }
}

impl Sandbox for MockSandbox {
    fn execute(&mut self, command: SandboxCommand) -> Result<SandboxOutput, SandboxError> {
        let result = if command.argv.is_empty() {
            Err(SandboxError::EmptyCommand)
        } else if !self.allowed(&command.cwd) {
            Err(SandboxError::CwdNotAllowed(command.cwd.clone()))
        } else {
            self.commands
                .get(&command.argv)
                .cloned()
                .ok_or_else(|| SandboxError::NotIntercepted(command.argv.clone()))
        };
        let evidence = SandboxEvidence {
            sequence: self.evidence.len(),
            command,
            result: result.clone().map_err(|error| error.to_string()),
        };
        self.evidence.push(evidence);
        result
    }
}

/// Normalizes `.` and `..` without touching the filesystem. This keeps tests
/// deterministic and prevents a lexical `root/../outside` escape.
fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            component => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(cwd: &str, argv: &[&str]) -> SandboxCommand {
        SandboxCommand {
            cwd: cwd.into(),
            argv: argv.iter().map(|s| (*s).into()).collect(),
        }
    }

    #[test]
    fn allowlist_blocks_escape_and_records_evidence() {
        let mut sandbox = MockSandbox::new()
            .allow_cwd("/work")
            .intercept_success(vec!["pwd".into()], "/work\n");
        assert!(sandbox.execute(command("/work/project", &["pwd"])).is_ok());
        assert!(matches!(
            sandbox.execute(command("/work/../outside", &["pwd"])),
            Err(SandboxError::CwdNotAllowed(_))
        ));
        assert_eq!(sandbox.evidence()[0].sequence, 0);
        assert_eq!(sandbox.ledger().len(), 2);
    }

    #[test]
    fn only_registered_commands_are_intercepted() {
        let mut sandbox = MockSandbox::new().allow_cwd("/work");
        let error = sandbox
            .execute(command("/work", &["rm", "-rf", "/"]))
            .unwrap_err();
        assert!(matches!(error, SandboxError::NotIntercepted(_)));
        assert!(sandbox.evidence()[0]
            .result
            .as_ref()
            .unwrap_err()
            .contains("not intercepted"));
    }

    #[test]
    fn allowlist_does_not_treat_similar_prefix_as_inside_root() {
        let mut sandbox = MockSandbox::new()
            .allow_cwd("/work")
            .intercept_success(vec!["pwd".into()], "ok");
        assert!(matches!(
            sandbox.execute(command("/work-escape", &["pwd"])),
            Err(SandboxError::CwdNotAllowed(_))
        ));
    }
}
