//! Parser for the deliberately small, Codex-style `apply_patch` format.
//!
//! This is the D015 parsing boundary. Applying the parsed operations to a
//! filesystem is intentionally left to the following day so parsing remains
//! side-effect free.

use serde::Serialize;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Patch {
    pub files: Vec<FilePatch>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "operation", rename_all = "lowercase")]
pub enum FilePatch {
    Add { path: String, lines: Vec<String> },
    Update { path: String, hunks: Vec<Hunk> },
    Delete { path: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Hunk {
    pub header: Option<String>,
    pub lines: Vec<HunkLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "text", rename_all = "lowercase")]
pub enum HunkLine {
    Context(String),
    Remove(String),
    Add(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchError {
    MissingBegin,
    MissingEnd,
    UnexpectedLine {
        line: usize,
        text: String,
    },
    MissingPath {
        line: usize,
        operation: &'static str,
    },
    DuplicatePath(String),
    EmptyUpdate {
        path: String,
    },
    InvalidHunk {
        line: usize,
        text: String,
    },
    InvalidFileBody {
        line: usize,
        text: String,
    },
}

impl fmt::Display for PatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingBegin => write!(f, "patch is missing *** Begin Patch"),
            Self::MissingEnd => write!(f, "patch is missing *** End Patch"),
            Self::UnexpectedLine { line, text } => {
                write!(f, "unexpected patch line {line}: {text}")
            }
            Self::MissingPath { line, operation } => {
                write!(f, "missing path for {operation} at line {line}")
            }
            Self::DuplicatePath(path) => write!(f, "duplicate file in patch: {path}"),
            Self::EmptyUpdate { path } => write!(f, "update has no hunks: {path}"),
            Self::InvalidHunk { line, text } => write!(f, "invalid hunk at line {line}: {text}"),
            Self::InvalidFileBody { line, text } => {
                write!(f, "invalid file body at line {line}: {text}")
            }
        }
    }
}
impl std::error::Error for PatchError {}

#[derive(Debug)]
pub enum ApplyError {
    InvalidPath(String),
    Io {
        path: PathBuf,
        source: io::Error,
    },
    MissingFile(PathBuf),
    ExistingFile(PathBuf),
    HunkMismatch {
        path: PathBuf,
        hunk: usize,
        line: usize,
    },
    Transaction(io::Error),
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath(path) => write!(f, "invalid patch path: {path}"),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::MissingFile(path) => write!(f, "file does not exist: {}", path.display()),
            Self::ExistingFile(path) => write!(f, "file already exists: {}", path.display()),
            Self::HunkMismatch { path, hunk, line } => write!(
                f,
                "hunk {hunk} does not match {} at line {line}",
                path.display()
            ),
            Self::Transaction(source) => write!(f, "patch transaction failed: {source}"),
        }
    }
}
impl std::error::Error for ApplyError {}

/// Apply every operation as one transaction. Files are staged first, then renamed
/// into place; original files are kept in a transaction directory until commit.
pub fn apply_patch(root: impl AsRef<Path>, patch: &Patch) -> Result<(), ApplyError> {
    let root = root.as_ref();
    let mut staged = Vec::new();
    for file in &patch.files {
        let path = checked_path(root, file.path())?;
        match file {
            FilePatch::Add { lines, .. } => {
                if path.exists() {
                    return Err(ApplyError::ExistingFile(path));
                }
                staged.push((
                    path,
                    Some(lines.join("\n") + if lines.is_empty() { "" } else { "\n" }),
                    false,
                ));
            }
            FilePatch::Update { hunks, .. } => {
                let old = read_file(&path)?;
                let content = apply_hunks(&path, &old, hunks)?;
                staged.push((path, Some(content), true));
            }
            FilePatch::Delete { .. } => {
                if !path.is_file() {
                    return Err(ApplyError::MissingFile(path));
                }
                staged.push((path, None, true));
            }
        }
    }
    let txn = root.join(format!(".harness-patch-{}", unique_id()));
    fs::create_dir(&txn).map_err(ApplyError::Transaction)?;
    let result = commit_transaction(&txn, staged);
    if result.is_err() {
        let _ = fs::remove_dir_all(&txn);
    }
    result
}

fn checked_path(root: &Path, raw: &str) -> Result<PathBuf, ApplyError> {
    let relative = Path::new(raw);
    if relative.is_absolute()
        || relative
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(ApplyError::InvalidPath(raw.to_owned()));
    }
    let root = fs::canonicalize(root).map_err(|_| ApplyError::InvalidPath(raw.to_owned()))?;
    let candidate = root.join(relative);
    // Lexical checks do not stop a repository symlink from redirecting a write.
    // Resolve the existing portion before any operation is staged.
    let existing = if candidate.exists() {
        candidate.clone()
    } else {
        candidate
            .parent()
            .and_then(|parent| fs::canonicalize(parent).ok())
            .map(|parent| parent.join(candidate.file_name().unwrap_or_default()))
            .unwrap_or_else(|| root.join(relative))
    };
    if !existing.starts_with(&root) {
        return Err(ApplyError::InvalidPath(raw.to_owned()));
    }
    Ok(existing)
}

fn read_file(path: &Path) -> Result<String, ApplyError> {
    fs::read_to_string(path).map_err(|source| {
        if source.kind() == io::ErrorKind::NotFound {
            ApplyError::MissingFile(path.to_owned())
        } else {
            ApplyError::Io {
                path: path.to_owned(),
                source,
            }
        }
    })
}

fn apply_hunks(path: &Path, old: &str, hunks: &[Hunk]) -> Result<String, ApplyError> {
    let trailing_newline = old.ends_with('\n');
    let mut lines: Vec<String> = old.lines().map(str::to_owned).collect();
    let mut cursor = 0;
    for (hunk_index, hunk) in hunks.iter().enumerate() {
        let context: Vec<&str> = hunk
            .lines
            .iter()
            .filter_map(|line| match line {
                HunkLine::Context(s) | HunkLine::Remove(s) => Some(s.as_str()),
                HunkLine::Add(_) => None,
            })
            .collect();
        let position = if context.is_empty() {
            cursor
        } else {
            lines[cursor..]
                .windows(context.len())
                .position(|window| window == context)
                .map(|n| cursor + n)
                .ok_or(ApplyError::HunkMismatch {
                    path: path.to_owned(),
                    hunk: hunk_index + 1,
                    line: cursor + 1,
                })?
        };
        let mut index = position;
        let mut replacement = Vec::new();
        for line in &hunk.lines {
            match line {
                HunkLine::Context(_) => {
                    replacement.push(lines[index].clone());
                    index += 1;
                }
                HunkLine::Remove(_) => {
                    index += 1;
                }
                HunkLine::Add(text) => replacement.push(text.clone()),
            }
        }
        lines.splice(position..index, replacement);
        cursor = position;
    }
    let mut result = lines.join("\n");
    if trailing_newline {
        result.push('\n');
    }
    Ok(result)
}

fn unique_id() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

fn commit_transaction(
    txn: &Path,
    staged: Vec<(PathBuf, Option<String>, bool)>,
) -> Result<(), ApplyError> {
    let mut backups: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut installed = Vec::new();
    let result = (|| {
        for (index, (path, content, _)) in staged.iter().enumerate() {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|source| ApplyError::Io {
                    path: parent.to_owned(),
                    source,
                })?;
            }
            if let Some(text) = content {
                let staged_path = txn.join(format!("stage-{index}"));
                fs::write(&staged_path, text).map_err(ApplyError::Transaction)?;
            }
        }
        for (index, (path, content, _)) in staged.iter().enumerate() {
            let backup = txn.join(format!("backup-{index}"));
            if path.exists() {
                fs::rename(path, &backup).map_err(|source| ApplyError::Io {
                    path: path.clone(),
                    source,
                })?;
                backups.push((path.clone(), backup));
            }
            if content.is_some() {
                fs::rename(txn.join(format!("stage-{index}")), path).map_err(|source| {
                    ApplyError::Io {
                        path: path.clone(),
                        source,
                    }
                })?;
                installed.push(path.clone());
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        for path in installed {
            let _ = fs::remove_file(path);
        }
        for (path, backup) in backups.into_iter().rev() {
            let _ = fs::rename(backup, path);
        }
        return Err(error);
    }
    fs::remove_dir_all(txn).map_err(ApplyError::Transaction)
}

/// Parse the supported multi-file patch envelope without touching the filesystem.
pub fn parse_patch(input: &str) -> Result<Patch, PatchError> {
    let lines: Vec<&str> = input.lines().collect();
    if lines.first().copied() != Some("*** Begin Patch") {
        return Err(PatchError::MissingBegin);
    }
    let end = lines
        .iter()
        .position(|line| *line == "*** End Patch")
        .ok_or(PatchError::MissingEnd)?;
    if lines[end + 1..].iter().any(|line| !line.is_empty()) {
        let offset = lines[end + 1..]
            .iter()
            .position(|line| !line.is_empty())
            .unwrap()
            + end
            + 2;
        return Err(PatchError::UnexpectedLine {
            line: offset,
            text: lines[offset - 1].to_owned(),
        });
    }

    let mut files = Vec::new();
    let mut index = 1;
    while index < end {
        let (operation, prefix) = if lines[index].starts_with("*** Add File: ") {
            ("add", "*** Add File: ")
        } else if lines[index].starts_with("*** Update File: ") {
            ("update", "*** Update File: ")
        } else if lines[index].starts_with("*** Delete File: ") {
            ("delete", "*** Delete File: ")
        } else {
            return Err(PatchError::UnexpectedLine {
                line: index + 1,
                text: lines[index].to_owned(),
            });
        };
        let path = lines[index][prefix.len()..].trim();
        if path.is_empty() {
            return Err(PatchError::MissingPath {
                line: index + 1,
                operation,
            });
        }
        if files.iter().any(|file: &FilePatch| file.path() == path) {
            return Err(PatchError::DuplicatePath(path.to_owned()));
        }
        index += 1;
        let start = index;
        while index < end
            && !lines[index].starts_with("*** Add File: ")
            && !lines[index].starts_with("*** Update File: ")
            && !lines[index].starts_with("*** Delete File: ")
        {
            index += 1;
        }
        let body = &lines[start..index];
        let file = match operation {
            "add" => FilePatch::Add {
                path: path.to_owned(),
                lines: parse_added_lines(body, start + 1)?,
            },
            "delete" => {
                if !body.is_empty() {
                    return Err(PatchError::InvalidFileBody {
                        line: start + 1,
                        text: body[0].to_owned(),
                    });
                }
                FilePatch::Delete {
                    path: path.to_owned(),
                }
            }
            _ => FilePatch::Update {
                path: path.to_owned(),
                hunks: parse_hunks(body, start + 1, path)?,
            },
        };
        files.push(file);
    }
    Ok(Patch { files })
}

impl FilePatch {
    pub fn path(&self) -> &str {
        match self {
            Self::Add { path, .. } | Self::Update { path, .. } | Self::Delete { path } => path,
        }
    }
}

fn parse_added_lines(body: &[&str], first_line: usize) -> Result<Vec<String>, PatchError> {
    let mut result = Vec::new();
    for (offset, line) in body.iter().enumerate() {
        if let Some(text) = line.strip_prefix('+') {
            result.push(text.to_owned());
        } else {
            return Err(PatchError::InvalidFileBody {
                line: first_line + offset,
                text: (*line).to_owned(),
            });
        }
    }
    Ok(result)
}

fn parse_hunks(body: &[&str], first_line: usize, path: &str) -> Result<Vec<Hunk>, PatchError> {
    let mut hunks = Vec::new();
    let mut index = 0;
    while index < body.len() {
        let line = body[index];
        if !line.starts_with("@@") {
            return Err(PatchError::InvalidHunk {
                line: first_line + index,
                text: line.to_owned(),
            });
        }
        let header = line
            .strip_suffix(" @@")
            .and_then(|value| value.strip_prefix("@@ "))
            .map(str::to_owned);
        if !line.ends_with("@@") {
            return Err(PatchError::InvalidHunk {
                line: first_line + index,
                text: line.to_owned(),
            });
        }
        index += 1;
        let start = index;
        let mut hunk_lines = Vec::new();
        while index < body.len() && !body[index].starts_with("@@") {
            let current = body[index];
            let parsed = match current.chars().next() {
                Some(' ') => HunkLine::Context(current[1..].to_owned()),
                Some('-') => HunkLine::Remove(current[1..].to_owned()),
                Some('+') => HunkLine::Add(current[1..].to_owned()),
                _ => {
                    return Err(PatchError::InvalidHunk {
                        line: first_line + index,
                        text: current.to_owned(),
                    })
                }
            };
            hunk_lines.push(parsed);
            index += 1;
        }
        if index == start {
            return Err(PatchError::InvalidHunk {
                line: first_line + index,
                text: "empty hunk".into(),
            });
        }
        hunks.push(Hunk {
            header,
            lines: hunk_lines,
        });
    }
    if hunks.is_empty() {
        return Err(PatchError::EmptyUpdate {
            path: path.to_owned(),
        });
    }
    Ok(hunks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_file_golden() {
        let actual = serde_json::to_string_pretty(
            &parse_patch(include_str!(
                "../../../tests/fixtures/d015-multi-file.patch"
            ))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            actual,
            include_str!("../../../tests/fixtures/d015-multi-file.json").trim()
        );
    }

    #[test]
    fn malformed_patches_are_typed() {
        assert!(matches!(parse_patch(""), Err(PatchError::MissingBegin)));
        assert!(matches!(
            parse_patch("*** Begin Patch\n*** Update File: a\n*** End Patch"),
            Err(PatchError::EmptyUpdate { .. })
        ));
        assert!(matches!(
            parse_patch("*** Begin Patch\n*** Add File: a\nx\n*** End Patch"),
            Err(PatchError::InvalidFileBody { .. })
        ));
    }

    fn temp_root(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("harness-rs-d016-{label}-{}", unique_id()));
        fs::create_dir(&root).unwrap();
        root
    }

    #[test]
    fn applies_add_update_delete_as_one_multi_file_transaction() {
        let root = temp_root("success");
        fs::write(root.join("old.txt"), "before\n").unwrap();
        let patch = parse_patch("*** Begin Patch\n*** Add File: new.txt\n+one\n+two\n*** Update File: old.txt\n@@\n-before\n+after\n*** Delete File: gone.txt\n*** End Patch").unwrap();
        fs::write(root.join("gone.txt"), "remove me").unwrap();
        apply_patch(&root, &patch).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("new.txt")).unwrap(),
            "one\ntwo\n"
        );
        assert_eq!(fs::read_to_string(root.join("old.txt")).unwrap(), "after\n");
        assert!(!root.join("gone.txt").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_patch_leaves_every_file_unchanged() {
        let root = temp_root("rollback");
        fs::write(root.join("first.txt"), "one\n").unwrap();
        let patch = parse_patch("*** Begin Patch\n*** Update File: first.txt\n@@\n-one\n+changed\n*** Delete File: missing.txt\n*** End Patch").unwrap();
        assert!(apply_patch(&root, &patch).is_err());
        assert_eq!(fs::read_to_string(root.join("first.txt")).unwrap(), "one\n");
        assert!(!root.join(".harness-patch").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
