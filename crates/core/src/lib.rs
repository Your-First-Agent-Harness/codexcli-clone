//! Clean-room core primitives for a Codex-like turn engine.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    Empty,
    InvalidNumber,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "input is empty"),
            Self::InvalidNumber => write!(f, "input is not a valid integer"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Parses a trimmed integer while preserving a typed error boundary.
pub fn parse_count(input: &str) -> Result<i64, ParseError> {
    let value = input.trim();
    if value.is_empty() {
        return Err(ParseError::Empty);
    }
    value.parse().map_err(|_| ParseError::InvalidNumber)
}

pub fn add(left: i64, right: i64) -> i64 {
    left + right
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_count_accepts_whitespace() {
        assert_eq!(parse_count(" 42 "), Ok(42));
    }

    #[test]
    fn parse_count_reports_typed_errors() {
        assert_eq!(parse_count(""), Err(ParseError::Empty));
        assert_eq!(parse_count("x"), Err(ParseError::InvalidNumber));
    }
}
