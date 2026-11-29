//! Typed tool contracts and deterministic name-based dispatch.

use crate::approval::{evaluate_shell, ApprovalDecision, ApprovalLedger, ApprovalPolicy};
use crate::cancellation::CancellationToken;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

/// The result returned by a tool invocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolOutput {
    pub name: String,
    pub output: String,
}

/// Errors produced before or during tool execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolError {
    DuplicateName(String),
    UnknownTool(String),
    InvalidArguments(String),
    Execution(String),
    Timeout {
        command: String,
        timeout_ms: u64,
    },
    Spawn {
        command: String,
        message: String,
    },
    NonZeroExit {
        command: String,
        status: Option<i32>,
        stderr: String,
    },
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateName(name) => write!(f, "tool already registered: {name}"),
            Self::UnknownTool(name) => write!(f, "unknown tool: {name}"),
            Self::InvalidArguments(message) => write!(f, "invalid tool arguments: {message}"),
            Self::Execution(message) => write!(f, "tool execution failed: {message}"),
            Self::Timeout {
                command,
                timeout_ms,
            } => {
                write!(f, "command timed out after {timeout_ms}ms: {command}")
            }
            Self::Spawn { command, message } => write!(f, "could not start {command}: {message}"),
            Self::NonZeroExit {
                command,
                status,
                stderr,
            } => {
                write!(f, "command failed ({status:?}): {command}: {stderr}")
            }
        }
    }
}

impl std::error::Error for ToolError {}

pub type ToolFuture = Pin<Box<dyn Future<Output = Result<String, ToolError>> + Send>>;

/// Arguments accepted by the asynchronous shell tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShellArguments {
    pub argv: Vec<String>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub max_output_bytes: Option<usize>,
}

/// Result of a shell invocation, including whether output was truncated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellResult {
    pub argv: Vec<String>,
    pub status: i32,
    pub stdout: String,
    pub truncated: bool,
}

/// Executes argv without invoking a shell, with timeout and output limits.
#[derive(Debug, Clone)]
pub struct ShellTool {
    policy: ApprovalPolicy,
    ledger: std::sync::Arc<std::sync::Mutex<ApprovalLedger>>,
}

impl Default for ShellTool {
    fn default() -> Self {
        Self::new()
    }
}

impl ShellTool {
    pub fn new() -> Self {
        Self::with_policy(ApprovalPolicy::Never)
    }

    pub fn with_policy(policy: ApprovalPolicy) -> Self {
        Self {
            policy,
            ledger: std::sync::Arc::new(std::sync::Mutex::new(ApprovalLedger::default())),
        }
    }

    pub fn ledger(&self) -> std::sync::Arc<std::sync::Mutex<ApprovalLedger>> {
        self.ledger.clone()
    }

    /// Decision API for UI/agent callers that need to prompt before dispatch.
    pub fn decide(
        &self,
        args: &ShellArguments,
        requested: bool,
        failed: bool,
    ) -> Result<ApprovalDecision, ToolError> {
        let mut ledger = self
            .ledger
            .lock()
            .map_err(|_| ToolError::Execution("approval ledger poisoned".into()))?;
        Ok(evaluate_shell(
            self.policy,
            args,
            requested,
            failed,
            &mut ledger,
        ))
    }
}

impl Tool for ShellTool {
    fn name(&self) -> &'static str {
        "shell"
    }
    fn description(&self) -> &'static str {
        "execute a command argv with timeout and bounded output"
    }
    fn input_schema(&self) -> Value {
        serde_json::json!({"type":"object","required":["argv"],"properties":{"argv":{"type":"array","items":{"type":"string"}},"timeout_ms":{"type":"integer","minimum":1},"max_output_bytes":{"type":"integer","minimum":1}}})
    }
    fn execute(&self, arguments: Value) -> ToolFuture {
        let policy = self.policy;
        let ledger = self.ledger.clone();
        Box::pin(async move {
            let args: ShellArguments = serde_json::from_value(arguments)
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?;
            let decision = {
                let mut ledger = ledger
                    .lock()
                    .map_err(|_| ToolError::Execution("approval ledger poisoned".into()))?;
                evaluate_shell(policy, &args, false, false, &mut ledger)
            };
            if decision == ApprovalDecision::Ask {
                return Err(ToolError::Execution(
                    "approval required for shell command".into(),
                ));
            }
            execute_shell(args, CancellationToken::new())
                .await
                .map(|result| serde_json::to_string(&result).expect("shell result is serializable"))
        })
    }
}

async fn execute_shell(
    args: ShellArguments,
    token: CancellationToken,
) -> Result<ShellResult, ToolError> {
    let [program, rest @ ..] = args.argv.as_slice() else {
        return Err(ToolError::InvalidArguments(
            "argv must contain a program".into(),
        ));
    };
    let command_line = args.argv.join(" ");
    let mut command = tokio::process::Command::new(program);
    command
        .args(rest)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = command.spawn().map_err(|error| ToolError::Spawn {
        command: command_line.clone(),
        message: error.to_string(),
    })?;
    let wait = child.wait_with_output();
    let output = if let Some(timeout_ms) = args.timeout_ms {
        match tokio::time::timeout(Duration::from_millis(timeout_ms), wait).await {
            Ok(result) => result.map_err(|error| ToolError::Execution(error.to_string()))?,
            Err(_) => {
                return Err(ToolError::Timeout {
                    command: command_line,
                    timeout_ms,
                })
            }
        }
    } else {
        tokio::select! {
            result = wait => result.map_err(|error| ToolError::Execution(error.to_string()))?,
            _ = token.cancelled() => return Err(ToolError::Execution("command cancelled".into())),
        }
    };
    let max = args.max_output_bytes.unwrap_or(usize::MAX);
    let mut bytes = output.stdout;
    let truncated = bytes.len() > max;
    bytes.truncate(max);
    if !output.status.success() {
        return Err(ToolError::NonZeroExit {
            command: command_line,
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    Ok(ShellResult {
        argv: args.argv,
        status: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&bytes).into_owned(),
        truncated,
    })
}

/// A tool's stable, model-facing contract.
///
/// Arguments cross the wire as JSON, while the result and failures are typed
/// at the registry boundary. Implementations should validate arguments before
/// doing side effects and return a future that is safe to run on a worker.
pub trait Tool: Send + Sync {
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn input_schema(&self) -> Value;
    fn execute(&self, arguments: Value) -> ToolFuture;
}

/// Deterministic registry for model-visible tools.
#[derive(Default)]
pub struct ToolRegistry {
    tools: BTreeMap<String, Arc<dyn Tool>>,
}

impl fmt::Debug for ToolRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ToolRegistry")
            .field("names", &self.names())
            .finish()
    }
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<T: Tool + 'static>(&mut self, tool: T) -> Result<(), ToolError> {
        self.register_shared(Arc::new(tool))
    }

    pub fn register_shared(&mut self, tool: Arc<dyn Tool>) -> Result<(), ToolError> {
        let name = tool.name().to_owned();
        if self.tools.contains_key(&name) {
            return Err(ToolError::DuplicateName(name));
        }
        self.tools.insert(name, tool);
        Ok(())
    }

    pub fn names(&self) -> Vec<String> {
        self.tools.keys().cloned().collect()
    }

    pub fn get(&self, name: &str) -> Option<&dyn Tool> {
        self.tools.get(name).map(AsRef::as_ref)
    }

    pub async fn dispatch(&self, name: &str, arguments: Value) -> Result<ToolOutput, ToolError> {
        let tool = self
            .tools
            .get(name)
            .ok_or_else(|| ToolError::UnknownTool(name.to_owned()))?;
        let output = tool.execute(arguments).await?;
        Ok(ToolOutput {
            name: name.to_owned(),
            output,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Echo;

    impl Tool for Echo {
        fn name(&self) -> &'static str {
            "echo"
        }
        fn description(&self) -> &'static str {
            "returns the supplied text"
        }
        fn input_schema(&self) -> Value {
            json!({"type":"object","required":["text"]})
        }
        fn execute(&self, arguments: Value) -> ToolFuture {
            Box::pin(async move {
                arguments
                    .get("text")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .ok_or_else(|| ToolError::InvalidArguments("text must be a string".into()))
            })
        }
    }

    struct Constant(&'static str);
    impl Tool for Constant {
        fn name(&self) -> &'static str {
            self.0
        }
        fn description(&self) -> &'static str {
            "test tool"
        }
        fn input_schema(&self) -> Value {
            json!({"type":"object"})
        }
        fn execute(&self, _arguments: Value) -> ToolFuture {
            Box::pin(async { Ok("ok".into()) })
        }
    }

    #[tokio::test]
    async fn dispatches_typed_output_and_validates_arguments() {
        let mut registry = ToolRegistry::new();
        registry.register(Echo).unwrap();
        assert_eq!(
            registry
                .dispatch("echo", json!({"text":"hi"}))
                .await
                .unwrap(),
            ToolOutput {
                name: "echo".into(),
                output: "hi".into()
            }
        );
        assert!(matches!(
            registry.dispatch("echo", json!({})).await,
            Err(ToolError::InvalidArguments(_))
        ));
    }

    #[tokio::test]
    async fn shell_executes_argv_and_truncates_stdout() {
        let mut registry = ToolRegistry::new();
        registry.register(ShellTool::new()).unwrap();
        let output = registry
            .dispatch(
                "shell",
                json!({
                    "argv": ["echo", "hello"], "max_output_bytes": 3
                }),
            )
            .await
            .unwrap();
        let result: ShellResult = serde_json::from_str(&output.output).unwrap();
        assert_eq!(result.status, 0);
        assert_eq!(result.stdout, "hel");
        assert!(result.truncated);
    }

    #[tokio::test]
    async fn shell_argv_is_not_shell_interpreted() {
        let mut registry = ToolRegistry::new();
        registry.register(ShellTool::new()).unwrap();
        let output = registry
            .dispatch(
                "shell",
                json!({"argv": ["printf", "%s", "literal; touch /tmp/d026-marker"]}),
            )
            .await
            .unwrap();
        let result: ShellResult = serde_json::from_str(&output.output).unwrap();
        assert_eq!(result.stdout, "literal; touch /tmp/d026-marker");
    }

    #[tokio::test]
    async fn shell_rejects_empty_argv_before_spawn() {
        let mut registry = ToolRegistry::new();
        registry.register(ShellTool::new()).unwrap();
        assert!(matches!(
            registry.dispatch("shell", json!({"argv": []})).await,
            Err(ToolError::InvalidArguments(_))
        ));
    }

    #[tokio::test]
    async fn shell_timeout_and_nonzero_exit_are_typed_errors() {
        let mut registry = ToolRegistry::new();
        registry.register(ShellTool::new()).unwrap();
        let timeout = registry
            .dispatch(
                "shell",
                json!({
                    "argv": ["sleep", "1"], "timeout_ms": 10
                }),
            )
            .await
            .unwrap_err();
        assert!(matches!(timeout, ToolError::Timeout { .. }));
        let failure = registry
            .dispatch(
                "shell",
                json!({"argv": ["sh", "-c", "echo nope >&2; exit 7"]}),
            )
            .await
            .unwrap_err();
        assert!(matches!(
            failure,
            ToolError::NonZeroExit {
                status: Some(7),
                ..
            }
        ));
    }

    #[tokio::test]
    async fn registration_and_unknown_dispatch_are_typed_errors() {
        let mut registry = ToolRegistry::new();
        registry.register(Constant("zeta")).unwrap();
        registry.register(Constant("alpha")).unwrap();
        assert_eq!(registry.names(), vec!["alpha", "zeta"]);
        assert_eq!(
            registry.register(Constant("alpha")).unwrap_err(),
            ToolError::DuplicateName("alpha".into())
        );
        assert_eq!(
            registry.dispatch("missing", json!({})).await.unwrap_err(),
            ToolError::UnknownTool("missing".into())
        );
    }
}
