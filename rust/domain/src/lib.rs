//! Domain behavior of Douyinhehe, independent of a GUI, runtime or network.
#![forbid(unsafe_code)]

pub mod cta;
mod file_text;
pub mod glossary;
pub mod metrics;
pub mod numbers;
pub mod postiz;
pub mod reports;
pub mod subtitles;
pub mod text;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainError {
    pub kind: String,
    pub message: String,
}

impl DomainError {
    pub fn new(kind: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            message: message.into(),
        }
    }

    pub fn value(message: impl Into<String>) -> Self {
        Self::new("ValueError", message)
    }
}

impl std::fmt::Display for DomainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

impl std::error::Error for DomainError {}
pub type Result<T> = std::result::Result<T, DomainError>;
