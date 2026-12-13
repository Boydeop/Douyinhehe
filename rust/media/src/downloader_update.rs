//! Explicit, bounded and authenticated-origin verification for the official standalone updater.
use crate::{
    MediaError, Result,
    downloader::{DownloadEngines, health},
    render::MediaContext,
};
use reqwest::{blocking::Client, redirect::Policy};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{ffi::OsString, fs, io::Read, path::Path, time::Duration};
const RELEASE_API: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const CAP: usize = 120 * 1024 * 1024;
fn trusted(url: &url::Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.host_str().is_some_and(|h| {
            matches!(
                h,
                "api.github.com"
                    | "github.com"
                    | "objects.githubusercontent.com"
                    | "release-assets.githubusercontent.com"
            )
        })
}
fn read(client: &Client, url: &str, cap: usize, ctx: &MediaContext) -> Result<Vec<u8>> {
    let parsed = url::Url::parse(url)
        .map_err(|_| MediaError::value("Nguồn cập nhật không thuộc GitHub HTTPS chính thức."))?;
    if !trusted(&parsed) {
        return Err(MediaError::value(
            "Nguồn cập nhật không thuộc GitHub HTTPS chính thức.",
        ));
    }
    ctx.check()?;
    let response = client
        .get(url)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|e| MediaError::runtime(e.to_string()))?;
    let mut response = response.take((cap + 1) as u64);
    let mut content = Vec::new();
    let mut buffer = [0; 65536];
    loop {
        ctx.check()?;
        let count = response.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        content.extend_from_slice(&buffer[..count]);
        if content.len() > cap {
            return Err(MediaError::value("Tệp cập nhật vượt dung lượng an toàn."));
        }
    }
    Ok(content)
}
pub fn update_ytdlp(ctx: &MediaContext, tools: &Path, confirmed: bool) -> Result<Value> {
    if !confirmed {
        return Err(MediaError::new(
            "PermissionError",
            "Cần người dùng xác nhận trước khi tải/cập nhật yt-dlp.",
        ));
    }
    if !cfg!(windows) {
        return Err(MediaError::new(
            "OSError",
            "Cập nhật yt-dlp.exe chỉ hỗ trợ ứng dụng Windows.",
        ));
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("Douyinhehe-DownloaderUpdate/2.1")
        .default_headers({
            let mut h = reqwest::header::HeaderMap::new();
            h.insert(
                reqwest::header::ACCEPT,
                reqwest::header::HeaderValue::from_static("application/vnd.github+json"),
            );
            h
        })
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() > 10 {
                attempt.error("Too many redirects")
            } else if trusted(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("Nguồn cập nhật không thuộc GitHub HTTPS chính thức.")
            }
        }))
        .build()
        .map_err(|e| MediaError::runtime(e.to_string()))?;
    let release: Value = serde_json::from_slice(&read(&client, RELEASE_API, 1024 * 1024, ctx)?)?;
    let tag = release["tag_name"].as_str().unwrap_or("");
    let valid = regex::Regex::new(r"^\d{4}\.\d{2}\.\d{2}(?:\.\d+)?$")
        .map_err(|e| MediaError::runtime(e.to_string()))?;
    if !valid.is_match(tag) {
        return Err(MediaError::value(
            "Phiên bản yt-dlp từ GitHub không hợp lệ.",
        ));
    }
    let assets = release["assets"].as_array().ok_or_else(|| {
        MediaError::runtime("GitHub Release không có đủ file yt-dlp.exe và SHA2-256SUMS.")
    })?;
    let exe = assets.iter().find(|a| a["name"] == "yt-dlp.exe");
    let sums = assets.iter().find(|a| a["name"] == "SHA2-256SUMS");
    let (Some(exe), Some(sums)) = (exe, sums) else {
        return Err(MediaError::runtime(
            "GitHub Release không có đủ file yt-dlp.exe và SHA2-256SUMS.",
        ));
    };
    let digest = exe["digest"].as_str().unwrap_or("").to_lowercase();
    if !digest.starts_with("sha256:")
        || digest.len() != 71
        || !digest[7..].chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err(MediaError::runtime(
            "GitHub không cung cấp SHA-256 của file phát hành; từ chối cập nhật.",
        ));
    }
    let base = format!("https://github.com/yt-dlp/yt-dlp/releases/download/{tag}/");
    if exe["browser_download_url"] != format!("{base}yt-dlp.exe")
        || sums["browser_download_url"] != format!("{base}SHA2-256SUMS")
    {
        return Err(MediaError::value(
            "Đường dẫn tài sản không trùng GitHub Release chính thức.",
        ));
    }
    let checksum_bytes = read(&client, &format!("{base}SHA2-256SUMS"), 128 * 1024, ctx)?;
    let checksum_text =
        String::from_utf8(checksum_bytes).map_err(|e| MediaError::value(e.to_string()))?;
    let re = regex::Regex::new(r"^([0-9a-fA-F]{64})\s+\*?yt-dlp\.exe$")
        .map_err(|e| MediaError::runtime(e.to_string()))?;
    let expected = checksum_text
        .lines()
        .find_map(|l| re.captures(l.trim()).map(|c| c[1].to_lowercase()))
        .ok_or_else(|| MediaError::value("Checksum trong release và GitHub API không khớp."))?;
    if digest != format!("sha256:{expected}") {
        return Err(MediaError::value(
            "Checksum trong release và GitHub API không khớp.",
        ));
    }
    fs::create_dir_all(tools)?;
    let temporary = tempfile::Builder::new()
        .prefix("yt-dlp-update-")
        .tempdir_in(tools)?;
    let staged = temporary.path().join("yt-dlp.exe");
    let content = read(&client, &format!("{base}yt-dlp.exe"), CAP, ctx)?;
    if hex::encode(Sha256::digest(&content)) != expected {
        return Err(MediaError::value(
            "Checksum file yt-dlp.exe không đúng. Không cài đặt.",
        ));
    }
    fs::write(&staged, &content)?;
    let spec = douyin_runtime::ProcessSpec {
        program: staged.clone(),
        args: vec![OsString::from("--version")],
        stdin: None,
        timeout: Duration::from_secs(25),
        max_capture: 1024 * 1024,
    };
    let output = douyin_runtime::run_process(&spec, &ctx.cancel, None)?;
    if output.status != 0 || String::from_utf8_lossy(&output.stdout).trim() != tag {
        return Err(MediaError::runtime(
            "yt-dlp.exe vừa tải không vượt qua kiểm tra phiên bản.",
        ));
    }
    ctx.check()?;
    let dest = tools.join("yt-dlp.exe");
    replace(&staged, &dest)?;
    Ok(health(ctx, &DownloadEngines::discover(tools)))
}
#[cfg(not(windows))]
fn replace(source: &Path, target: &Path) -> Result<()> {
    fs::rename(source, target)?;
    Ok(())
}
#[cfg(windows)]
fn replace(source: &Path, target: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    use windows::core::PCWSTR;
    let source: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect(); // SAFETY: both null-terminated UTF-16 arrays remain alive for the call and point to owned paths; the flags request atomic replacement of only this explicit downloader destination.
    unsafe {
        MoveFileExW(
            PCWSTR(source.as_ptr()),
            PCWSTR(target.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
        .map_err(|e| MediaError::new("OSError", e.to_string()))?
    }
    Ok(())
}
