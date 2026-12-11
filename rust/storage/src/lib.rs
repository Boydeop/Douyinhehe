//! Native persistent state, verified assets and project documents.
//! The Python implementation remains an oracle until all parity gates pass.

pub mod assets;
pub mod credentials;
pub mod files;
pub mod identity;
pub mod projects;
mod python_values;
pub mod settings;
mod store;

pub use identity::{canonical_json, canonical_sha256, json_dumps};
pub use store::{LicenseGrant, Store, now_utc, user_data_dir, verify_affiliate_url};

use std::fmt;

/// Source-compatible error categories at JSON/UI boundaries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataError {
    pub kind: &'static str,
    pub message: String,
}

impl DataError {
    pub fn value(message: impl Into<String>) -> Self {
        Self {
            kind: "ValueError",
            message: message.into(),
        }
    }
    pub fn permission(message: impl Into<String>) -> Self {
        Self {
            kind: "PermissionError",
            message: message.into(),
        }
    }
    pub fn runtime(message: impl Into<String>) -> Self {
        Self {
            kind: "RuntimeError",
            message: message.into(),
        }
    }
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for DataError {}
