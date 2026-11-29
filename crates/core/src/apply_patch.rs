//! Parser for the deliberately small, Codex-style `apply_patch` format.
//!
//! This is the D015 parsing boundary. Applying the parsed operations to a
//! filesystem is intentionally left to the following day so parsing remains
//! side-effect free.

use serde::Serialize;
use std::fmt;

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
}
