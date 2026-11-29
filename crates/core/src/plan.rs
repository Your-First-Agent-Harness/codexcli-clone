//! Plan-mode state and the model-facing `update_plan` tool.
use crate::tools::{Tool, ToolError, ToolFuture};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStepStatus {
    Pending,
    InProgress,
    Completed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanStep {
    pub step: String,
    pub status: PlanStepStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionPlan {
    pub steps: Vec<PlanStep>,
    #[serde(default)]
    pub explanation: Option<String>,
    #[serde(default)]
    pub approved: bool,
}

impl ExecutionPlan {
    pub fn new(steps: Vec<PlanStep>) -> Result<Self, PlanError> {
        validate(&steps)?;
        Ok(Self {
            steps,
            explanation: None,
            approved: false,
        })
    }

    pub fn is_complete(&self) -> bool {
        !self.steps.is_empty()
            && self.steps.iter().all(|s| {
                matches!(
                    s.status,
                    PlanStepStatus::Completed | PlanStepStatus::Cancelled
                )
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    Empty,
    EmptyStep,
    MultipleInProgress,
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => write!(f, "plan must contain at least one step"),
            Self::EmptyStep => write!(f, "plan steps must not be empty"),
            Self::MultipleInProgress => write!(f, "plan may have at most one in-progress step"),
        }
    }
}
impl std::error::Error for PlanError {}

fn validate(steps: &[PlanStep]) -> Result<(), PlanError> {
    if steps.is_empty() {
        return Err(PlanError::Empty);
    }
    if steps.iter().any(|s| s.step.trim().is_empty()) {
        return Err(PlanError::EmptyStep);
    }
    if steps
        .iter()
        .filter(|s| matches!(s.status, PlanStepStatus::InProgress))
        .count()
        > 1
    {
        return Err(PlanError::MultipleInProgress);
    }
    Ok(())
}

#[derive(Debug, Clone, Default)]
pub struct PlanStore(Arc<Mutex<Option<ExecutionPlan>>>);
impl PlanStore {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn get(&self) -> Option<ExecutionPlan> {
        self.0.lock().expect("plan store lock").clone()
    }
    pub fn update(
        &self,
        steps: Vec<PlanStep>,
        explanation: Option<String>,
    ) -> Result<ExecutionPlan, PlanError> {
        validate(&steps)?;
        let plan = ExecutionPlan {
            steps,
            explanation,
            approved: false,
        };
        *self.0.lock().expect("plan store lock") = Some(plan.clone());
        Ok(plan)
    }
    pub fn approve(&self) {
        if let Some(plan) = self.0.lock().expect("plan store lock").as_mut() {
            plan.approved = true;
        }
    }
}

/// The model-facing tool. Execution remains blocked until the host approves the plan.
#[derive(Debug, Clone)]
pub struct UpdatePlanTool {
    store: PlanStore,
}
impl UpdatePlanTool {
    pub fn new(store: PlanStore) -> Self {
        Self { store }
    }
    pub fn store(&self) -> PlanStore {
        self.store.clone()
    }
}
impl Tool for UpdatePlanTool {
    fn name(&self) -> &'static str {
        "update_plan"
    }
    fn description(&self) -> &'static str {
        "create or update the execution plan before tools are run"
    }
    fn input_schema(&self) -> Value {
        serde_json::json!({"type":"object","required":["plan"],"properties":{"plan":{"type":"array","items":{"type":"object","required":["step","status"],"properties":{"step":{"type":"string"},"status":{"type":"string","enum":["pending","in_progress","completed","cancelled"]}},"additionalProperties":false}},"explanation":{"type":"string"}},"additionalProperties":false})
    }
    fn execute(&self, arguments: Value) -> ToolFuture {
        let store = self.store.clone();
        Box::pin(async move {
            #[derive(Deserialize)]
            struct Args {
                plan: Vec<PlanStep>,
                explanation: Option<String>,
            }
            let args: Args = serde_json::from_value(arguments)
                .map_err(|e| ToolError::InvalidArguments(e.to_string()))?;
            let plan = store
                .update(args.plan, args.explanation)
                .map_err(|e| ToolError::InvalidArguments(e.to_string()))?;
            serde_json::to_string(&plan).map_err(|e| ToolError::Execution(e.to_string()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn update_plan_resets_approval() {
        let store = PlanStore::new();
        store
            .update(
                vec![PlanStep {
                    step: "inspect".into(),
                    status: PlanStepStatus::Pending,
                }],
                None,
            )
            .unwrap();
        store.approve();
        assert!(store.get().unwrap().approved);
        store
            .update(
                vec![PlanStep {
                    step: "fix".into(),
                    status: PlanStepStatus::Pending,
                }],
                None,
            )
            .unwrap();
        assert!(!store.get().unwrap().approved);
    }
}
