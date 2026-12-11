#![cfg(feature = "test-fixtures")]
use douyin_media::{
    MediaContext,
    downloader::{DownloadEngines, DownloadRequest, download_authorized, download_f2, health},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
fn source(root: &Path) -> PathBuf {
    let source = root.join("source.mp4");
    let output = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=white:size=256x256:rate=5:duration=0.4",
            "-c:v",
            "libx264",
            "-threads",
            "1",
        ])
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    source
}
fn url(kind: &str, source: &Path) -> String {
    let mut url = url::Url::parse(&format!("https://v.douyin.com/{kind}")).unwrap();
    url.query_pairs_mut()
        .append_pair("fixture", &source.to_string_lossy());
    url.to_string()
}
#[test]
fn f2_session_manifest_integrity_and_conditional_fallback() {
    if Command::new("ffmpeg").arg("-version").output().is_err() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let source = source(root.path());
    let mut ctx = MediaContext::discover().unwrap();
    ctx.threads = 1;
    let engine = PathBuf::from(env!("CARGO_BIN_EXE_download_fixture_engine"));
    let engines = DownloadEngines {
        f2: Some(engine.clone()),
        ytdlp: Some(engine),
    };
    assert_eq!(health(&ctx, &engines)["F2"]["ready"], true);
    assert_eq!(health(&ctx, &engines)["yt-dlp"]["ready"], true);
    let history = root.path().join("downloads");
    fs::create_dir_all(&history).unwrap();
    let old = history.join("old.mp4");
    fs::write(&old, b"old history untouched").unwrap();
    let request = DownloadRequest {
        url: url("success", &source),
        folder: history.clone(),
        mode: "auto".into(),
        max_items: 1,
    };
    let first = download_authorized(&ctx, &engines, &request, &request.url, None).unwrap();
    let second = download_authorized(&ctx, &engines, &request, &request.url, None).unwrap();
    assert_eq!(first.len(), 1);
    assert_ne!(first, second);
    assert_ne!(first[0].parent(), Some(history.as_path()));
    assert_eq!(fs::read(&old).unwrap(), b"old history untouched");
    let request = DownloadRequest {
        url: url("unsupported", &source),
        ..request
    };
    let fallback = download_authorized(&ctx, &engines, &request, &request.url, None).unwrap();
    assert_eq!(fallback[0].file_name().unwrap(), "fallback.mp4");
    let request = DownloadRequest {
        url: url("denied", &source),
        ..request
    };
    let error = download_authorized(&ctx, &engines, &request, &request.url, None).unwrap_err();
    assert!(error.message.contains("403"));
    assert!(!error.message.contains("yt-dlp:"));
    assert!(
        download_authorized(&ctx, &engines, &request, "https://v.douyin.com/wrong", None)
            .unwrap_err()
            .message
            .contains("đúng URL")
    );
    let error = download_f2(
        &ctx,
        &engines,
        &url("escape", &source),
        &history,
        1,
        "one",
        None,
    )
    .unwrap_err();
    assert!(error.message.contains("ngoài lượt tải"));
    ctx.cancel.cancel();
    assert_eq!(
        download_f2(
            &ctx,
            &engines,
            &url("success", &source),
            &history,
            1,
            "one",
            None
        )
        .unwrap_err()
        .kind,
        "CancelledError"
    );
}
