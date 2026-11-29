//! Deterministic context assembly for bounded turn requests.

use crate::{ConversationItem, ThreadState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextPolicy {
    /// Maximum number of items sent to the model.
    pub max_items: usize,
    /// Number of newest items retained after the stable first user message.
    pub keep_latest: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextAssembly {
    pub items: Vec<ConversationItem>,
    pub trimmed: usize,
    pub compacted: Option<String>,
}

/// Assemble context without depending on hash order, timestamps, or model output.
/// The first user message is the durable task anchor; newest items win thereafter.
pub fn trim_context(items: &[ConversationItem], policy: ContextPolicy) -> ContextAssembly {
    if items.len() <= policy.max_items {
        return ContextAssembly {
            items: items.to_vec(),
            trimmed: 0,
            compacted: None,
        };
    }
    let limit = policy.max_items;
    if limit == 0 {
        return ContextAssembly {
            items: Vec::new(),
            trimmed: items.len(),
            compacted: Some(compact(items)),
        };
    }
    let anchor = items
        .iter()
        .position(|item| matches!(item, ConversationItem::UserMessage(_)));
    let mut selected = Vec::with_capacity(limit);
    if let Some(index) = anchor {
        selected.push(items[index].clone());
    }
    let latest = policy.keep_latest.min(limit.saturating_sub(selected.len()));
    let start = items.len().saturating_sub(latest);
    for item in &items[start..] {
        if selected.len() < limit && !selected.contains(item) {
            selected.push(item.clone());
        }
    }
    selected.truncate(limit);
    ContextAssembly {
        trimmed: items.len() - selected.len(),
        compacted: Some(compact(items)),
        items: selected,
    }
}

pub fn assemble_context(state: &ThreadState, policy: ContextPolicy) -> ContextAssembly {
    trim_context(&state.items, policy)
}

fn compact(items: &[ConversationItem]) -> String {
    items
        .iter()
        .enumerate()
        .map(|(index, item)| format!("{}:{}", index + 1, label(item)))
        .collect::<Vec<_>>()
        .join(" | ")
}

fn label(item: &ConversationItem) -> String {
    match item {
        ConversationItem::UserMessage(text) => format!("user={}", text.trim()),
        ConversationItem::AssistantMessage(text) => format!("assistant={}", text.trim()),
        ConversationItem::ToolCall { name, .. } => format!("tool_call={name}"),
        ConversationItem::ToolResult { name, output } => format!("tool_result={name}:{output}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<ConversationItem> {
        vec![
            ConversationItem::UserMessage("task".into()),
            ConversationItem::AssistantMessage("old answer".into()),
            ConversationItem::UserMessage("follow up".into()),
            ConversationItem::AssistantMessage("latest".into()),
        ]
    }

    #[test]
    fn trim_keeps_anchor_and_latest_in_stable_order() {
        let result = trim_context(
            &items(),
            ContextPolicy {
                max_items: 3,
                keep_latest: 2,
            },
        );
        assert_eq!(
            result.items,
            vec![items()[0].clone(), items()[2].clone(), items()[3].clone()]
        );
        assert_eq!(result.trimmed, 1);
    }

    #[test]
    fn compaction_is_deterministic_and_zero_budget_is_safe() {
        let result = trim_context(
            &items(),
            ContextPolicy {
                max_items: 0,
                keep_latest: 0,
            },
        );
        assert!(result.items.is_empty());
        assert_eq!(
            result.compacted.as_deref(),
            Some("1:user=task | 2:assistant=old answer | 3:user=follow up | 4:assistant=latest")
        );
    }
}
