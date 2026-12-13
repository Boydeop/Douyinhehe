use crate::model::ClipEdit;
use anyhow::{Context, Result, bail};
use base64::Engine;
use douyin_runtime::{ProcessSpec, TaskContext, run_process};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    time::Duration,
};

pub fn create(root: &Path, task: &TaskContext) -> Result<Value> {
    std::fs::create_dir_all(root)?;
    let ctx = crate::operations::context(task)?;
    let source = root.join("clip-01-nguồn.mp4");
    let mut spec = ProcessSpec::new(ctx.ffmpeg.clone());
    spec.args = [
        "-v",
        "error",
        "-nostdin",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=720x1280:rate=12:duration=6",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=6",
        "-vf",
        "setsar=2",
        "-c:v",
        "mpeg4",
        "-threads",
        "1",
        "-q:v",
        "5",
        "-c:a",
        "aac",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    spec.args.push(source.clone().into_os_string());
    spec.timeout = Duration::from_secs(45);
    let output = run_process(&spec, &task.cancel, None)?;
    if output.status != 0 {
        bail!(
            "Native GUI fixture generation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let mut files = vec![source.clone()];
    for i in 2..=12 {
        let file = root.join(format!("clip-{i:02}.mp4"));
        std::fs::hard_link(&source, &file)?;
        files.push(file);
    }
    let subtitle = root.join("phụ-đề.srt");
    std::fs::write(
        &subtitle,
        "1\n00:00:00,000 --> 00:00:02,000\n你好 · Xin chào Việt Nam\n\n2\n00:00:02,000 --> 00:00:05,000\nSản phẩm dùng trong nhà bếp\n",
    )?;
    let document = json!({"clips":files.iter().map(|path|json!({"path":path,"state":ClipEdit::default()})).collect::<Vec<_>>(),"output_folder":root.join("exports")});
    let preflight = douyin_media::render::delivery_preflight(
        &ctx,
        &source,
        "Nguồn: video tự tạo · affiliate",
        "youtube",
    )?;
    let report_path = root.join("report-B.csv");
    std::fs::write(
        &report_path,
        "campaign,video_id,platform,views,clicks,orders,commission\nB,video-b,youtube,2000,100,5,125.50\n",
    )?;
    let report = douyin_domain::reports::prepare_report(&report_path)?;
    let mut seed = json!({"root":root,"files":files,"document":document,"subtitle":subtitle,"preflight":preflight,"report":report,"report_path":report_path});
    if let Some(font) = font_bytes()? {
        seed["font"] = json!(base64::engine::general_purpose::STANDARD.encode(font));
    }
    Ok(seed)
}

pub fn font_bytes() -> Result<Option<Vec<u8>>> {
    let windows = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:/Windows"));
    let candidates = [
        crate::operations::tools_dir().join("fonts/NotoSansCJK-Regular.ttc"),
        crate::operations::tools_dir().join("../fonts/NotoSansCJK-Regular.ttc"),
        PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
        windows.join("Fonts/msyh.ttc"),
        windows.join("Fonts/simsun.ttc"),
        crate::operations::tools_dir().join("../fonts/NotoSansCJKsc-Bold.otf"),
    ];
    for path in candidates {
        if path.is_file() {
            let metadata = std::fs::metadata(&path)?;
            if metadata.len() < 40_000_000 {
                return Ok(Some(std::fs::read(path)?));
            }
        }
    }
    Ok(None)
}

pub fn save_screenshot(payload: &Value) -> Result<Value> {
    let path = PathBuf::from(
        payload["path"]
            .as_str()
            .context("Missing screenshot path")?,
    );
    let width = payload["width"]
        .as_u64()
        .context("Missing screenshot width")? as u32;
    let height = payload["height"]
        .as_u64()
        .context("Missing screenshot height")? as u32;
    let bytes = base64::engine::general_purpose::STANDARD.decode(
        payload["rgba"]
            .as_str()
            .context("Missing screenshot bytes")?,
    )?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    image::save_buffer(&path, &bytes, width, height, image::ColorType::Rgba8)?;
    Ok(json!({"path":path,"width":width,"height":height}))
}
