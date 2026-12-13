//! Native media, rendering and model adapters. External downloader engines are explicit.
//! This crate never executes Python application modules.
pub mod downloader;
pub mod downloader_update;
pub mod geometry;
pub mod masks;
pub mod models;
pub mod overlay;
pub mod render;
pub mod subtitles;
pub mod tts;

pub use geometry::VideoGeometry;
pub use masks::MaskRegion;
pub use render::{
    EditPreset, MediaContext, build_edit_command, extract_preview_frame, probe_video, render_video,
};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
#[error("{kind}: {message}")]
pub struct MediaError {
    pub kind: String,
    pub message: String,
}
pub type Result<T> = std::result::Result<T, MediaError>;
impl MediaError {
    pub fn new(kind: &str, message: impl Into<String>) -> Self {
        Self {
            kind: kind.to_owned(),
            message: message.into(),
        }
    }
    pub fn value(message: impl Into<String>) -> Self {
        Self::new("ValueError", message)
    }
    pub fn runtime(message: impl Into<String>) -> Self {
        Self::new("RuntimeError", message)
    }
    pub fn missing(path: &Path) -> Self {
        Self::new("FileNotFoundError", path.display().to_string())
    }
}
impl From<std::io::Error> for MediaError {
    fn from(value: std::io::Error) -> Self {
        Self::new("OSError", value.to_string())
    }
}
impl From<serde_json::Error> for MediaError {
    fn from(value: serde_json::Error) -> Self {
        Self::value(value.to_string())
    }
}
impl From<image::ImageError> for MediaError {
    fn from(value: image::ImageError) -> Self {
        Self::runtime(value.to_string())
    }
}
impl From<anyhow::Error> for MediaError {
    fn from(value: anyhow::Error) -> Self {
        if let Some(error) = value.downcast_ref::<douyin_storage::DataError>() {
            Self::new(error.kind, error.message.clone())
        } else if let Some(error) = value.downcast_ref::<douyin_runtime::RuntimeError>() {
            match error {
                douyin_runtime::RuntimeError::Cancelled { .. } => {
                    Self::new("CancelledError", error.to_string())
                }
                _ => Self::runtime(error.to_string()),
            }
        } else {
            Self::runtime(value.to_string())
        }
    }
}
impl From<douyin_runtime::RuntimeError> for MediaError {
    fn from(value: douyin_runtime::RuntimeError) -> Self {
        match value {
            douyin_runtime::RuntimeError::Cancelled { .. } => {
                Self::new("CancelledError", value.to_string())
            }
            douyin_runtime::RuntimeError::Timeout => Self::new("TimeoutExpired", value.to_string()),
            _ => Self::runtime(value.to_string()),
        }
    }
}
