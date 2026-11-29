//! Append-only JSONL session rollout storage and replay.

use crate::{ConversationItem, Op, ThreadState};
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionMeta {
    pub id: String,
    pub created_at: String,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

impl SessionMeta {
    pub fn new(id: impl Into<String>, created_at: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            created_at: created_at.into(),
            cwd: None,
            model: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum ResponseItem {
    UserMessage(String),
    AssistantMessage(String),
    ToolCall { name: String, arguments: String },
    ToolResult { name: String, output: String },
}

impl From<ResponseItem> for ConversationItem {
    fn from(item: ResponseItem) -> Self {
        match item {
            ResponseItem::UserMessage(v) => Self::UserMessage(v),
            ResponseItem::AssistantMessage(v) => Self::AssistantMessage(v),
            ResponseItem::ToolCall { name, arguments } => Self::ToolCall { name, arguments },
            ResponseItem::ToolResult { name, output } => Self::ToolResult { name, output },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum EventMsg {
    UserInput(String),
    AssistantDelta(String),
    ToolStarted { name: String },
    ToolFinished { name: String, output: String },
    TurnFinished,
}

impl From<EventMsg> for Op {
    fn from(event: EventMsg) -> Self {
        match event {
            EventMsg::UserInput(v) => Self::UserInput(v),
            EventMsg::AssistantDelta(v) => Self::AssistantDelta(v),
            EventMsg::ToolStarted { name } => Self::ToolStarted { name },
            EventMsg::ToolFinished { name, output } => Self::ToolFinished { name, output },
            EventMsg::TurnFinished => Self::TurnFinished,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", deny_unknown_fields)]
pub enum RolloutRecord {
    SessionMeta(SessionMeta),
    ResponseItem(ResponseItem),
    EventMsg(EventMsg),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolloutReplay {
    pub metadata: SessionMeta,
    pub state: ThreadState,
    pub records: Vec<RolloutRecord>,
}

/// A resumed rollout. The replayed state is kept in memory and every append
/// updates it before writing the corresponding record, so a resumed session
/// can continue without rebuilding context at the call site.
#[derive(Debug, Clone)]
pub struct ResumedRollout {
    store: RolloutStore,
    metadata: SessionMeta,
    state: ThreadState,
    records: Vec<RolloutRecord>,
}

impl ResumedRollout {
    pub fn metadata(&self) -> &SessionMeta {
        &self.metadata
    }

    pub fn state(&self) -> &ThreadState {
        &self.state
    }

    pub fn records(&self) -> &[RolloutRecord] {
        &self.records
    }

    pub fn append_response_item(&mut self, item: ResponseItem) -> Result<(), RolloutError> {
        let record = RolloutRecord::ResponseItem(item);
        self.store.append(&record)?;
        if let RolloutRecord::ResponseItem(item) = &record {
            self.state.items.push(item.clone().into());
        }
        self.records.push(record);
        Ok(())
    }

    pub fn append_event(&mut self, event: EventMsg) -> Result<(), RolloutError> {
        let record = RolloutRecord::EventMsg(event);
        self.store.append(&record)?;
        if let RolloutRecord::EventMsg(event) = &record {
            self.state.ops.push(event.clone().into());
        }
        self.records.push(record);
        Ok(())
    }
}

#[derive(Debug)]
pub enum RolloutError {
    Io(io::Error),
    Json(serde_json::Error),
    MissingMetadata,
    DuplicateMetadata,
}

impl fmt::Display for RolloutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "rollout I/O error: {e}"),
            Self::Json(e) => write!(f, "invalid rollout JSONL: {e}"),
            Self::MissingMetadata => write!(f, "rollout is missing session metadata"),
            Self::DuplicateMetadata => write!(f, "rollout contains duplicate session metadata"),
        }
    }
}
impl std::error::Error for RolloutError {}
impl From<io::Error> for RolloutError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<serde_json::Error> for RolloutError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

#[derive(Debug, Clone)]
pub struct RolloutStore {
    path: PathBuf,
}

impl RolloutStore {
    pub fn create(path: impl AsRef<Path>, metadata: SessionMeta) -> Result<Self, RolloutError> {
        let store = Self {
            path: path.as_ref().to_path_buf(),
        };
        if let Some(parent) = store.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = File::create(&store.path)?;
        write_record(&mut file, &RolloutRecord::SessionMeta(metadata))?;
        file.sync_all()?;
        Ok(store)
    }

    pub fn open(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
        }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn append(&self, record: &RolloutRecord) -> Result<(), RolloutError> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        write_record(&mut file, record)?;
        file.sync_all()?;
        Ok(())
    }

    pub fn append_response_item(&self, item: ResponseItem) -> Result<(), RolloutError> {
        self.append(&RolloutRecord::ResponseItem(item))
    }
    pub fn append_event(&self, event: EventMsg) -> Result<(), RolloutError> {
        self.append(&RolloutRecord::EventMsg(event))
    }

    /// Replays the rollout and returns an append-capable session.
    ///
    /// A process can crash after writing part of the final JSONL record. The
    /// incomplete tail is discarded before appending new records; complete
    /// records remain byte-for-byte intact.
    pub fn resume(&self) -> Result<ResumedRollout, RolloutError> {
        self.repair_truncated_tail()?;
        let replay = self.replay()?;
        Ok(ResumedRollout {
            store: self.clone(),
            metadata: replay.metadata,
            state: replay.state,
            records: replay.records,
        })
    }

    pub fn replay(&self) -> Result<RolloutReplay, RolloutError> {
        let file = File::open(&self.path)?;
        let mut metadata = None;
        let mut state = ThreadState::default();
        let mut records = Vec::new();
        for line in BufReader::new(file).lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let record: RolloutRecord = serde_json::from_str(&line)?;
            match &record {
                RolloutRecord::SessionMeta(value) => {
                    if metadata.replace(value.clone()).is_some() {
                        return Err(RolloutError::DuplicateMetadata);
                    }
                }
                RolloutRecord::ResponseItem(item) => state.items.push(item.clone().into()),
                RolloutRecord::EventMsg(event) => state.ops.push(event.clone().into()),
            }
            records.push(record);
        }
        let metadata = metadata.ok_or(RolloutError::MissingMetadata)?;
        Ok(RolloutReplay {
            metadata,
            state,
            records,
        })
    }

    fn repair_truncated_tail(&self) -> Result<(), RolloutError> {
        let bytes = fs::read(&self.path)?;
        if bytes.last() == Some(&b'\n') {
            return Ok(());
        }
        let end = bytes
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |i| i + 1);
        let file = OpenOptions::new().write(true).open(&self.path)?;
        file.set_len(end as u64)?;
        file.sync_all()?;
        Ok(())
    }
}

fn write_record(file: &mut File, record: &RolloutRecord) -> Result<(), RolloutError> {
    serde_json::to_writer(&mut *file, record)?;
    file.write_all(b"\n")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path() -> PathBuf {
        std::env::temp_dir().join(format!(
            "harness-rollout-{}-{}.jsonl",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn append_and_replay_preserves_metadata_records_and_state() {
        let path = temp_path();
        let mut meta = SessionMeta::new("s-1", "2026-01-01T00:00:00Z");
        meta.model = Some("test-model".into());
        let store = RolloutStore::create(&path, meta.clone()).unwrap();
        store
            .append_response_item(ResponseItem::UserMessage("hello".into()))
            .unwrap();
        store
            .append_event(EventMsg::UserInput("hello".into()))
            .unwrap();
        store
            .append_response_item(ResponseItem::AssistantMessage("hi".into()))
            .unwrap();
        store.append_event(EventMsg::TurnFinished).unwrap();
        let replay = store.replay().unwrap();
        assert_eq!(replay.metadata, meta);
        assert_eq!(replay.state.items.len(), 2);
        assert_eq!(
            replay.state.ops,
            vec![Op::UserInput("hello".into()), Op::TurnFinished]
        );
        assert_eq!(replay.records.len(), 5);
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 5);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn resume_replays_then_appends_to_the_same_rollout() {
        let path = temp_path();
        let store = RolloutStore::create(&path, SessionMeta::new("resume", "fixed")).unwrap();
        store
            .append_response_item(ResponseItem::UserMessage("before restart".into()))
            .unwrap();
        let mut resumed = store.resume().unwrap();
        assert_eq!(resumed.state().items.len(), 1);
        resumed
            .append_response_item(ResponseItem::AssistantMessage("after restart".into()))
            .unwrap();
        resumed.append_event(EventMsg::TurnFinished).unwrap();
        let replay = RolloutStore::open(&path).replay().unwrap();
        assert_eq!(replay.state, *resumed.state());
        assert_eq!(replay.records.len(), 4);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn twenty_round_soak_is_deterministic_and_resumes_after_truncation() {
        let path = temp_path();
        let store = RolloutStore::create(&path, SessionMeta::new("soak", "fixed")).unwrap();
        for round in 0..20 {
            store
                .append_response_item(ResponseItem::UserMessage(format!("user-{round:02}")))
                .unwrap();
            store
                .append_event(EventMsg::UserInput(format!("user-{round:02}")))
                .unwrap();
            store
                .append_response_item(ResponseItem::AssistantMessage(format!(
                    "assistant-{round:02}"
                )))
                .unwrap();
            store.append_event(EventMsg::TurnFinished).unwrap();
        }
        let expected = store.replay().unwrap();
        assert_eq!(expected.records.len(), 81);
        assert_eq!(expected.state.items.len(), 40);
        assert_eq!(expected.state.ops.len(), 40);

        let complete = std::fs::read(&path).unwrap();
        let boundary = complete
            .iter()
            .enumerate()
            .filter(|(_, byte)| **byte == b'\n')
            .nth(76)
            .map(|(index, _)| index + 1)
            .unwrap();
        let cut = boundary + 7;
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        file.set_len(cut as u64).unwrap();
        assert!(matches!(store.replay(), Err(RolloutError::Json(_))));

        let mut resumed = store.resume().unwrap();
        assert_eq!(resumed.records().len(), 77);
        resumed
            .append_response_item(ResponseItem::UserMessage("user-19".into()))
            .unwrap();
        resumed
            .append_event(EventMsg::UserInput("user-19".into()))
            .unwrap();
        resumed
            .append_response_item(ResponseItem::AssistantMessage("assistant-19".into()))
            .unwrap();
        resumed.append_event(EventMsg::TurnFinished).unwrap();
        let final_replay = store.replay().unwrap();
        assert_eq!(final_replay.records.len(), 81);
        assert_eq!(final_replay.state.items.len(), 40);
        assert_eq!(final_replay.state.ops.len(), 40);
        assert_eq!(final_replay.records, expected.records);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn replay_rejects_missing_or_duplicate_metadata() {
        let path = temp_path();
        let store = RolloutStore::open(&path);
        store.append_event(EventMsg::TurnFinished).unwrap();
        assert!(matches!(store.replay(), Err(RolloutError::MissingMetadata)));
        store
            .append(&RolloutRecord::SessionMeta(SessionMeta::new("a", "now")))
            .unwrap();
        store
            .append(&RolloutRecord::SessionMeta(SessionMeta::new("b", "now")))
            .unwrap();
        assert!(matches!(
            store.replay(),
            Err(RolloutError::DuplicateMetadata)
        ));
        let _ = std::fs::remove_file(path);
    }
}
