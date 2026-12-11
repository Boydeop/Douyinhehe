//! Explicit external download engines. Their embedded Python remains a third-party dependency.
use crate::{
    MediaError, Result,
    render::{MediaContext, absolute, probe_video},
};
use douyin_runtime::{ProcessSpec, run_process};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};
fn urls_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?i)https?://[^\s<>"']+"#).expect("constant URL regex"))
}
pub fn parse_douyin_urls(text: &str) -> Result<Vec<String>> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for m in urls_re().find_iter(text) {
        let value = m
            .as_str()
            .trim_end_matches(['.', ',', ')', ';', '，', '。', '！', '？', '!', '?', ']']);
        let parsed = url::Url::parse(value)
            .map_err(|_| MediaError::value(format!("URL không thuộc Douyin HTTPS: {value}")))?;
        let host = parsed.host_str().unwrap_or("").to_lowercase();
        let host = host.trim_end_matches('.');
        let authority = value
            .split_once("://")
            .map(|(_, tail)| tail.split(['/', '?', '#']).next().unwrap_or(""))
            .unwrap_or("");
        if parsed.scheme() != "https"
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || authority.contains(':')
            || !["douyin.com", "iesdouyin.com"]
                .iter()
                .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")))
        {
            return Err(MediaError::value(format!(
                "URL không thuộc Douyin HTTPS: {value}"
            )));
        }
        if seen.insert(value.to_owned()) {
            found.push(value.to_owned())
        }
    }
    if found.is_empty() {
        return Err(MediaError::value("Không tìm thấy URL Douyin HTTPS hợp lệ."));
    }
    Ok(found)
}
pub fn is_channel_url(value: &str) -> bool {
    if parse_douyin_urls(value).ok() != Some(vec![value.to_owned()]) {
        return false;
    }
    let Ok(parsed) = url::Url::parse(value) else {
        return false;
    };
    let parts: Vec<_> = parsed
        .path()
        .strip_suffix('/')
        .unwrap_or(parsed.path())
        .split('/')
        .collect();
    parts.len() == 3 && parts[0].is_empty() && parts[1] == "user" && !parts[2].is_empty()
}
pub fn selected_video_from_profile(value: &str) -> Option<String> {
    if !is_channel_url(value) {
        return None;
    }
    let parsed = url::Url::parse(value).ok()?;
    let matches: Vec<_> = parsed
        .query_pairs()
        .filter(|(k, _)| k == "vid")
        .map(|(_, v)| v.into_owned())
        .collect();
    if matches.len() != 1
        || !(12..=24).contains(&matches[0].len())
        || !matches[0].chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    Some(format!("https://www.douyin.com/video/{}", matches[0]))
}
pub fn classify_douyin_url(value: &str) -> Result<&'static str> {
    if parse_douyin_urls(value)? != [value] {
        return Err(MediaError::value("Chỉ chọn một URL Douyin hợp lệ."));
    }
    Ok(if is_channel_url(value) {
        "channel"
    } else {
        "batch"
    })
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloadEngines {
    pub f2: Option<PathBuf>,
    pub ytdlp: Option<PathBuf>,
}
impl DownloadEngines {
    pub fn discover(tools: &Path) -> Self {
        let exe = std::env::current_exe().ok();
        let bin = exe.as_deref().and_then(Path::parent).map(|p| p.join("bin"));
        let worker = if cfg!(windows) {
            "DouyinF2Worker.exe"
        } else {
            "DouyinF2Worker"
        };
        let f2 = bin
            .as_ref()
            .map(|p| p.join(worker))
            .filter(|p| p.is_file())
            .or_else(|| Some(tools.join(worker)).filter(|p| p.is_file()));
        let ytdlp = Some(tools.join(if cfg!(windows) {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        }))
        .filter(|p| p.is_file())
        .or_else(|| {
            bin.map(|b| {
                b.join(if cfg!(windows) {
                    "yt-dlp.exe"
                } else {
                    "yt-dlp"
                })
            })
            .filter(|p| p.is_file())
        });
        Self { f2, ytdlp }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloadRequest {
    pub url: String,
    pub folder: PathBuf,
    #[serde(default = "auto")]
    pub mode: String,
    #[serde(default = "thirty")]
    pub max_items: u32,
}
fn auto() -> String {
    "auto".into()
}
fn thirty() -> u32 {
    30
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloaderHealth {
    pub ready: bool,
    pub detail: String,
    pub version: String,
}
fn process(
    ctx: &MediaContext,
    program: &Path,
    args: Vec<OsString>,
    timeout: u64,
) -> Result<douyin_runtime::ProcessOutput> {
    run_process(
        &ProcessSpec {
            program: program.to_owned(),
            args,
            stdin: None,
            timeout: Duration::from_secs(timeout),
            max_capture: 1024 * 1024,
        },
        &ctx.cancel,
        None,
    )
    .map_err(Into::into)
}
pub fn health(ctx: &MediaContext, engines: &DownloadEngines) -> Value {
    let f2 = match engines.f2.as_deref() {
        None => json!({"ready":false,"detail":"Thiếu F2 worker. Giải nén đầy đủ bản portable."}),
        Some(worker) => match process(ctx, worker, vec!["--doctor".into()], 30) {
            Ok(output) => {
                json!({"ready":output.status==0,"detail":redact(&format!("{}\n{}",String::from_utf8_lossy(&output.stdout),String::from_utf8_lossy(&output.stderr))).chars().take(400).collect::<String>()})
            }
            Err(e) => json!({"ready":false,"detail":format!("F2 worker lỗi: {}",e.kind)}),
        },
    };
    let ytdlp = match engines.ytdlp.as_deref() {
        None => {
            json!({"ready":false,"detail":"Không có yt-dlp. Có thể dùng bản cập nhật chính thức trên Windows."})
        }
        Some(exe) => match process(ctx, exe, vec!["--version".into()], 12) {
            Ok(o) => {
                let version = String::from_utf8_lossy(&o.stdout).trim().to_owned();
                let valid = Regex::new(r"^\d{4}\.\d{2}\.\d{2}(?:\.\d+)?$")
                    .map(|r| r.is_match(&version))
                    .unwrap_or(false);
                json!({"ready":o.status==0&&valid,"version":version,"detail":"Sẵn sàng. Việc tải còn tùy quyền truy cập của Douyin."})
            }
            Err(e) => json!({"ready":false,"detail":e.message}),
        },
    };
    json!({"F2":f2,"yt-dlp":ytdlp})
}
fn redact(value: &str) -> String {
    douyin_runtime::logging::redact(value, &[])
}
pub fn diagnose_failure(value: &str) -> &'static str {
    let raw = value.to_lowercase();
    if raw.contains("unsupported url") || raw.contains("no suitable extractor") {
        "Liên kết chưa được yt-dlp hỗ trợ. Kiểm tra URL Douyin và phiên bản yt-dlp."
    } else if raw.contains("403") || raw.contains("forbidden") {
        "Douyin từ chối truy cập (403). Kiểm tra quyền tải, không thử vượt giới hạn truy cập."
    } else if raw.contains("429") || raw.contains("rate limit") || raw.contains("too many requests")
    {
        "Douyin đang giới hạn yêu cầu (429). Dừng tải, thử lại sau theo chính sách nền tảng."
    } else if raw.contains("captcha") || raw.contains("login") || raw.contains("sign in") {
        "Douyin yêu cầu xác minh hoặc đăng nhập. Ứng dụng không vượt CAPTCHA hay xác minh."
    } else if raw.contains("timed out") || raw.contains("timeout") {
        "Kết nối hết thời gian chờ. Hãy kiểm tra mạng và thử lại."
    } else if raw.contains("certificate") || raw.contains("ssl") {
        "Lỗi chứng chỉ HTTPS. Kiểm tra ngày giờ hệ thống và kết nối mạng."
    } else {
        "Không tải được video. Kiểm tra giấy phép, URL và xem nhật ký đã che thông tin nhạy cảm."
    }
}
pub fn verify_downloaded_media(
    ctx: &MediaContext,
    files: &[PathBuf],
    folder: &Path,
) -> Result<Vec<PathBuf>> {
    let root = absolute(folder)?;
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for candidate in files {
        ctx.check()?;
        let Ok(path) = fs::canonicalize(candidate) else {
            continue;
        };
        let ext = path
            .extension()
            .and_then(|p| p.to_str())
            .unwrap_or("")
            .to_lowercase();
        if !path.starts_with(&root)
            || !matches!(ext.as_str(), "mp4" | "mov" | "mkv" | "webm")
            || fs::metadata(&path).map(|m| m.len()).unwrap_or(0) < 1024
        {
            continue;
        }
        match probe_video(ctx, &path) {
            Ok(_) => {
                if seen.insert(path.clone()) {
                    result.push(path)
                }
            }
            Err(error) => {
                ctx.check()?;
                if error.kind == "CancelledError" {
                    return Err(error);
                }
            }
        }
    }
    Ok(result)
}
pub fn download_f2(
    ctx: &MediaContext,
    engines: &DownloadEngines,
    url: &str,
    folder: &Path,
    max_items: u32,
    mode: &str,
    mut progress: Option<&mut dyn FnMut(&str)>,
) -> Result<Vec<PathBuf>> {
    if !matches!(mode, "one" | "post") {
        return Err(MediaError::value(
            "Chế độ F2 phải là video (one) hoặc kênh (post).",
        ));
    }
    let worker=engines.f2.as_deref().ok_or_else(||MediaError::runtime("Chưa tìm thấy DouyinF2Worker.exe trong thư mục bin. Hãy dùng bản portable chính thức và giải nén đầy đủ."))?;
    let root = absolute(folder)?;
    fs::create_dir_all(&root)?;
    let session = tempfile::Builder::new()
        .prefix("F2-")
        .tempdir_in(&root)?
        .keep();
    let result = session.join(".douyin-f2-result.json");
    if let Some(p) = progress.as_mut() {
        p(&format!(
            "F2: đang xử lý {}",
            if mode == "post" {
                "bài đăng kênh"
            } else {
                "video đơn lẻ/link ngắn"
            }
        ))
    }
    let args = vec![
        "--mode".into(),
        mode.into(),
        "--url".into(),
        url.into(),
        "--path".into(),
        session.clone().into_os_string(),
        "--result-file".into(),
        result.clone().into_os_string(),
        "--max-counts".into(),
        if mode == "post" {
            max_items.to_string().into()
        } else {
            "1".into()
        },
    ];
    let spec = ProcessSpec {
        program: worker.to_owned(),
        args,
        stdin: None,
        timeout: Duration::from_secs(3600),
        max_capture: 1024 * 1024,
    };
    let output = douyin_runtime::run_process_with_environment(
        &spec,
        &ctx.cancel,
        None,
        Some(&root),
        &[(OsString::from("PYTHONIOENCODING"), OsString::from("utf-8"))],
    )?;
    let diagnostic = redact(&format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    ));
    let diagnostic = diagnostic
        .chars()
        .rev()
        .take(1600)
        .collect::<String>()
        .chars()
        .rev()
        .collect::<String>()
        .trim()
        .to_owned();
    if output.status != 0 {
        return Err(MediaError::runtime(format!(
            "F2 ({mode}) lỗi mã {}. {}. Thông tin kỹ thuật: {}",
            output.status,
            diagnose_failure(&diagnostic),
            diagnostic.chars().take(650).collect::<String>()
        )));
    }
    let parsed = (|| -> Result<Vec<PathBuf>> {
        ctx.check()?;
        if !result.is_file() || fs::metadata(&result)?.len() > 2_000_000 {
            return Err(MediaError::value(
                "Worker chưa trả manifest kết quả hợp lệ; cần dùng worker cùng bản phát hành.",
            ));
        }
        let payload: Value = serde_json::from_slice(&fs::read(&result)?)?;
        let values = payload
            .get("files")
            .and_then(Value::as_array)
            .filter(|v| v.len() <= 5000 && v.iter().all(Value::is_string))
            .filter(|_| payload["version"] == 1)
            .ok_or_else(|| MediaError::value("Manifest kết quả F2 không hợp lệ."))?;
        let mut candidates = Vec::new();
        for value in values {
            ctx.check()?;
            let path = Path::new(
                value
                    .as_str()
                    .ok_or_else(|| MediaError::value("Manifest kết quả F2 không hợp lệ."))?,
            );
            let combined = session.join(path);
            let resolved = absolute(&combined)?;
            if path.is_absolute() || !resolved.starts_with(&session) {
                return Err(MediaError::value(
                    "F2 trả đường dẫn ngoài lượt tải hiện tại.",
                ));
            }
            candidates.push(combined)
        }
        verify_downloaded_media(ctx, &candidates, &session)
    })();
    let _ = fs::remove_file(&result);
    let files = parsed.map_err(|e| {
        if e.kind == "CancelledError" {
            e
        } else {
            MediaError::runtime(format!(
                "F2 ({mode}) không ghi video MP4 mới đã xác minh. {}",
                e.message
            ))
        }
    })?;
    if files.is_empty() {
        return Err(MediaError::runtime(format!(
            "F2 ({mode}) kết thúc nhưng không ghi video MP4 mới. Có thể video đã tải trước, trang không có video công khai, hoặc Douyin yêu cầu quyền truy cập. Chi tiết F2: {}",
            diagnostic.chars().take(650).collect::<String>()
        )));
    }
    if let Some(p) = progress {
        p(&format!(
            "F2 ({mode}): đã xác minh {} video MP4 mới.",
            files.len()
        ))
    }
    Ok(files)
}
/// The caller must validate and persist its complete licensing grant before calling this engine boundary.
/// `authorized_source` is the exact grant URL; a mismatched grant can never download another URL.
pub fn download_authorized(
    ctx: &MediaContext,
    engines: &DownloadEngines,
    request: &DownloadRequest,
    authorized_source: &str,
    mut progress: Option<&mut dyn FnMut(&str)>,
) -> Result<Vec<PathBuf>> {
    if !parse_douyin_urls(&request.url)?.contains(&request.url) {
        return Err(MediaError::value("URL không hợp lệ."));
    }
    if authorized_source != request.url {
        return Err(MediaError::value(
            "Giấy phép phải gắn với đúng URL tải xuống.",
        ));
    }
    if !matches!(request.mode.as_str(), "auto" | "batch" | "channel") {
        return Err(MediaError::value("Chế độ tải không hợp lệ."));
    }
    let mode = if request.mode == "auto" {
        classify_douyin_url(&request.url)?
    } else {
        &request.mode
    };
    if mode == "batch" && is_channel_url(&request.url) {
        return Err(MediaError::value(
            "Đây là URL hồ sơ Douyin. Chọn Tự nhận diện hoặc Nguyên kênh để dùng F2.",
        ));
    }
    if mode == "channel" && !is_channel_url(&request.url) {
        return Err(MediaError::value(
            "Nguyên kênh yêu cầu URL có dạng douyin.com/user/...",
        ));
    }
    if request.max_items > 5000 || (mode == "batch" && request.max_items == 0) {
        return Err(MediaError::value(
            "Giới hạn tải phải từ 1 đến 5000, hoặc 0 cho toàn kênh.",
        ));
    }
    fs::create_dir_all(&request.folder)?;
    ctx.check()?;
    if mode == "channel" {
        return download_f2(
            ctx,
            engines,
            &request.url,
            &request.folder,
            request.max_items,
            "post",
            progress,
        );
    }
    if engines.f2.is_some() {
        let result = download_f2(
            ctx,
            engines,
            &request.url,
            &request.folder,
            1,
            "one",
            progress.as_mut().map(|p| &mut **p as &mut dyn FnMut(&str)),
        );
        match result {
            Ok(files) => return Ok(files),
            Err(e) => {
                let error = e.message.to_lowercase();
                let denied = [
                    "403",
                    "429",
                    "captcha",
                    "login",
                    "đăng nhập",
                    "xác minh",
                    "forbidden",
                ]
                .iter()
                .any(|s| error.contains(s));
                let unsupported = [
                    "unsupported",
                    "not supported",
                    "không hỗ trợ",
                    "invalid url",
                ]
                .iter()
                .any(|s| error.contains(s));
                if denied || !unsupported {
                    return Err(e);
                }
                if let Some(p) = progress.as_mut() {
                    p("F2 không hỗ trợ URL này; đang thử yt-dlp như một phương án dự phòng.")
                }
            }
        }
    } else if let Some(p) = progress.as_mut() {
        p("F2 chưa được cài kèm. Đang dùng yt-dlp dự phòng.")
    }
    let executable=engines.ytdlp.as_deref().ok_or_else(||MediaError::runtime("F2 không khả dụng và Không có yt-dlp. Có thể dùng bản cập nhật chính thức trên Windows."))?;
    if let Some(p) = progress.as_mut() {
        p(&format!(
            "Bắt đầu tải {} (tối đa {} video)",
            request.url, request.max_items
        ))
    }
    let mut args: Vec<OsString> = [
        "--ignore-config",
        "--no-progress",
        "--no-warnings",
        "--no-overwrites",
        "--retries",
        "2",
        "--fragment-retries",
        "2",
        "--download-archive",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    args.push(
        request
            .folder
            .join(".douyinhehe-downloaded.txt")
            .into_os_string(),
    );
    args.extend([
        OsString::from("--no-playlist"),
        OsString::from("--paths"),
        request.folder.clone().into_os_string(),
        OsString::from("--output"),
        OsString::from("%(id)s.%(ext)s"),
        OsString::from("--print"),
        OsString::from("after_move:filepath"),
    ]);
    if request.max_items != 0 {
        args.extend([
            OsString::from("--playlist-end"),
            request.max_items.to_string().into(),
        ]);
    }
    args.push(request.url.clone().into());
    let output = process(ctx, executable, args, 3600)?;
    if output.status != 0 {
        let detail = redact(&format!(
            "{}{}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        ));
        return Err(MediaError::runtime(format!(
            "yt-dlp: {}. Chi tiết: {}",
            diagnose_failure(&detail),
            detail
                .chars()
                .rev()
                .take(700)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>()
        )));
    }
    let files = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    let files = verify_downloaded_media(ctx, &files, &request.folder)?;
    if files.is_empty() {
        return Err(MediaError::runtime(
            "yt-dlp kết thúc nhưng không tạo video mới hoặc tệp video hợp lệ. Nguồn có thể đã tải trước (download archive), đã hết hạn hoặc bị Douyin từ chối. Không đánh dấu tác vụ là tải thành công.",
        ));
    }
    Ok(files)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn correct_url_scopes() {
        assert_eq!(
            parse_douyin_urls("分享 https://v.douyin.com/abc。 https://v.douyin.com/abc").unwrap(),
            vec!["https://v.douyin.com/abc"]
        );
        assert!(parse_douyin_urls("https://douyin.com:443/video/1").is_err());
        assert!(is_channel_url("https://www.douyin.com/user/abc"));
        assert!(!is_channel_url("https://www.douyin.com/user/abc/deep"));
        assert_eq!(
            selected_video_from_profile("https://www.douyin.com/user/u?vid=123456789012"),
            Some("https://www.douyin.com/video/123456789012".into())
        );
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloaderStatus {
    pub ready: bool,
    pub version: String,
    pub origin: String,
    pub diagnostic: String,
    pub executable: String,
}

/// Report the actual standalone engine, preserving the original doctor field schema.
pub fn downloader_status(ctx: &MediaContext, engines: &DownloadEngines) -> DownloaderStatus {
    let Some(executable) = engines.ytdlp.as_ref() else {
        return DownloaderStatus {
            ready: false,
            version: String::new(),
            origin: "chưa cài".into(),
            diagnostic: "Không có yt-dlp. Có thể dùng bản cập nhật chính thức trên Windows.".into(),
            executable: String::new(),
        };
    };
    let external = executable.starts_with(douyin_storage::user_data_dir().join("tools"));
    let origin = if external {
        "yt-dlp.exe cập nhật riêng"
    } else {
        "Engine yt-dlp đi kèm"
    };
    let result = process(ctx, executable, vec!["--version".into()], 12);
    if let Ok(result) = result {
        let version = String::from_utf8_lossy(&result.stdout).trim().to_owned();
        let pattern = Regex::new(r"^\d{4}\.\d{2}\.\d{2}(?:\.\d+)?$");
        if result.status == 0 && pattern.is_ok_and(|p| p.is_match(&version)) {
            return DownloaderStatus {
                ready: true,
                version,
                origin: origin.into(),
                diagnostic: "Sẵn sàng. Việc tải còn tùy quyền truy cập của Douyin.".into(),
                executable: executable.to_string_lossy().into_owned(),
            };
        }
    }
    DownloaderStatus {
        ready: false,
        version: String::new(),
        origin: origin.into(),
        diagnostic: "File yt-dlp đã tải không chạy được. Hãy cài lại từ nguồn chính thức.".into(),
        executable: executable.to_string_lossy().into_owned(),
    }
}
