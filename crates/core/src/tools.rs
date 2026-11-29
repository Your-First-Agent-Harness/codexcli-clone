//! Typed tool contracts and deterministic name-based dispatch.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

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
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateName(name) => write!(f, "tool already registered: {name}"),
            Self::UnknownTool(name) => write!(f, "unknown tool: {name}"),
            Self::InvalidArguments(message) => write!(f, "invalid tool arguments: {message}"),
            Self::Execution(message) => write!(f, "tool execution failed: {message}"),
        }
    }
}

impl std::error::Error for ToolError {}

pub type ToolFuture = Pin<Box<dyn Future<Output = Result<String, ToolError>> + Send>>;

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
