#![forbid(unsafe_code)]

pub mod jobs;
pub mod logging;
pub mod process;
pub mod resources;

use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub use jobs::{JobEvent, JobRecord, JobState, Resource, Runtime, TaskContext};
pub use process::{ProcessOutput, ProcessSpec, run_process, run_process_with_environment};

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    #[error("Đã hủy tác vụ.")]
    Cancelled { partial: Option<Value> },
    #[error("Tác vụ vượt thời gian cho phép.")]
    Timeout,
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Failed(String),
    #[error("{message}")]
    FailedPartial { message: String, partial: Value },
}

#[derive(Clone, Default, Debug)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn from_flag(flag: Arc<AtomicBool>) -> Self {
        Self(flag)
    }
    pub fn flag(&self) -> Arc<AtomicBool> {
        self.0.clone()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    pub fn check(&self) -> Result<(), RuntimeError> {
        if self.is_cancelled() {
            Err(RuntimeError::Cancelled { partial: None })
        } else {
            Ok(())
        }
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub struct LatestRequest(u64);

impl LatestRequest {
    pub fn begin(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(1);
        self.0
    }
    pub fn current(&self, token: u64) -> bool {
        self.0 == token
    }
}
