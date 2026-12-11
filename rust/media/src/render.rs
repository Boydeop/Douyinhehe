use crate::{
    MediaError, Result, VideoGeometry,
    masks::{MaskRegion, mask_filter_chain, validate_regions},
    overlay,
};
use douyin_runtime::{CancelToken, ProcessSpec, run_process};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use std::{
    collections::{HashSet, VecDeque},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::Duration,
};

#[derive(Clone, Debug)]
pub struct MediaContext {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub threads: usize,
    pub cancel: CancelToken,
}
impl MediaContext {
    pub fn discover() -> Result<Self> {
        Ok(Self {
            ffmpeg: find_binary("ffmpeg")?,
            ffprobe: find_binary("ffprobe")?,
            threads: std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1)
                .min(2),
            cancel: CancelToken::new(),
        })
    }
    pub fn check(&self) -> Result<()> {
        self.cancel.check().map_err(Into::into)
    }
}
pub fn find_binary(name: &str) -> Result<PathBuf> {
    let filename = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent() {
            let p = parent.join("bin").join(&filename);
            if p.is_file() {
                return Ok(p);
            }
        }
    if let Some(paths) = std::env::var_os("PATH") {
        for root in std::env::split_paths(&paths) {
            let p = root.join(&filename);
            if p.is_file() {
                return Ok(p);
            }
        }
    }
    Err(MediaError::new(
        "FileNotFoundError",
        format!("Thiếu {name}. Cài FFmpeg hoặc dùng bản phát hành đi kèm FFmpeg."),
    ))
}
pub use douyin_storage::assets::AssetRef;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct EditPreset {
    pub width: u32,
    pub height: u32,
    pub fit: String,
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub cta: String,
    pub creator: String,
    pub original_url: String,
    pub subtitle: Option<PathBuf>,
    pub narration: Option<PathBuf>,
    pub cta_position: String,
    pub cta_background: String,
    pub cta_foreground: String,
    pub cta_font_size: u32,
    pub masks: Vec<MaskRegion>,
    pub trim_start: f64,
    pub trim_end: Option<f64>,
    pub encoder_preset: String,
    pub overlay_size: Option<(u32, u32)>,
    pub subtitle_asset: Option<AssetRef>,
    pub narration_asset: Option<AssetRef>,
    #[serde(skip)]
    pub number_spellings: std::collections::BTreeMap<String, String>,
}
impl Default for EditPreset {
    fn default() -> Self {
        Self {
            width: 1080,
            height: 1920,
            fit: "crop".into(),
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            cta: String::new(),
            creator: String::new(),
            original_url: String::new(),
            subtitle: None,
            narration: None,
            cta_position: "bottom".into(),
            cta_background: "#101827".into(),
            cta_foreground: "#FFFFFF".into(),
            cta_font_size: 40,
            masks: Vec::new(),
            trim_start: 0.0,
            trim_end: None,
            encoder_preset: "medium".into(),
            overlay_size: None,
            subtitle_asset: None,
            narration_asset: None,
            number_spellings: std::collections::BTreeMap::new(),
        }
    }
}
impl EditPreset {
    /// Preserve numeric spelling at a raw Python-compatible command boundary; GUI values are already floats.
    pub fn from_json(value: &Value) -> Result<Self> {
        let mut preset: Self = serde_json::from_value(value.clone())?;
        for key in [
            "brightness",
            "contrast",
            "saturation",
            "trim_start",
            "trim_end",
        ] {
            if let Some(number) = value.get(key).and_then(Value::as_number) {
                preset
                    .number_spellings
                    .insert(key.to_owned(), number.to_string());
            }
        }
        Ok(preset)
    }
    fn number(&self, key: &str, value: f64) -> String {
        if let Some(original) = self.number_spellings.get(key)
            && original.parse::<f64>().ok() == Some(value) {
                return original.clone();
            }
        py_float(value)
    }
    pub fn validate(&self) -> Result<()> {
        if self.width < 256
            || self.height < 256
            || !self.width.is_multiple_of(2)
            || !self.height.is_multiple_of(2)
            || u64::from(self.width) * u64::from(self.height) > 3840 * 2160
        {
            return Err(MediaError::value(
                "Kích thước video phải là số chẵn, từ 256px và không vượt quá 4K UHD.",
            ));
        }
        if !matches!(self.fit.as_str(), "crop" | "pad" | "blur") {
            return Err(MediaError::value("Kiểu căn khung không hợp lệ."));
        }
        if !(-0.5..=0.5).contains(&self.brightness) || !(0.5..=2.0).contains(&self.contrast) {
            return Err(MediaError::value("Thông số sáng/tương phản vượt giới hạn."));
        }
        if !(0.0..=2.0).contains(&self.saturation) {
            return Err(MediaError::value("Độ bão hòa màu vượt giới hạn."));
        }
        if self.cta.chars().count() > 140 || self.creator.chars().count() > 140 {
            return Err(MediaError::value("CTA/tên tác giả quá dài."));
        }
        if let Some((w, h)) = self.overlay_size
            && (w.min(h) < 256 || u64::from(w) * u64::from(h) > 3840 * 2160) {
                return Err(MediaError::value("Canvas overlay không hợp lệ."));
            }
        if !matches!(self.encoder_preset.as_str(), "medium" | "veryfast") {
            return Err(MediaError::value("Encoder preset không hợp lệ."));
        }
        validate_regions(&self.masks)?;
        if !(0.0..=36000.0).contains(&self.trim_start) {
            return Err(MediaError::value(
                "Mốc bắt đầu phải trong 0 đến 36000 giây.",
            ));
        }
        if let Some(end) = self.trim_end
            && (!end.is_finite() || end <= self.trim_start || end > 36000.0) {
                return Err(MediaError::value("Mốc kết thúc cần lớn hơn mốc bắt đầu."));
            }
        for (path, asset) in [
            (&self.subtitle, &self.subtitle_asset),
            (&self.narration, &self.narration_asset),
        ] {
            if let Some(asset) = asset
                && path.as_ref().map(|p| absolute(p)).transpose()? != Some(absolute(&asset.path)?) {
                    return Err(MediaError::value("Tham chiếu asset không khớp đường dẫn."));
                }
        }
        for path in [&self.subtitle, &self.narration].into_iter().flatten() {
            if !path.is_file() {
                return Err(MediaError::missing(path));
            }
        }
        if !matches!(self.cta_position.as_str(), "bottom" | "center")
            || !(18..=90).contains(&self.cta_font_size)
        {
            return Err(MediaError::value("Vị trí/kích thước CTA không hợp lệ."));
        }
        overlay::parse_color(&self.cta_background)?;
        overlay::parse_color(&self.cta_foreground)?;
        let (w, h) = self.overlay_size.unwrap_or((self.width, self.height));
        overlay::layout_cta(&self.cta, w, h, self.cta_font_size, &self.cta_position)?;
        Ok(())
    }
}
pub fn absolute(path: &Path) -> Result<PathBuf> {
    douyin_storage::files::absolute_path(path).map_err(Into::into)
}
#[derive(Clone, PartialEq, Eq)]
struct ProbeKey {
    path: PathBuf,
    binary: PathBuf,
    size: u64,
    modified: u128,
    created: u128,
    extra: u64,
}
fn probe_key(path: &Path, binary: &Path) -> Result<ProbeKey> {
    let stat = fs::metadata(path)?;
    let modified = stat
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let created = stat
        .created()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    #[cfg(unix)]
    let extra = {
        use std::os::unix::fs::MetadataExt;
        stat.ino() ^ stat.ctime_nsec() as u64 ^ stat.ctime() as u64
    };
    #[cfg(not(unix))]
    let extra = 0;
    Ok(ProbeKey {
        path: absolute(path)?,
        binary: binary.to_owned(),
        size: stat.len(),
        modified,
        created,
        extra,
    })
}
static PROBE: OnceLock<Mutex<VecDeque<(ProbeKey, Value)>>> = OnceLock::new();
static RENDER: Mutex<()> = Mutex::new(());
pub fn probe_video(ctx: &MediaContext, path: &Path) -> Result<Value> {
    if !path.is_file() {
        return Err(MediaError::missing(path));
    }
    ctx.check()?;
    let key = probe_key(path, &ctx.ffprobe)?;
    let cache = PROBE.get_or_init(|| Mutex::new(VecDeque::new()));
    if let Ok(cache) = cache.lock()
        && let Some((_, v)) = cache.iter().find(|(k, _)| k == &key) {
            return Ok(v.clone());
        }
    let spec = ProcessSpec {
        program: ctx.ffprobe.clone(),
        args: [
            "-v",
            "error",
            "-show_format",
            "-show_streams",
            "-of",
            "json",
        ]
        .into_iter()
        .map(OsString::from)
        .chain([absolute(path)?.into_os_string()])
        .collect(),
        stdin: None,
        timeout: Duration::from_secs(45),
        max_capture: 1024 * 1024,
    };
    let output = run_process(&spec, &ctx.cancel, None)?;
    if output.status != 0 {
        return Err(MediaError::runtime(
            String::from_utf8_lossy(&output.stderr)
                .chars()
                .take(1000)
                .collect::<String>(),
        ));
    }
    let value: Value = serde_json::from_slice(&output.stdout)?;
    if !value
        .get("streams")
        .and_then(Value::as_array)
        .is_some_and(|s| s.iter().any(|s| s["codec_type"] == "video"))
    {
        return Err(MediaError::value("Tệp không có luồng hình ảnh."));
    }
    if let Ok(mut cache) = cache.lock() {
        cache.push_back((key, value.clone()));
        while cache.len() > 128 {
            cache.pop_front();
        }
    }
    Ok(value)
}
pub fn subtitle_filter(path: &Path) -> Result<String> {
    let raw = absolute(path)?.to_string_lossy().replace('\\', "/");
    let mut option = String::new();
    for ch in raw.chars() {
        if "\\':".contains(ch) {
            option.push('\\')
        }
        option.push(ch)
    }
    let mut escaped = String::new();
    for ch in option.chars() {
        if "\\'[],;".contains(ch) {
            escaped.push('\\')
        }
        escaped.push(ch)
    }
    Ok(format!("subtitles=filename={escaped}"))
}
pub fn safe_source_metadata(value: &str) -> String {
    if value.is_empty() || value.starts_with("local://") {
        return "local".into();
    }
    let Ok(parsed) = url::Url::parse(value) else {
        return "external video".into();
    };
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return "external video".into();
    }
    let Some(host) = parsed.host_str() else {
        return "external video".into();
    };
    let host = host.to_lowercase();
    let host = host.trim_end_matches('.');
    if !["douyin.com", "iesdouyin.com"]
        .iter()
        .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")))
    {
        return "external video".into();
    }
    {
        let tail = value.split_once("://").map(|(_, tail)| tail).unwrap_or("");
        let path=tail.find(['/', '?', '#']).filter(|&start|tail.as_bytes()[start]==b'/').map(|start|&tail[start..]).unwrap_or("");
        let path = path.split(['?', '#']).next().unwrap_or("");
        format!("https://{host}{path}")
    }
}
fn py_float(value: f64) -> String {
    let s = format!("{value:?}");
    if let Some((a, b)) = s.split_once('e')
        && let Ok(n) = b.parse::<i32>() {
            return format!("{a}e{}{n:02}", if n >= 0 { "+" } else { "" });
        }
    s
}
fn push(args: &mut Vec<OsString>, values: &[&str]) {
    args.extend(values.iter().map(OsString::from))
}
pub fn build_edit_command(
    ctx: &MediaContext,
    source: &Path,
    output: &Path,
    overlay: &Path,
    preset: &EditPreset,
    geometry: Option<&VideoGeometry>,
) -> Result<Vec<OsString>> {
    preset.validate()?;
    let (w, h) = (preset.width, preset.height);
    let video = match preset.fit.as_str() {
        "crop" => {
            format!("[0:v]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}[v0]")
        }
        "pad" => format!(
            "[0:v]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black[v0]"
        ),
        _ => format!(
            "[0:v]split=2[bg][fg];[bg]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},boxblur=18:1[blur];[fg]scale={w}:{h}:force_original_aspect_ratio=decrease[front];[blur][front]overlay=(W-w)/2:(H-h)/2[v0]"
        ),
    };
    let normal = geometry
        .map(VideoGeometry::normalization_filter)
        .unwrap_or_else(|| "scale=iw*sar:ih,setsar=1".into());
    let mut chain = format!(
        "[0:v]{normal}[square];{};[v0]eq=brightness={}:contrast={}:saturation={}[v1]",
        video.replace("[0:v]", "[square]"),
        preset.number("brightness", preset.brightness),
        preset.number("contrast", preset.contrast),
        preset.number("saturation", preset.saturation)
    );
    let (masks, node) = mask_filter_chain("v1", &preset.masks, w, h)?;
    let mut last = "v1".to_owned();
    if !masks.is_empty() {
        chain.push(';');
        chain.push_str(&masks);
        last = node;
    }
    if let Some(subtitle) = &preset.subtitle {
        chain.push_str(&format!(";[{last}]{}[vs]", subtitle_filter(subtitle)?));
        last = "vs".into();
    }
    chain.push_str(&format!(
        ";[{last}][1:v]overlay=0:0:format=auto:shortest=1,setsar=1,format=yuv420p[vout]"
    ));
    let mut cmd = vec![ctx.ffmpeg.clone().into_os_string()];
    push(
        &mut cmd,
        &[
            "-hide_banner",
            "-nostdin",
            "-y",
            "-progress",
            "pipe:1",
            "-nostats",
            "-filter_complex_threads",
        ],
    );
    cmd.push(ctx.threads.to_string().into());
    if preset.trim_start != 0.0 {
        push(
            &mut cmd,
            &["-ss", &preset.number("trim_start", preset.trim_start)],
        )
    }
    if let Some(g) = geometry {
        cmd.extend(
            g.orientation_input_options()
                .into_iter()
                .map(OsString::from),
        );
    }
    cmd.push("-i".into());
    cmd.push(source.as_os_str().to_owned());
    push(&mut cmd, &["-loop", "1", "-i"]);
    cmd.push(overlay.as_os_str().to_owned());
    if let Some(narration) = &preset.narration {
        cmd.push("-i".into());
        cmd.push(narration.as_os_str().to_owned());
    }
    push(
        &mut cmd,
        &[
            "-filter_complex",
            &chain,
            "-map",
            "[vout]",
            "-map",
            if preset.narration.is_some() {
                "2:a:0"
            } else {
                "0:a?"
            },
        ],
    );
    if let Some(end) = preset.trim_end {
        push(&mut cmd, &["-t", &py_float(end - preset.trim_start)])
    }
    push(
        &mut cmd,
        &[
            "-c:v",
            "libx264",
            "-preset",
            &preset.encoder_preset,
            "-threads",
            &ctx.threads.to_string(),
            "-crf",
            "22",
            "-pix_fmt",
            "yuv420p",
            "-r",
            "30",
            "-c:a",
            "aac",
            "-b:a",
            "160k",
            "-ar",
            "44100",
            "-movflags",
            "+faststart",
            "-af",
            "apad",
            "-shortest",
            "-map_metadata",
            "-1",
            "-map_metadata:s",
            "-1",
            "-map_chapters",
            "-1",
            "-metadata",
            &format!(
                "comment=Source: {}",
                safe_source_metadata(&preset.original_url)
            ),
        ],
    );
    cmd.push(output.as_os_str().to_owned());
    Ok(cmd)
}
fn duration(meta: &Value) -> f64 {
    meta["format"]["duration"]
        .as_f64()
        .or_else(|| {
            meta["format"]["duration"]
                .as_str()
                .and_then(|s| s.parse().ok())
        })
        .unwrap_or(0.0)
}
pub fn render_video(
    ctx: &MediaContext,
    source: &Path,
    target: &Path,
    preset: &EditPreset,
    mut progress: Option<&mut dyn FnMut(&str)>,
) -> Result<PathBuf> {
    preset.validate()?;
    ctx.check()?;
    let managed_assets = [
        preset.subtitle_asset.clone(),
        preset.narration_asset.clone(),
    ];
    for a in managed_assets.iter().flatten() {
        a.verify_with(&|| ctx.cancel.check().map_err(anyhow::Error::from))?
    }
    let source = absolute(source)?;
    let target = absolute(target)?;
    if source == target {
        return Err(MediaError::value("Không được ghi đè video nguồn."));
    }
    let source_info = probe_video(ctx, &source)?;
    let parent = target
        .parent()
        .ok_or_else(|| MediaError::value("Thiếu thư mục xuất."))?;
    fs::create_dir_all(parent)?;
    let temporary = tempfile::Builder::new()
        .prefix(".douyinhehe-")
        .tempdir_in(parent)?;
    let overlay = temporary.path().join("credit.png");
    let staged = temporary.path().join("render.mp4");
    let mut preset = preset.clone();
    if let Some(subtitle) = &preset.subtitle {
        let target = temporary.path().join("subtitles.srt");
        let has =
            crate::subtitles::trim_srt(subtitle, &target, preset.trim_start, preset.trim_end)?;
        preset.subtitle = if has { Some(target) } else { None };
        preset.subtitle_asset = None;
    }
    overlay::make_overlay(&preset, &overlay)?;
    let command = build_edit_command(
        ctx,
        &source,
        &staged,
        &overlay,
        &preset,
        Some(&VideoGeometry::from_metadata(&source_info)?),
    )?;
    if let Some(p) = progress.as_mut() {
        p(&format!(
            "Render: {}",
            source.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    let total = duration(&source_info);
    let expected =
        (preset.trim_end.map(|end| end.min(total)).unwrap_or(total) - preset.trim_start).max(0.0);
    let mut last_percent = -1_i64;
    let mut tail = String::new();
    let name = source
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut report = |fresh: &str| {
        tail.push_str(fresh);
        let Some(end) = tail.rfind('\n') else {
            if tail.len() > 4096 {
                tail = tail
                    .chars()
                    .rev()
                    .take(4096)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect()
            }
            return;
        };
        let complete = tail[..end].to_owned();
        tail = tail[end + 1..].to_owned();
        if expected > 0.0
            && let Some(us) = complete.lines().rev().find_map(|l| {
                l.strip_prefix("out_time_us=")
                    .and_then(|n| n.parse::<u64>().ok())
            }) {
                let percent = ((us as f64 / 10000.0 / expected) as i64).min(100);
                if percent != last_percent {
                    if let Some(p) = progress.as_mut() {
                        p(&format!("{percent}% · render {name}"))
                    }
                    last_percent = percent;
                }
            }
    };
    let spec = ProcessSpec {
        program: PathBuf::from(&command[0]),
        args: command[1..].to_vec(),
        stdin: None,
        timeout: Duration::from_secs(7200),
        max_capture: 1024 * 1024,
    };
    let _lock = RENDER
        .lock()
        .map_err(|_| MediaError::runtime("Khóa render không khả dụng."))?;
    let output = run_process(&spec, &ctx.cancel, Some(&mut report))?;
    drop(report);
    if output.status != 0 {
        return Err(MediaError::runtime(format!(
            "FFmpeg thất bại: {}",
            String::from_utf8_lossy(&output.stderr)
                .chars()
                .rev()
                .take(2000)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>()
        )));
    }
    probe_video(ctx, &staged)?;
    if fs::metadata(&staged)?.len() < 1024 {
        return Err(MediaError::runtime(
            "FFmpeg tạo file rỗng hoặc không hợp lệ.",
        ));
    }
    ctx.check()?;
    for a in managed_assets.iter().flatten() {
        a.verify_with(&|| ctx.cancel.check().map_err(anyhow::Error::from))?
    }
    fs::hard_link(&staged,&target).map_err(|e|if e.kind()==std::io::ErrorKind::AlreadyExists{MediaError::new("FileExistsError",format!("File xuất đã tồn tại: {}",target.file_name().unwrap_or_default().to_string_lossy()))}else{MediaError::new("OSError","Không thể lưu an toàn vào thư mục đích (cần hỗ trợ hard link trên cùng ổ đĩa). Hãy chọn thư mục NTFS cục bộ.")})?;
    if let Some(p) = progress {
        p(&format!(
            "Xuất thành công: {}",
            target.file_name().unwrap_or_default().to_string_lossy()
        ))
    }
    Ok(target)
}
pub fn extract_preview_frame(
    ctx: &MediaContext,
    video: &Path,
    image: &Path,
    seconds: f64,
    fit: &str,
    width: u32,
    height: u32,
) -> Result<PathBuf> {
    let video = absolute(video)?;
    if !video.is_file() || !(0.0..=36000.0).contains(&seconds) {
        return Err(MediaError::value("File/mốc thời gian không hợp lệ."));
    }
    if !matches!(fit, "crop" | "pad" | "blur") {
        return Err(MediaError::value("Kiểu khung không hợp lệ."));
    }
    let geometry = VideoGeometry::from_metadata(&probe_video(ctx, &video)?)?;
    let image = absolute(image)?;
    if let Some(parent) = image.parent() {
        fs::create_dir_all(parent)?
    }
    let vf = match fit {
        "crop" => format!(
            "scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height}"
        ),
        "pad" => format!(
            "scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2"
        ),
        _ => format!(
            "split=2[bg][fg];[bg]scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height},boxblur=18:1[blur];[fg]scale={width}:{height}:force_original_aspect_ratio=decrease[front];[blur][front]overlay=(W-w)/2:(H-h)/2"
        ),
    };
    let vf = format!("{},{vf},setsar=1", geometry.normalization_filter());
    let mut args = Vec::new();
    push(
        &mut args,
        &[
            "-hide_banner",
            "-nostdin",
            "-y",
            "-filter_threads",
            &ctx.threads.to_string(),
            "-ss",
            &py_float(seconds),
        ],
    );
    args.extend(
        geometry
            .orientation_input_options()
            .into_iter()
            .map(OsString::from),
    );
    args.push("-i".into());
    args.push(video.into_os_string());
    push(&mut args, &["-frames:v", "1", "-vf", &vf, "-an"]);
    args.push(image.clone().into_os_string());
    let spec = ProcessSpec {
        program: ctx.ffmpeg.clone(),
        args,
        stdin: None,
        timeout: Duration::from_secs(45),
        max_capture: 1024 * 1024,
    };
    let _lock = RENDER
        .lock()
        .map_err(|_| MediaError::runtime("Khóa render không khả dụng."))?;
    let output = run_process(&spec, &ctx.cancel, None)?;
    if output.status != 0 || !image.is_file() {
        return Err(MediaError::runtime(format!(
            "Không đọc được khung hình: {}",
            String::from_utf8_lossy(&output.stderr)
                .chars()
                .rev()
                .take(350)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>()
        )));
    }
    if fs::metadata(&image)?.len() > 15_000_000 {
        fs::remove_file(&image)?;
        return Err(MediaError::value("Khung xem trước vượt giới hạn."));
    }
    Ok(image)
}
pub fn preview_preset(preset: &EditPreset, source_duration: f64) -> Result<EditPreset> {
    let start = preset.trim_start;
    let mut end = start + 5.0;
    if let Some(trim) = preset.trim_end {
        end = end.min(trim)
    }
    if source_duration != 0.0 {
        end = end.min(source_duration)
    }
    if end - start < 0.12 {
        return Err(MediaError::value(
            "Điểm cắt vượt thời lượng video; không thể tạo xem trước.",
        ));
    }
    let mut value = preset.clone();
    (value.width, value.height) = if preset.width > preset.height {
        (640, 360)
    } else if preset.width == preset.height {
        (480, 480)
    } else {
        (360, 640)
    };
    value.trim_end = Some(end);
    value.encoder_preset = "veryfast".into();
    value.overlay_size = preset.overlay_size.or(Some((preset.width, preset.height)));
    Ok(value)
}
pub fn safe_output_path(
    folder: &Path,
    source: &Path,
    reserved: &mut HashSet<PathBuf>,
) -> Result<PathBuf> {
    let folder = absolute(folder)?;
    let source = absolute(source)?;
    for i in 1..=10000 {
        let suffix = if i == 1 {
            "_edited".to_owned()
        } else {
            format!("_edited_{i}")
        };
        let target = folder.join(format!(
            "{}{suffix}.mp4",
            source.file_stem().unwrap_or_default().to_string_lossy()
        ));
        if target != source && !reserved.contains(&target) && !target.exists() {
            reserved.insert(target.clone());
            return Ok(target);
        }
    }
    Err(MediaError::runtime(
        "Thư mục xuất đã có quá nhiều tên trùng.",
    ))
}
pub fn delivery_preflight(
    ctx: &MediaContext,
    path: &Path,
    credit: &str,
    platform: &str,
) -> Result<Value> {
    let (label, hint) = match platform {
        "facebook" => (
            "Facebook Reels",
            "Link sản phẩm trên Page / nội dung được phép",
        ),
        "tiktok" => ("TikTok", "Link ở vị trí được hỗ trợ theo tài khoản"),
        "youtube" => ("YouTube Shorts", "Xem link sản phẩm trên trang kênh"),
        "instagram" => (
            "Instagram Reels",
            "Xem link trong bio / tính năng sản phẩm nếu có",
        ),
        "threads" => ("Threads", "Link trên bài đăng hoặc hồ sơ nếu được hỗ trợ"),
        _ => return Err(MediaError::value("Nền tảng đích không được hỗ trợ.")),
    };
    let meta = probe_video(ctx, path)?;
    let geometry = VideoGeometry::from_metadata(&meta)?;
    let stream = meta["streams"]
        .as_array()
        .and_then(|s| s.iter().find(|s| s["codec_type"] == "video"))
        .ok_or_else(|| MediaError::value("Tệp không có luồng hình ảnh."))?;
    let codec = stream["codec_name"].as_str().unwrap_or("");
    let (mut warnings, (w, h)) = (geometry.warnings.clone(), geometry.display_size());
    if w < 720.0 - 0.01 || h < 1280.0 - 0.01 {
        warnings.push("Độ phân giải thấp hơn mức 720 × 1280 khuyến nghị cho video dọc.".into())
    }
    if w >= h {
        warnings.push("Video không theo chiều dọc; nên kiểm tra crop/pad 9:16.".into())
    }
    let ratio = geometry.aspect();
    if (ratio - 9.0 / 16.0).abs() > 1e-5 * ratio.abs().max(9.0 / 16.0) {
        warnings.push("Khung hình khác 9:16; xem lại vùng an toàn cho CTA/phụ đề.".into())
    }
    if codec != "h264" {
        warnings.push("Đề xuất xuất MP4 H.264 để tăng tính tương thích.".into())
    }
    let lower = credit.to_lowercase();
    if !lower.contains("nguồn") && !lower.contains("source") {
        warnings.push("Mô tả chưa ghi rõ nguồn tác giả.".into())
    }
    if !lower.contains("hoa hồng") && !lower.contains("affiliate") {
        warnings.push("Kiểm tra yêu cầu công khai tiếp thị liên kết của nền tảng.".into())
    }
    Ok(
        json!({"platform":platform,"label":label,"width":geometry.width,"height":geometry.height,"video_codec":codec,"geometry":geometry.to_value(),"duration_seconds":duration(&meta),"warnings":warnings,"cta_hint":hint,"note":"Chỉ kiểm tra file và gợi ý CTA; không bảo đảm quyền đăng hay được phân phối."}),
    )
}
