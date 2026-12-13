//! Offline narration. No paid service fallback is performed.
use crate::{MediaError, Result, render::MediaContext};
use douyin_runtime::{ProcessSpec, run_process};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
pub fn piper_voice(
    ctx: &MediaContext,
    text: &str,
    target: &Path,
    executable: &Path,
    model: &Path,
) -> Result<PathBuf> {
    if text.trim().is_empty() || !executable.is_file() || !model.is_file() {
        return Err(MediaError::value(
            "Piper cần văn bản, tệp piper.exe và model giọng đọc hợp lệ.",
        ));
    }
    if target
        .extension()
        .and_then(|v| v.to_str())
        .map(str::to_lowercase)
        != Some("wav".into())
    {
        return Err(MediaError::value("Piper chỉ xuất giọng đọc WAV."));
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?
    }
    let spec = ProcessSpec {
        program: executable.to_owned(),
        args: vec![
            OsString::from("--model"),
            model.as_os_str().to_owned(),
            OsString::from("--output_file"),
            target.as_os_str().to_owned(),
        ],
        stdin: Some(text.as_bytes().to_vec()),
        timeout: Duration::from_secs(180),
        max_capture: 1024 * 1024,
    };
    let output = run_process(&spec, &ctx.cancel, None)?;
    if output.status != 0 || fs::metadata(target).map(|s| s.len()).unwrap_or(0) == 0 {
        let _ = fs::remove_file(target);
        return Err(MediaError::runtime(format!(
            "Piper không tạo được giọng đọc: {}",
            String::from_utf8_lossy(&output.stderr)
                .chars()
                .rev()
                .take(600)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>()
        )));
    }
    Ok(target.to_owned())
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct SystemVoice {
    pub id: String,
    pub name: String,
    pub languages: Vec<String>,
}
#[cfg(not(windows))]
pub fn system_voices() -> Result<Vec<SystemVoice>> {
    Err(MediaError::runtime(
        "Windows SAPI chỉ khả dụng trên Windows; hãy cấu hình Piper trên hệ thống này.",
    ))
}
#[cfg(not(windows))]
pub fn system_voice(
    _ctx: &MediaContext,
    text: &str,
    _target: &Path,
    _voice_id: &str,
) -> Result<PathBuf> {
    if text.trim().is_empty() {
        return Err(MediaError::value("Không có nội dung để đọc."));
    }
    Err(MediaError::runtime(
        "Windows SAPI chỉ khả dụng trên Windows; hãy cấu hình Piper trên hệ thống này.",
    ))
}
#[cfg(windows)]
mod sapi;
#[cfg(windows)]
pub use sapi::{system_voice, system_voices};
